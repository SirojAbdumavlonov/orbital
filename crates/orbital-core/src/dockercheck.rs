//! Docker security check: what running containers are allowed to do to the
//! server. Read from `docker inspect`; nothing is changed. Environment
//! variables are never looked at.

use crate::docker::is_socket_denied;
use crate::error::Result;
use crate::ssh::SshSession;
use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub container: String,
    /// "high", "medium" or "low".
    pub level: &'static str,
    pub title: String,
    pub detail: &'static str,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DockerAudit {
    pub checked: u32,
    pub findings: Vec<Finding>,
}

const SENSITIVE: [&str; 6] = ["/", "/etc", "/root", "/boot", "/usr", "/var/lib/docker"];

fn rank(level: &str) -> u8 {
    match level {
        "high" => 0,
        "medium" => 1,
        _ => 2,
    }
}

/// `docker inspect` of every running container (a JSON array).
pub fn analyze(inspect: &str) -> DockerAudit {
    let list: Vec<Value> = serde_json::from_str(inspect).unwrap_or_default();
    let mut out = DockerAudit {
        checked: list.len() as u32,
        ..Default::default()
    };
    for c in &list {
        let name = c["Name"].as_str().unwrap_or("?").trim_start_matches('/').to_string();
        let mut add = |level: &'static str, title: String, detail: &'static str| {
            out.findings.push(Finding {
                container: name.clone(),
                level,
                title,
                detail,
            });
        };
        let host = &c["HostConfig"];
        if host["Privileged"] == true {
            add(
                "high",
                "Runs privileged".into(),
                "It can do anything on the server, as if it weren't a container. Remove privileged: true unless it manages hardware.",
            );
        }
        for m in c["Mounts"].as_array().into_iter().flatten() {
            let source = m["Source"].as_str().unwrap_or_default();
            let writable = m["RW"] != false;
            if source.ends_with("docker.sock") {
                add(
                    "high",
                    "Has the Docker socket".into(),
                    "Anything inside can start containers as root on the server. Give it only to tools you fully trust.",
                );
            } else if SENSITIVE.contains(&source) {
                let level = if writable { "high" } else { "medium" };
                add(level, format!("Mounts {source} from the server"), "Server files are visible inside the container; writable, they can be changed. Mount only the folder it needs, read-only.");
            }
        }
        if host["NetworkMode"] == "host" {
            add(
                "medium",
                "Uses the server's network".into(),
                "Its ports open directly on the server and it can reach services listening on 127.0.0.1.",
            );
        }
        if host["PidMode"] == "host" {
            add(
                "medium",
                "Sees the server's processes".into(),
                "It can see and signal every process on the server.",
            );
        }
        for cap in host["CapAdd"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            let cap = cap.trim_start_matches("CAP_");
            if matches!(cap, "SYS_ADMIN" | "ALL" | "SYS_PTRACE" | "SYS_MODULE" | "DAC_READ_SEARCH") {
                add(
                    "high",
                    format!("Has the {cap} capability"),
                    "A powerful kernel permission that can be used to get out of the container.",
                );
            }
        }
        let mut public: Vec<String> = Vec::new();
        for (inside, binds) in c["NetworkSettings"]["Ports"].as_object().into_iter().flatten() {
            for b in binds.as_array().into_iter().flatten() {
                if matches!(b["HostIp"].as_str(), Some("0.0.0.0" | "::" | "")) {
                    let port = format!("{} → {inside}", b["HostPort"].as_str().unwrap_or("?"));
                    if !public.contains(&port) {
                        public.push(port);
                    }
                }
            }
        }
        if !public.is_empty() {
            public.sort();
            add(
                "medium",
                format!("Open to the network: {}", public.join(", ")),
                "Docker opens these past ufw. Bind to 127.0.0.1 if only this server needs them.",
            );
        }
        let user = c["Config"]["User"].as_str().unwrap_or_default();
        if user.is_empty() || user == "root" || user == "0" || user.starts_with("0:") {
            add(
                "low",
                "Runs as root inside".into(),
                "Many images do. A separate user limits what a break-in can do.",
            );
        }
    }
    out.findings
        .sort_by(|a, b| rank(a.level).cmp(&rank(b.level)).then(a.container.cmp(&b.container)));
    out
}

/// Only what the check reads: never the environment.
const INSPECT: &str = r#"ids=$(docker ps -q) || exit 1
[ -n "$ids" ] || { echo '[]'; exit 0; }
printf '['
first=1
for id in $ids; do
  [ $first = 1 ] || printf ','
  first=0
  docker inspect --format '{"Name":{{json .Name}},"HostConfig":{"Privileged":{{json .HostConfig.Privileged}},"NetworkMode":{{json .HostConfig.NetworkMode}},"PidMode":{{json .HostConfig.PidMode}},"CapAdd":{{json .HostConfig.CapAdd}}},"Mounts":{{json .Mounts}},"NetworkSettings":{"Ports":{{json .NetworkSettings.Ports}}},"Config":{"User":{{json .Config.User}}}}' "$id"
done
printf ']'"#;

impl SshSession {
    pub async fn docker_audit(&self) -> Result<DockerAudit> {
        let mut o = self.exec(INSPECT).await?;
        if is_socket_denied(&o) && self.elevation_needed() {
            o = self.exec_privileged(INSPECT).await?;
        }
        Ok(analyze(&o.check()?.stdout))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_a_container_can_do() {
        let json = r#"[{"Name":"/proxy","HostConfig":{"Privileged":true,"NetworkMode":"bridge","PidMode":"","CapAdd":["CAP_SYS_ADMIN"]},
          "Mounts":[{"Source":"/var/run/docker.sock","RW":true},{"Source":"/etc","RW":false},{"Source":"/srv/data","RW":true}],
          "NetworkSettings":{"Ports":{"80/tcp":[{"HostIp":"0.0.0.0","HostPort":"80"},{"HostIp":"::","HostPort":"80"}],"9000/tcp":[{"HostIp":"127.0.0.1","HostPort":"9000"}]}},
          "Config":{"User":""}},
          {"Name":"/app","HostConfig":{"Privileged":false,"NetworkMode":"bridge","CapAdd":null},"Mounts":[],"NetworkSettings":{"Ports":{}},"Config":{"User":"1000"}}]"#;
        let a = analyze(json);
        assert_eq!(a.checked, 2);
        let titles: Vec<&str> = a.findings.iter().map(|f| f.title.as_str()).collect();
        assert!(
            titles.contains(&"Runs privileged")
                && titles.contains(&"Has the Docker socket")
                && titles.contains(&"Has the SYS_ADMIN capability")
        );
        assert!(titles.contains(&"Mounts /etc from the server") && titles.contains(&"Open to the network: 80 → 80/tcp"));
        assert!(a.findings.iter().all(|f| f.container == "proxy"));
        assert_eq!(a.findings.first().unwrap().level, "high");
        assert_eq!(a.findings.last().unwrap().level, "low");
        assert_eq!(analyze("nonsense"), DockerAudit::default());
    }
}
