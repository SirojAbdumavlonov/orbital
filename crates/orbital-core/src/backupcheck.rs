//! Does a backup job's newest backup actually restore?
//!
//! A fixed script beside the job's own: a folder's archive is read through, a database dump
//! is loaded into a throwaway container with no network and counted, and the container is
//! removed. The result is the last line of `verify.log` in the job's folder; a failure also
//! goes into `backup.log`, which is what Server alerts watch.

use crate::backups::{self as b, BackupJob, BackupSource};
use crate::databases::DbKind;
use crate::error::Result;
use crate::shell::quote;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupCheck {
    pub id: String,
    /// Checked again every Sunday by cron.
    pub weekly: bool,
    /// Unix seconds; `None` when it was never checked.
    pub at: Option<i64>,
    pub ok: bool,
    pub detail: String,
}

pub fn paths(id: &str) -> Result<(String, String)> {
    b::paths(id)?;
    Ok((
        format!("{}/verify-{id}.sh", b::SCRIPT_DIR),
        format!("{}/orbital-verify-{id}", b::CRON_DIR),
    ))
}

fn body(j: &BackupJob) -> String {
    let BackupSource::Database { engine, name, container } = &j.source else {
        return r#"n=$(tar tzf "$f" 2> "$err" | wc -l | tr -d ' ') || fail "the archive can't be read: $(reason)"
[ -s "$err" ] && fail "the archive is damaged: $(reason)"
[ "$n" -gt 0 ] || fail "the archive is empty"
pass "$n files and folders, all readable""#
            .into();
    };
    let db = quote(name);
    let from_container = container
        .as_deref()
        .map(|c| format!("img=$(docker inspect -f '{{{{.Config.Image}}}}' {} 2>/dev/null)\n", quote(c)))
        .unwrap_or_default();
    let (fallback, env, ready, load, count, noun) = match engine {
        DbKind::Postgres => (
            r#"v=$(pg_dump --version 2>/dev/null | sed -n 's/.* \([0-9][0-9]*\)\..*/\1/p' | head -n 1); img="postgres:${v:-17}""#,
            "-e POSTGRES_HOST_AUTH_METHOD=trust",
            "pg_isready -q -h 127.0.0.1 -U postgres",
            r#"docker exec "$c" createdb -U postgres orbital_check 2> "$err" && docker exec -i "$c" pg_restore --no-owner --no-privileges -U postgres -d orbital_check < "$f" 2> "$err""#.to_string(),
            r#"docker exec "$c" psql -U postgres -d orbital_check -tAc "select count(*) from information_schema.tables where table_schema not in ('pg_catalog','information_schema')""#.to_string(),
            "tables",
        ),
        DbKind::Mysql => (
            "img=mariadb:11",
            "-e MYSQL_ALLOW_EMPTY_PASSWORD=yes -e MARIADB_ALLOW_EMPTY_ROOT_PASSWORD=yes",
            r#"sh -c '$(command -v mysqladmin || command -v mariadb-admin) --protocol=tcp -uroot ping'"#,
            r#"gzip -t "$f" 2> "$err" && gunzip -c "$f" | docker exec -i "$c" sh -c '$(command -v mysql || command -v mariadb) -uroot' 2> "$err""#.to_string(),
            format!(
                r#"docker exec "$c" sh -c '$(command -v mysql || command -v mariadb) -uroot -N -e "$1"' sh "select count(*) from information_schema.tables where table_schema = '"{db}"'""#
            ),
            "tables",
        ),
        DbKind::Mongo => (
            "img=mongo:7",
            "",
            r#"sh -c '$(command -v mongosh || command -v mongo) --quiet --eval "db.version()"'"#,
            r#"docker exec -i "$c" mongorestore --quiet --archive --gzip < "$f" 2> "$err""#.to_string(),
            format!(
                r#"docker exec "$c" sh -c '$(command -v mongosh || command -v mongo) --quiet "$1" --eval "db.getCollectionNames().length"' sh {db}"#
            ),
            "collections",
        ),
    };
    format!(
        r#"command -v docker >/dev/null 2>&1 || fail "testing a database backup needs Docker on this server"
img=""
{from_container}[ -n "$img" ] || {{ {fallback}; }}
c="orbital-verify-{id}"
docker rm -f "$c" >/dev/null 2>&1
trap 'docker rm -f -v "$c" >/dev/null 2>&1; rm -f -- "$err"' EXIT
docker image inspect "$img" >/dev/null 2>&1 || docker pull -q "$img" >/dev/null 2> "$err" || fail "couldn't download $img to test with: $(reason)"
docker run -d --name "$c" --network none --memory 1g {env} "$img" >/dev/null 2> "$err" || fail "the test database didn't start: $(reason)"
i=0
until docker exec "$c" {ready} >/dev/null 2>&1; do
  i=$((i+1)); [ "$i" -lt 90 ] || fail "the test database ($img) wasn't ready after 3 minutes"
  sleep 2
done
sleep 2
{{ {load}; }} || fail "it doesn't load: $(reason)"
n=$({count} 2> "$err" | tr -d '[:space:]')
case "$n" in ''|*[!0-9]*) fail "it loaded, but couldn't be counted: $(reason)";; esac
[ "$n" -gt 0 ] || fail "it loads, but there are no {noun} in it"
pass "restores, $n {noun}""#,
        id = j.id
    )
}

/// The check's script, for a job whose backups are under `base`.
pub fn script_in(j: &BackupJob, base: &str) -> Result<String> {
    let j = b::validate(j)?;
    let dir = quote(&b::job_dir(&j, base));
    Ok(format!(
        r#"#!/bin/sh
# Written by Orbital: tests that the newest backup of this job restores.
set -u
export LC_ALL=C
d={dir}
err=$(mktemp) || exit 1
trap 'rm -f -- "$err"' EXIT
reason() {{ grep -v '^[[:space:]]*$' "$err" | head -n 2 | tr '\n' ' ' | cut -c 1-300; }}
say() {{ echo "$(date +%s) $1 $2" >> "$d/verify.log"; echo "@@$1 $2"; }}
fail() {{ say fail "$1"; echo "$(date +%s) failed the newest backup doesn't restore: $1" >> "$d/backup.log"; exit 0; }}
pass() {{ say ok "$1"; exit 0; }}
f=$(ls -1t "$d"/{id}-*.{ext} 2>/dev/null | head -n 1)
[ -n "$f" ] || {{ echo "@@fail there is no backup to test yet: press Back up now first"; exit 0; }}
{body}
"#,
        id = j.id,
        ext = b::ext(&j.source),
        body = body(&j)
    ))
}

/// Sundays, at an hour of its own for each job so they don't all start at once.
pub fn cron_file(id: &str) -> Result<String> {
    let (script, _) = paths(id)?;
    let n: u32 = id.bytes().map(u32::from).sum();
    Ok(format!(
        "# Orbital: tests every week that this backup restores; change it in Orbital (Backups).\nSHELL=/bin/sh\nPATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin\n{} {} * * 0 root {script} >/dev/null 2>&1\n",
        n % 60,
        4 + n % 3
    ))
}

/// Reads every job's last result. Nothing is interpolated.
pub const LIST_SCRIPT: &str = r#"for s in /usr/local/lib/orbital/backup-*.sh; do
  [ -f "$s" ] || continue
  id=$(basename "$s" .sh); id=${id#backup-}
  d=$(sed -n 's/^# orbital-dir //p' "$s" | head -n 1)
  [ -n "$d" ] || d="/var/backups/orbital/$id"
  w=no; [ -f "/etc/cron.d/orbital-verify-$id" ] && w=yes
  l=""; [ -f "$d/verify.log" ] && l=$(tail -n 1 "$d/verify.log")
  printf '%s\t%s\t%s\n' "$id" "$w" "$l"
done
true"#;

pub fn parse_list(out: &str) -> Vec<BackupCheck> {
    out.lines()
        .filter_map(|line| {
            let mut p = line.splitn(3, '\t');
            let (id, weekly, last) = (p.next()?, p.next()?, p.next()?);
            b::paths(id).ok()?;
            let mut l = last.splitn(3, ' ');
            let at = l.next().and_then(|t| t.parse().ok());
            let what = l.next().unwrap_or("");
            Some(BackupCheck {
                id: id.to_string(),
                weekly: weekly == "yes",
                at,
                ok: what == "ok",
                detail: l.next().unwrap_or("").trim().to_string(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backups::{Every, Schedule};

    fn job(source: BackupSource, dir: Option<String>) -> BackupJob {
        BackupJob {
            id: "site".into(),
            name: "Site".into(),
            source,
            schedule: Schedule {
                every: Every::Day,
                weekday: 0,
                monthday: 1,
                hour: 3,
                minute: 0,
            },
            keep: 3,
            dir,
            offsite: None,
        }
    }

    #[test]
    fn every_kind_of_job_gets_a_valid_script() {
        let mut jobs = vec![job(BackupSource::Folder { path: "/var/www".into() }, None)];
        for engine in [DbKind::Postgres, DbKind::Mysql, DbKind::Mongo] {
            for container in [None, Some("db".to_string())] {
                jobs.push(job(
                    BackupSource::Database {
                        engine,
                        name: "shop".into(),
                        container,
                    },
                    None,
                ));
            }
        }
        for j in jobs {
            let s = script_in(&j, "/var/backups/orbital").unwrap();
            let st = std::process::Command::new("sh").arg("-n").arg("-c").arg(&s).status().unwrap();
            assert!(st.success(), "{s}");
            if matches!(j.source, BackupSource::Database { .. }) {
                assert!(s.contains("--network none") && s.contains("docker rm -f -v"));
            }
        }
    }

    // The scripts are for Linux servers: they need a POSIX shell, tar and git paths.
    #[cfg(unix)]
    #[test]
    fn a_folder_archive_is_read_through_and_a_damaged_one_fails() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().to_string_lossy().to_string();
        let dir = tmp.path().join("site");
        std::fs::create_dir_all(dir.join("www")).unwrap();
        std::fs::write(dir.join("www/index.html"), "hello").unwrap();
        let s = script_in(&job(BackupSource::Folder { path: "/var/www".into() }, None), &base).unwrap();
        let run = || {
            let o = std::process::Command::new("sh").arg("-c").arg(&s).output().unwrap();
            String::from_utf8_lossy(&o.stdout).to_string()
        };
        assert!(run().contains("@@fail there is no backup to test yet"));
        let file = dir.join("site-20260101-030000.tar.gz");
        assert!(std::process::Command::new("tar")
            .arg("czf")
            .arg(&file)
            .arg("-C")
            .arg(&dir)
            .arg("www")
            .status()
            .unwrap()
            .success());
        assert!(run().contains("@@ok 2 files and folders, all readable"));
        std::fs::write(&file, "not an archive").unwrap();
        assert!(run().contains("@@fail the archive"));
        assert!(std::fs::read_to_string(dir.join("backup.log"))
            .unwrap()
            .contains("failed the newest backup doesn't restore"));
    }

    #[test]
    fn results_are_read_back() {
        let got = parse_list("site\tyes\t1767225600 ok restores, 42 tables\nshop\tno\t\nBAD ID\tno\t\n");
        assert_eq!(got.len(), 2);
        assert_eq!(
            got[0],
            BackupCheck {
                id: "site".into(),
                weekly: true,
                at: Some(1767225600),
                ok: true,
                detail: "restores, 42 tables".into()
            }
        );
        assert_eq!(got[1].at, None);
    }
}
