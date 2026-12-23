//! Whether the registry has a newer image than the one a container runs.
//! Only asks for each tag's current digest; nothing is downloaded.

use serde::Serialize;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum UpdateState {
    Current,
    /// The registry's image for this tag is another one.
    Newer,
    /// The newer image is on the server already; the container still runs the old one.
    Downloaded,
    /// Fixed to one exact image (`@sha256:…`).
    Pinned,
    /// Built on this server, so no registry has it.
    Local,
    Unknown,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ImageUpdate {
    /// The container's full id.
    pub container: String,
    pub image: String,
    pub state: UpdateState,
    /// Why it's unknown, in the registry's or Docker's words.
    pub detail: Option<String>,
}

/// The daemon is asked first: `/distribution` needs no plugin and sends a HEAD
/// request, which Docker Hub doesn't count as a pull. buildx is the way for
/// registries that need the server's saved sign-in. At most 60 tags, five at once.
pub const SCRIPT: &str = r#"ids=$(docker ps -aq --no-trunc) || exit 1
[ -n "$ids" ] || exit 0
T=; command -v timeout >/dev/null 2>&1 && T='timeout 20'
docker inspect --type container --format 'C|{{.Id}}|{{.Config.Image}}|{{.Image}}' $ids
imgs=$(docker inspect --type container --format '{{.Image}}' $ids | sort -u)
for i in $imgs; do docker image inspect --format "I|$i|{{json .RepoDigests}}" "$i" 2>/dev/null; done
S=/var/run/docker.sock
one() {
  if command -v curl >/dev/null 2>&1 && [ -S "$S" ]; then
    r=$(curl -s -m 20 --unix-socket "$S" "http://localhost/distribution/$1/json" 2>/dev/null | tr -d '\n' | sed -n 's/.*"digest" *: *"\(sha256:[0-9a-f]*\)".*/\1/p')
    [ -n "$r" ] && { echo "R|$1|$r"; return; }
  fi
  if o=$($T docker buildx imagetools inspect --format '{{.Manifest.Digest}}' "$1" 2>&1 </dev/null); then echo "R|$1|$o"
  else echo "E|$1|$(printf '%s' "$o" | tail -n 1 | cut -c1-200)"; fi
}
n=0
for r in $(docker inspect --type container --format '{{.Config.Image}}' $ids | sort -u); do
  case "$r" in *@*|sha256:*|*[!A-Za-z0-9./:_-]*) continue;; esac
  docker image inspect --format "L|$r|{{json .RepoDigests}}" "$r" 2>/dev/null
  one "$r" &
  n=$((n+1)); [ $((n % 5)) -eq 0 ] && wait
  [ $n -ge 60 ] && break
done
wait
"#;

fn digests(json: &str) -> Vec<String> {
    serde_json::from_str::<Option<Vec<String>>>(json)
        .ok()
        .flatten()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|d| d.rsplit_once('@').map(|x| x.1.to_string()))
        .collect()
}

pub fn parse(out: &str) -> Vec<ImageUpdate> {
    let mut containers = Vec::new();
    let mut running: HashMap<&str, Vec<String>> = HashMap::new();
    let mut local = running.clone();
    let mut remote: HashMap<&str, &str> = HashMap::new();
    let mut errors = remote.clone();
    for l in out.lines() {
        let p: Vec<&str> = l.splitn(4, '|').collect();
        match p[..] {
            ["C", id, image, image_id] => containers.push((id, image, image_id)),
            ["I", id, json] => drop(running.insert(id, digests(json))),
            ["L", r, json] => drop(local.insert(r, digests(json))),
            ["R", r, d] if d.trim().starts_with("sha256:") => drop(remote.insert(r, d.trim())),
            ["E", r, e] | ["E", r, e, _] => drop(errors.insert(r, e.trim())),
            _ => {}
        }
    }
    containers
        .into_iter()
        .map(|(id, image, image_id)| {
            let has = |m: &HashMap<&str, Vec<String>>, k: &str, d: &str| m.get(k).is_some_and(|v| v.iter().any(|x| x == d));
            let none = running.get(image_id).is_none_or(|v| v.is_empty());
            let state = match remote.get(image) {
                _ if image.contains('@') => UpdateState::Pinned,
                _ if image.starts_with("sha256:") => UpdateState::Unknown,
                Some(d) if has(&running, image_id, d) => UpdateState::Current,
                // No digest: never pulled from anywhere, so the same name in a registry isn't its source.
                _ if running.contains_key(image_id) && none => UpdateState::Local,
                None => UpdateState::Unknown,
                Some(d) if has(&local, image, d) => UpdateState::Downloaded,
                Some(_) if none => UpdateState::Unknown,
                Some(_) => UpdateState::Newer,
            };
            ImageUpdate {
                container: id.to_string(),
                image: image.to_string(),
                state,
                detail: (state == UpdateState::Unknown)
                    .then(|| errors.get(image).filter(|e| !e.is_empty()).map(|e| e.to_string()))
                    .flatten(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_what_runs_with_the_registry() {
        let out = "C|c1|nginx:1.27|sha256:i1\nC|c2|redis:7|sha256:i2\nC|c3|shop:latest|sha256:i3\nC|c4|postgres@sha256:aa|sha256:i4\n\
                   C|c5|private.example.com/x:1|sha256:i5\nC|c6|caddy:2|sha256:i6\nC|c7|sha256:i7|sha256:i7\n\
                   I|sha256:i1|[\"nginx@sha256:new\"]\nI|sha256:i2|[\"redis@sha256:old\"]\nI|sha256:i3|[]\nI|sha256:i4|[\"postgres@sha256:aa\"]\n\
                   I|sha256:i5|[\"private.example.com/x@sha256:p\"]\nI|sha256:i6|[\"caddy@sha256:c1\"]\n\
                   L|redis:7|[\"redis@sha256:old\"]\nL|caddy:2|[\"caddy@sha256:c2\"]\n\
                   R|nginx:1.27|sha256:new\nR|redis:7|sha256:r2\nR|caddy:2|sha256:c2\nE|private.example.com/x:1|ERROR: 401 | denied\nE|shop:latest|not found\ngarbage\n";
        use UpdateState::*;
        let r = parse(out);
        assert_eq!(
            r.iter().map(|u| u.state).collect::<Vec<_>>(),
            [Current, Newer, Local, Pinned, Unknown, Downloaded, Unknown]
        );
        assert_eq!(r[4].detail.as_deref(), Some("ERROR: 401"));
        assert!(r[2].detail.is_none());
        assert!(parse("").is_empty());
        assert!(parse("C|x\nI|y|not json\nR|z|\n").is_empty());
    }
}
