# Everything above is this update's own values; the rest is the same for every update.
set -uf
umask 077
export LC_ALL=C HOME="${HOME:-/root}" PATH="${PATH:-/usr/bin:/bin}:/usr/local/bin:/usr/bin:/usr/sbin:/bin:/sbin"
trap '' HUP
echo $$ > "$d/pid"
log="$d/last.log"
why=; failed=; answers=
say() { printf '%s|%s|%s\n' "$(date +%s)" "$1" "$(printf '%s' "${2:-}" | tr '\n|' '  ' | cut -c 1-400)" >> "$d/events"; }
reason() { grep -v '^[[:space:]]*$' "$log" | tail -n 2 | tr '\n' ' ' | cut -c 1-300; }
stopped() { [ -e "$d/stop" ]; }

topts=--numeric-owner
for o in --one-file-system --acls --selinux -S '--xattrs --xattrs-include=*'; do
  tar $topts $o -cf /dev/null -C / etc/passwd 2>/dev/null && topts="$topts $o"
done
copy_one() {
  say copy "$2"
  if [ -d "$2" ]; then tar $topts -cf "$d/data-$1.tar" -C "$2" . 2>>"$log"
  else tar $topts -cf "$d/data-$1.tar" -C "$(dirname -- "$2")" "./$(basename -- "$2")" 2>>"$log"; fi
}
restore_one() {
  [ -f "$d/data-$1.tar" ] || return 1
  if [ -d "$2" ]; then
    find "$2" -xdev -mindepth 1 -delete 2>/dev/null
    tar $topts -xpf "$d/data-$1.tar" -C "$2" 2>>"$log"
  else tar $topts -xpf "$d/data-$1.tar" -C "$(dirname -- "$2")" 2>>"$log"; fi
}

# What the app's published ports say to a plain request: 000 is no answer.
ask() { curl -s -o /dev/null -w '%{http_code}' --max-time 5 "http://$1/" 2>/dev/null; }
answers_now() { case "$(ask "$1")" in 000|5??|'') return 1;; esac; }
halt() { dc stop -t 60 >>"$log" 2>&1; }
start() { dc start $run >>"$log" 2>&1; }
recreate() { dc up --no-start --no-deps --force-recreate --no-build --pull never $scales $svcs >>"$log" 2>&1; }

# Waits until everything that ran before has been up for $settle seconds in a row,
# with passing health checks and the ports answering that answered before.
watch() {
  t0=$(date +%s); since=$t0; last=; ids=; failed=; why=
  for s in $run; do
    ids="$ids $(docker ps -aq --no-trunc --filter "label=com.docker.compose.project=$project" --filter "label=com.docker.compose.service=$s" --filter label=com.docker.compose.oneoff=False)"
  done
  while :; do
    sleep 2
    now=$(date +%s)
    if [ "$1" = new ] && stopped; then why="you stopped the update"; return 1; fi
    ok=1; sig=; wait="it didn't settle"
    st=$(docker inspect -f '{{index .Config.Labels "com.docker.compose.service"}}|{{.State.Status}}|{{.State.ExitCode}}|{{.RestartCount}}|{{if .State.Health}}{{.State.Health.Status}}{{else}}none{{end}}|{{.State.StartedAt}}|{{.State.OOMKilled}}|{{.Name}}' $ids 2>>"$log")
    [ -n "$st" ] || { why="its containers are gone"; return 1; }
    while IFS='|' read -r svc state code restarts health at oom name; do
      name=${name#/}
      sig="$sig$name$state$at"
      case "$state" in
        running) ;;
        exited|dead)
          failed=$name; why="$name stopped again (exit $code)"
          [ "$oom" = true ] && why="$name ran out of memory"
          return 1;;
        *) ok=0; wait="$name is $state";;
      esac
      if [ "${restarts:-0}" -ge 4 ]; then failed=$name; why="$name keeps stopping (exit $code)"; return 1; fi
      case " $sick " in *" $svc "*) continue;; esac
      case "$health" in
        unhealthy) failed=$name; why="the health check of $name fails"; return 1;;
        starting) ok=0; failed=$name; wait="the health check of $name didn't pass";;
      esac
    done <<EOT
$st
EOT
    [ "$sig" = "$last" ] || { since=$now; last=$sig; }
    if [ $ok = 1 ] && [ $((now-since)) -ge "$settle" ]; then
      for p in $answers; do answers_now "$p" || { ok=0; wait="nothing answers on port ${p##*:} any more"; }; done
      [ $ok = 1 ] && return 0
    fi
    [ $((now-t0)) -ge "$limit" ] && { why="$wait"; return 1; }
  done
}
keep_logs() {
  if [ -z "$failed" ]; then set -- $svcs; failed=$(dc ps -a --format '{{.Name}}' "$1" 2>/dev/null | head -n 1); fi
  [ -n "$failed" ] && docker logs --tail 60 "$failed" > "$d/fail.log" 2>&1
}
drop_copies() { rm -f "$d/copied"; for f in $(ls -1 "$d"); do case "$f" in data-*.tar) rm -f "$d/$f";; esac; done; }

go_back() {
  say back "$1"
  if ! docker image inspect "$old" >/dev/null 2>&1; then say stuck "the old image is no longer on this server"; exit 0; fi
  halt
  if [ -e "$d/copied" ]; then
    say restore
    if ! each_data restore_one; then say stuck "the data couldn't be put back: $(reason)"; exit 0; fi
  fi
  if docker tag "$old" "$ref" 2>>"$log" && recreate && start; then
    if watch old; then drop_copies; docker rmi "orbital-keep:$id" >/dev/null 2>&1; say undone "$1"; exit 0; fi
  else why=$(reason); fi
  say stuck "$why"
  exit 0
}
# Nothing was switched yet: start what was stopped.
leave() {
  if start && watch old; then drop_copies; docker rmi "orbital-keep:$id" >/dev/null 2>&1; say same "$1"
  else say stuck "${why:-$(reason)}"; fi
  exit 0
}

if [ "${1:-}" = back ]; then
  rm -f "$d/stop"
  [ -e "$d/switched" ] && go_back ""
  say back ""
  leave ""
fi

for p in $ports; do answers_now "$p" && answers="$answers $p"; done
if ! { docker tag "$old" "orbital-keep:$id" && docker image inspect "$new"; } >/dev/null 2>>"$log"; then
  say same "one of the two images is missing on this server: $(reason)"; exit 0
fi
say stop
halt || leave "the app couldn't be stopped: $(reason)"
stopped && leave "you stopped the update"
each_data copy_one || leave "its data couldn't be copied: $(reason)"
sync
: > "$d/copied"
stopped && leave "you stopped the update"
say switch
: > "$d/switched"
if ! { docker tag "$new" "$ref" 2>>"$log" && recreate && start; }; then
  why="the new version didn't start: $(reason)"; keep_logs; go_back "$why"
fi
say watch
if ! watch new; then keep_logs; go_back "$why"; fi
say ok
docker rmi "orbital-new:$slug" >/dev/null 2>&1
# Only the last update can be undone; one that went wrong keeps its copy.
for o in $(ls -1 "$base"); do
  [ "$o" != "$id" ] && [ "$(cat "$base/$o/project" 2>/dev/null)" = "$project" ] || continue
  case "$(tail -n 1 "$base/$o/events" 2>/dev/null)" in
    *'|ok|'*|*'|undone|'*|*'|same|'*) docker rmi "orbital-keep:$o" >/dev/null 2>&1; rm -rf -- "${base:?}/$o";;
  esac
done
exit 0
