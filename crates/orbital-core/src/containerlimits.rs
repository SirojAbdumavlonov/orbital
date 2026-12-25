//! Container limits and restart policy, changed live with `docker update`
//! (no restart, no recreate): a memory cap, a CPU cap and whether Docker
//! starts the container again after it stops or the server reboots.
//!
//! A container started by Compose gets its settings back from the compose
//! file on the next `up`; the UI says so. Values are checked here and passed
//! as plain numbers and fixed words.

use crate::error::{Error, Result};
use crate::shell::{quote, validate_container};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContainerLimits {
    /// Memory cap in MiB; None = no limit.
    #[serde(default)]
    pub memory_mb: Option<u64>,
    /// CPUs (1.5 = one and a half cores); None = no limit.
    #[serde(default)]
    pub cpus: Option<f64>,
    /// `no`, `on-failure`, `always`, `unless-stopped`.
    #[serde(default)]
    pub restart: Option<String>,
    /// For `on-failure`: give up after this many tries (0 = never give up).
    #[serde(default)]
    pub max_retries: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContainerLimitsState {
    pub limits: ContainerLimits,
    /// Started by Compose: `up` puts the compose file's values back.
    pub compose_project: Option<String>,
}

const RESTARTS: [&str; 4] = ["no", "on-failure", "always", "unless-stopped"];

/// Current values from `docker inspect`.
pub fn read(inspect: &serde_json::Value) -> ContainerLimitsState {
    let hc = &inspect["HostConfig"];
    let memory = hc["Memory"].as_u64().filter(|m| *m > 0).map(|m| m / (1024 * 1024));
    let cpus = hc["NanoCpus"].as_u64().filter(|n| *n > 0).map(|n| n as f64 / 1e9).or_else(|| {
        let (q, p) = (hc["CpuQuota"].as_i64().unwrap_or(0), hc["CpuPeriod"].as_i64().unwrap_or(0));
        (q > 0 && p > 0).then_some(q as f64 / p as f64)
    });
    let restart = hc["RestartPolicy"]["Name"].as_str().filter(|s| !s.is_empty()).map(String::from);
    let max_retries = hc["RestartPolicy"]["MaximumRetryCount"]
        .as_u64()
        .filter(|n| *n > 0)
        .map(|n| n as u32);
    let compose_project = inspect["Config"]["Labels"]["com.docker.compose.project"].as_str().map(String::from);
    ContainerLimitsState {
        limits: ContainerLimits {
            memory_mb: memory,
            cpus: cpus.map(|c| (c * 100.0).round() / 100.0),
            restart,
            max_retries,
        },
        compose_project,
    }
}

pub fn validate(l: &ContainerLimits) -> Result<ContainerLimits> {
    let bad = |m: &str| Err(Error::InvalidInput(m.into()));
    if l.memory_mb.is_some_and(|m| !(6..=4_194_304).contains(&m)) {
        return bad("memory goes from 6 MB (Docker's smallest) to 4 TB");
    }
    if l.cpus.is_some_and(|c| !c.is_finite() || !(0.01..=1024.0).contains(&c)) {
        return bad("CPUs go from 0.01 to 1024 (1.5 = one and a half cores)");
    }
    let restart = l.restart.as_deref().map(str::trim).filter(|r| !r.is_empty()).map(String::from);
    if let Some(r) = &restart {
        if !RESTARTS.contains(&r.as_str()) {
            return bad("restart is no, on-failure, always or unless-stopped");
        }
    }
    if l.max_retries.is_some_and(|n| n > 1000) {
        return bad("at most 1000 tries");
    }
    Ok(ContainerLimits {
        memory_mb: l.memory_mb,
        cpus: l.cpus.map(|c| (c * 100.0).round() / 100.0),
        max_retries: if restart.as_deref() == Some("on-failure") {
            l.max_retries
        } else {
            None
        },
        restart,
    })
}

/// Why `wanted` can't be applied over `current`: Docker can raise or lower
/// a memory or CPU limit, but never remove one from an existing container
/// (`--memory 0`/`--cpus 0` are ignored, `-1` is refused).
pub fn removal_refused(current: &ContainerLimits, wanted: &ContainerLimits) -> Option<String> {
    let what = match (
        current.memory_mb.is_some() && wanted.memory_mb.is_none(),
        current.cpus.is_some() && wanted.cpus.is_none(),
    ) {
        (true, true) => "the memory and CPU limits",
        (true, false) => "the memory limit",
        (false, true) => "the CPU limit",
        _ => return None,
    };
    Some(format!(
        "Docker can't remove {what} from an existing container, only change it. Set a higher value instead, or recreate the container without it (for Compose: remove it from the compose file and run up)."
    ))
}

/// `update …` (for `docker`). Only the limits that are set are sent; the
/// restart policy always is (`no` turns restarting off).
pub fn update_args(id: &str, l: &ContainerLimits) -> Result<String> {
    validate_container(id)?;
    let l = validate(l)?;
    let mut args = String::from("update");
    if let Some(m) = l.memory_mb {
        args.push_str(&format!(" --memory {m}m --memory-swap {m}m"));
    }
    if let Some(c) = l.cpus {
        args.push_str(&format!(" --cpus {c}"));
    }
    let restart = match (l.restart.as_deref().unwrap_or("no"), l.max_retries) {
        ("on-failure", Some(n)) if n > 0 => format!("on-failure:{n}"),
        (r, _) => r.to_string(),
    };
    Ok(format!("{args} --restart {restart} -- {} 2>&1", quote(id)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_inspect() {
        let v = json!({"HostConfig": {"Memory": 536870912u64, "NanoCpus": 1500000000u64, "RestartPolicy": {"Name": "on-failure", "MaximumRetryCount": 5}},
                       "Config": {"Labels": {"com.docker.compose.project": "shop"}}});
        let st = read(&v);
        assert_eq!(
            st.limits,
            ContainerLimits {
                memory_mb: Some(512),
                cpus: Some(1.5),
                restart: Some("on-failure".into()),
                max_retries: Some(5)
            }
        );
        assert_eq!(st.compose_project.as_deref(), Some("shop"));
        let none = read(
            &json!({"HostConfig": {"Memory": 0, "NanoCpus": 0, "CpuQuota": 50000, "CpuPeriod": 100000, "RestartPolicy": {"Name": "no", "MaximumRetryCount": 0}}}),
        );
        assert_eq!(
            (none.limits.memory_mb, none.limits.cpus, none.limits.max_retries),
            (None, Some(0.5), None)
        );
    }

    #[test]
    fn builds_update_commands() {
        let l = ContainerLimits {
            memory_mb: Some(512),
            cpus: Some(1.5),
            restart: Some("on-failure".into()),
            max_retries: Some(3),
        };
        assert_eq!(
            update_args("web", &l).unwrap(),
            "update --memory 512m --memory-swap 512m --cpus 1.5 --restart on-failure:3 -- web 2>&1"
        );
        assert_eq!(
            update_args("web", &ContainerLimits::default()).unwrap(),
            "update --restart no -- web 2>&1"
        );
        let had = ContainerLimits {
            memory_mb: Some(512),
            cpus: Some(1.0),
            ..Default::default()
        };
        assert!(removal_refused(&had, &ContainerLimits::default())
            .unwrap()
            .contains("memory and CPU limits"));
        assert!(removal_refused(
            &had,
            &ContainerLimits {
                memory_mb: Some(1024),
                ..Default::default()
            }
        )
        .unwrap()
        .contains("the CPU limit"));
        assert!(removal_refused(&had, &had).is_none());
        assert!(removal_refused(&ContainerLimits::default(), &had).is_none());
        let always = ContainerLimits {
            restart: Some("always".into()),
            max_retries: Some(3),
            ..Default::default()
        };
        assert!(
            update_args("web", &always).unwrap().contains("--restart always --"),
            "retries only go with on-failure"
        );
        for bad in [
            ContainerLimits {
                memory_mb: Some(2),
                ..Default::default()
            },
            ContainerLimits {
                cpus: Some(0.0),
                ..Default::default()
            },
            ContainerLimits {
                cpus: Some(f64::NAN),
                ..Default::default()
            },
            ContainerLimits {
                restart: Some("sometimes; id".into()),
                ..Default::default()
            },
        ] {
            assert!(update_args("web", &bad).is_err(), "{bad:?}");
        }
        assert!(update_args("web;id", &l).is_err());
    }
}
