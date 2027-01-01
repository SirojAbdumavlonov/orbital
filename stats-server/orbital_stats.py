#!/usr/bin/env python3
"""Orbital's usage statistics server: yours, on your server, nothing else involved.

Orbital (unless the user turned statistics off) sends small JSON events here:

    POST /v1/events
    {"install": "<uuid>", "session": "<uuid>", "event": "opened" | "active",
     "version": "1.3.4", "os": "macos", "arch": "aarch64",
     "connected": 2, "saved": 7, "minutes": 180,
     "types": {"sftp": 6, "s3": 1}, "errors": {"connect:AuthFailed": 2},
     "osVersion": "15", "distro": "ubuntu" (Linux), "language": "en",
     "theme": "dark", "updatedFrom": "1.3.3" (right after an update),
     "lastSession": "30mto2h", "settings": ["auto_updates"],
     "views": {"docker": 3}, "features": {"safe_save": 2},
     "crashes": {"sidebar": 1},
     "name": "only when the person chose Share details and wrote one"}

Only those fields are kept, each checked; anything else is dropped. Names of
pages, features and so on come from the fixed lists below (the same as in
crates/orbital-core/src/stats.rs, where a test compares them); a word this
server doesn't know yet counts as "other". Everything from "minutes" on may be
missing: older versions of Orbital don't send it. No IP address, no request
log, no cookies. Events are kept for 400 days.

Feedback (sent only when someone writes it in Orbital's Feedback page and
clicks Send; it doesn't need the statistics "yes"):

    POST /v1/feedback
    {"kind": "problem" | "idea" | "praise" | "other", "about": "Docker",
     "message": "…", "contact": "", "version": "1.4.1", "os": "macos",
     "arch": "aarch64"}

The message (up to 4000 characters) and the optional contact (up to 200,
for a reply) are what the person typed; nothing else about them is kept.

    GET /            the dashboard, the files in web/ (HTTP Basic auth: user
                     "orbital", the token)
    GET /v1/summary  its numbers as JSON (same auth)
                     ?from=YYYY-MM-DD&to=YYYY-MM-DD&version=1.20.0&os=macos
    GET /v1/feedback the feedback as JSON, newest first (same auth)
    GET /healthz     "ok"

Python 3.8+ standard library only. Settings come from the environment:

    ORBITAL_STATS_TOKEN   dashboard password (required to see anything)
    ORBITAL_STATS_DB      SQLite file (default /var/lib/orbital-stats/stats.db)
    ORBITAL_STATS_PORT    port on 127.0.0.1 (default 8787); put nginx with HTTPS in front

`python3 orbital_stats.py selftest` checks it without a network.
"""

import base64
import calendar
import hmac
import json
import os
import re
import sqlite3
import sys
import threading
import time
import urllib.parse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

UUID = re.compile(r"^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$")
VERSION = re.compile(r"^[0-9A-Za-z.+-]{1,32}$")
WORD = re.compile(r"^[a-z0-9_]{1,16}$")
EVENTS = ("opened", "active")
KINDS = ("problem", "idea", "praise", "other")
MAX_MESSAGE = 4000
MAX_ABOUT = 80
MAX_CONTACT = 200
MAX_FEEDBACK_BODY = 24 * 1024
# A spam brake: at most this many feedback messages are taken per hour, all senders together.
FEEDBACK_PER_HOUR = 60
KEEP_DAYS = 400
MAX_BODY = 16 * 1024
MAX_NAME = 80
ERROR_KEY = re.compile(r"^[a-z0-9_]{1,48}:[A-Za-z]{1,32}$")
NAME_KEY = re.compile(r"^[a-z0-9_-]{1,32}$")
TYPE_KEY = re.compile(r"^[a-z0-9]{1,16}$")
# Columns added after the first version, for databases made before them.
ADDED = (
    ("minutes", "INTEGER"), ("types", "TEXT"), ("errors", "TEXT"), ("name", "TEXT"),
    ("os_version", "TEXT"), ("distro", "TEXT"), ("language", "TEXT"), ("theme", "TEXT"), ("updated_from", "TEXT"),
    ("last_session", "TEXT"), ("views", "TEXT"), ("features", "TEXT"), ("crashes", "TEXT"), ("settings", "TEXT"),
)
HOUR = 3600
DAY = 24 * HOUR
WEEK = 7 * DAY
MONDAY = 4 * DAY  # 1970-01-05, so weeks start on Mondays
OS_VERSION = re.compile(r"^[0-9]{1,3}(\.[0-9]{1,3})?$")

VIEWS = (
    "files", "monitor", "terminal", "services", "activity", "home", "workspace", "activity_log", "security",
    "settings", "domains", "uptime", "snippets", "changes", "help", "handbook", "feedback", "recordings", "tls",
    "checkup", "setup", "timeline", "alerts", "logs", "logins", "processes", "disks", "network", "requests",
    "stacks", "deploy", "tunnels", "ports", "backups", "caches", "secaudit", "sshkeys", "users", "sudo",
    "whydown", "statuspage", "aisessions", "compare", "confighistory", "system", "updates", "packages", "kernel", "cleanup",
    "notes", "agent", "nginx", "apache", "caddy", "haproxy", "docker", "podman", "postgresql", "mysql", "redis",
    "mongodb", "php-fpm", "sshd", "fail2ban", "ufw", "firewalld", "certbot", "cron", "nodejs", "memcached",
    "supervisor", "chrony", "auto-updates", "wireguard", "node-exporter", "git", "tmux", "mosh", "htop",
    "rclone", "restic", "rabbitmq", "mosquitto", "varnish", "squid", "netdata",
)
FEATURES = (
    "connect", "terminal", "safe_save", "save_file", "upload", "download", "copy_between_servers", "find_files",
    "search_text", "archives", "new_website", "website_test", "diagnose_site", "certificate",
    "container_action", "compose_action", "image_action", "move_container", "service_action", "new_service",
    "install_software", "install_updates", "package_change", "deploy", "stack_action", "backup",
    "backup_schedule", "restore", "cron_change", "firewall_rule", "ban_address", "harden_ssh", "security_audit",
    "snippet", "tunnel", "ai_explain", "ai_agent", "server_alerts", "uptime_check", "status_page", "sql_query",
    "cleanup", "compare_servers", "ssh_key", "user_change", "recording", "add_server", "import_servers",
    "export_data", "import_data", "add_domain", "reboot", "feedback", "app_update",
    "ai_program", "ai_copy", "safe_update",
)
PARTS = (
    "sidebar", "server_header", "editor", "folder_panel", "new_website", "server_settings", "search",
    "messages", "dialog", "background",
)
SETTINGS = ("auto_updates", "restore_session", "terminal_tmux", "record_terminals", "health_alerts", "keep_running", "auto_lock", "compact")
SESSION_BANDS = ("under5m", "5to30m", "30mto2h", "2to8h", "over8h")
LANGUAGES = ("en", "ru", "uz")
THEMES = ("system", "light", "dark")
DISTROS = (
    "ubuntu", "debian", "fedora", "arch", "manjaro", "linuxmint", "pop", "opensuse", "rhel", "centos", "rocky",
    "almalinux", "kali", "nixos", "elementary", "zorin", "endeavouros", "gentoo", "other",
)
ERROR_KINDS = (
    "Ssh", "Sftp", "ConnectFailed", "AuthFailed", "UnknownHostKey", "HostKeyMismatch", "CodeRequired",
    "CredentialsRequired", "PresenceRequired", "Secret", "Db", "InvalidInput", "NotFound", "Remote",
    "PermissionDenied", "Conflict", "ValidationFailed", "PreflightFailed", "NotConnected", "Io", "Cancelled",
    "Other", "Failed",
)

# Saved servers per person, as ranges: (label, from, to).
SERVER_BANDS = (("0", 0, 0), ("1", 1, 1), ("2-5", 2, 5), ("6-10", 6, 10), ("11-25", 11, 25), ("26+", 26, 10**9))

SCHEMA = """
CREATE TABLE IF NOT EXISTS events (
  at INTEGER NOT NULL,          -- server time, seconds
  install TEXT NOT NULL,
  session TEXT NOT NULL,
  event TEXT NOT NULL,
  version TEXT NOT NULL,
  os TEXT NOT NULL,
  arch TEXT NOT NULL,
  connected INTEGER NOT NULL,
  saved INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS events_at ON events(at);
CREATE INDEX IF NOT EXISTS events_install ON events(install, at);
CREATE TABLE IF NOT EXISTS feedback (
  id INTEGER PRIMARY KEY,
  at INTEGER NOT NULL,          -- server time, seconds
  kind TEXT NOT NULL,
  about TEXT NOT NULL,
  message TEXT NOT NULL,
  contact TEXT NOT NULL,
  version TEXT NOT NULL,
  os TEXT NOT NULL,
  arch TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS feedback_at ON feedback(at);
"""


class Store:
    def __init__(self, path):
        if path != ":memory:":
            os.makedirs(os.path.dirname(path) or ".", exist_ok=True)
        self.db = sqlite3.connect(path, check_same_thread=False)
        self.db.executescript(SCHEMA)
        have = {r[1] for r in self.db.execute("PRAGMA table_info(events)")}
        for column, kind in ADDED:
            if column not in have:
                self.db.execute("ALTER TABLE events ADD COLUMN %s %s" % (column, kind))
        self.db.commit()
        self.lock = threading.Lock()
        self.pruned = 0

    def add(self, e, now=None):
        now = int(now if now is not None else time.time())
        row = {"at": now, **{k: json.dumps(v) if isinstance(v, (dict, list)) else v for k, v in e.items()}}
        with self.lock, self.db:
            self.db.execute(  # the column names are clean()'s, never the sender's
                "INSERT INTO events (%s) VALUES (%s)" % (", ".join(row), ",".join("?" * len(row))), list(row.values()))
            if now - self.pruned > DAY:
                self.db.execute("DELETE FROM events WHERE at < ?", (now - KEEP_DAYS * DAY,))
                self.pruned = now

    def add_feedback(self, f, now=None):
        """Stores one message; False when the hourly brake is reached."""
        now = int(now if now is not None else time.time())
        with self.lock, self.db:
            recent = self.db.execute("SELECT COUNT(*) FROM feedback WHERE at >= ?", (now - 3600,)).fetchone()[0]
            if recent >= FEEDBACK_PER_HOUR:
                return False
            self.db.execute(
                "INSERT INTO feedback (at, kind, about, message, contact, version, os, arch) VALUES (?,?,?,?,?,?,?,?)",
                (now, f["kind"], f["about"], f["message"], f["contact"], f["version"], f["os"], f["arch"]),
            )
        return True

    def feedback(self, limit=200):
        with self.lock:
            rows = self.db.execute(
                "SELECT id, at, kind, about, message, contact, version, os, arch FROM feedback ORDER BY at DESC, id DESC LIMIT ?",
                (limit,),
            ).fetchall()
        keys = ("id", "at", "kind", "about", "message", "contact", "version", "os", "arch")
        return [dict(zip(keys, r)) for r in rows]

    def rows(self, since, until, version=None, os_name=None):
        """The events between two times, oldest first, with their JSON columns read."""
        where, args = ["at >= ?", "at < ?"], [since, until]
        for column, value in (("version", version), ("os", os_name)):
            if value:
                where.append(column + " = ?")
                args.append(value)
        cols = ("at", "install", "event", "version", "os", "arch", "connected", "saved") + tuple(c for c, _ in ADDED)
        with self.lock:
            found = self.db.execute(
                "SELECT %s FROM events WHERE %s ORDER BY at" % (", ".join(cols), " AND ".join(where)), args).fetchall()
        rows = [dict(zip(cols, r)) for r in found]
        for r in rows:
            for column in ("types", "errors", "views", "features", "crashes", "settings"):
                r[column] = json.loads(r[column]) if r[column] else None
            # Newer apps say how many minutes they were open; each "active" of older ones was 30.
            if r["minutes"] is None:
                r["minutes"] = 30 if r["event"] == "active" else 0
        return rows

    def summary(self, now=None, since=None, until=None, version=None, os_name=None):
        """Numbers for the events between `since` and `until` (seconds; by default the last 30 days)."""
        now = int(now if now is not None else time.time())
        until = int(until if until is not None else now + 1)
        since = int(since if since is not None else now - 30 * DAY)
        rows = self.rows(since, until, version, os_name)
        with self.lock:
            q = lambda sql: self.db.execute(sql).fetchall()  # noqa: E731
            firsts = dict(q("SELECT install, MIN(at) FROM events GROUP BY install"))
            weeks = q("SELECT DISTINCT install, (at - %d) / %d FROM events" % (MONDAY, WEEK))
            versions_all = sorted((r[0] for r in q("SELECT DISTINCT version FROM events")), key=version_key, reverse=True)
            os_all = sorted(r[0] for r in q("SELECT DISTINCT os FROM events"))
        latest = {r["install"]: r for r in rows}  # rows are oldest first
        people = len(latest)
        active = lambda days: len({r["install"] for r in rows if r["at"] >= now - days * DAY})  # noqa: E731

        # A range still running is compared with the same stretch of the one before it.
        # Only a period we have data for from its start gives a fair comparison.
        passed = min(until, now + 1)
        length = until - since
        previous = None
        if firsts and min(firsts.values()) < since - length + DAY:
            before = self.rows(since - length, passed - length, version, os_name)
            previous = {**totals(before, firsts, since - length), "series": series(before, firsts, since - length, passed - length)}

        def known(column):
            """Each person's newest value of a field that older versions don't send."""
            found = {r["install"]: r[column] for r in rows if r[column] is not None}
            return list(found.values())

        types = {}
        for saved in known("types"):
            for k, n in saved.items():
                t = types.setdefault(k, {"type": k, "connections": 0, "people": 0})
                t["connections"] += n
                t["people"] += 1

        errors = {}
        for r in rows:
            for k, n in (r["errors"] or {}).items():
                action, _, kind = k.partition(":")
                e = errors.setdefault((action, kind, r["version"]), {"action": action, "kind": kind, "version": r["version"], "count": 0, "who": set()})
                e["count"] += n
                e["who"].add(r["install"])
        error_rows = sorted(errors.values(), key=lambda e: (-e["count"], e["action"]))[:100]
        for e in error_rows:
            e["people"] = len(e.pop("who"))

        updates = {}
        for r in rows:
            if r["updated_from"]:
                updates.setdefault((r["updated_from"], r["version"]), set()).add(r["install"])
        hours = [[0] * 24 for _ in range(7)]  # Monday first, UTC
        for r in rows:
            if r["event"] == "opened":
                t = time.gmtime(r["at"])
                hours[t.tm_wday][t.tm_hour] += 1
        system = {r["install"]: (r["os"], r["distro"] or "", r["os_version"]) for r in rows if r["os_version"] or r["distro"]}
        saved = [r["saved"] for r in latest.values()]
        now_totals = totals(rows, firsts, since)
        named = [
            {"name": r["name"], "version": r["version"], "os": r["os"], "last": r["at"]}
            for r in sorted(latest.values(), key=lambda r: -r["at"]) if r["name"]
        ]
        return {
            "from": time.strftime("%Y-%m-%d", time.gmtime(since)),
            "to": time.strftime("%Y-%m-%d", time.gmtime(until - 1)),
            "now": now,
            "people": len(firsts),
            "activeToday": active(1),
            "active7": active(7),
            "activeInRange": people,
            "newInRange": now_totals["new"],
            "hours": now_totals["hours"],
            "hoursPerPerson": now_totals["hoursPerPerson"],
            "avgConnected": round(sum(r["connected"] for r in rows) / len(rows), 1) if rows else 0,
            "avgSaved": round(sum(saved) / people, 1) if people else 0,
            "totals": now_totals,
            "previous": previous,
            "series": series(rows, firsts, since, passed),
            "hourly": hours,
            "retention": retention(weeks, (until - 1 - MONDAY) // WEEK, (now - MONDAY) // WEEK),
            # People on a version that sends the newer details, out of `activeInRange`.
            "detailed": len(known("views")),
            "versions": tally(r["version"] for r in latest.values()),
            "os": tally(r["os"] for r in latest.values()),
            "arch": tally(r["arch"] for r in latest.values()),
            "systems": [{"os": o, "distro": d, "version": v or "", "people": n} for (o, d, v), n in tally(system.values())],
            "languages": tally(known("language")),
            "themes": tally(known("theme")),
            "sessions": in_order(SESSION_BANDS, (r["last_session"] for r in rows)),
            "servers": [[label, sum(1 for n in saved if low <= n <= high)] for label, low, high in SERVER_BANDS],
            "settings": tally(x for on in known("settings") for x in on),
            "settingsKnown": len(known("settings")),
            "updates": sorted(({"from": a, "to": b, "people": len(who)} for (a, b), who in updates.items()), key=lambda u: (-u["people"], u["to"], u["from"])),
            "views": uses(rows, "views"),
            "features": uses(rows, "features"),
            "crashes": uses(rows, "crashes"),
            "types": sorted(types.values(), key=lambda t: (-t["connections"], t["type"])),
            "errors": error_rows,
            "named": named[:200],
            "allVersions": versions_all,
            "allOs": os_all,
        }


def version_key(v):
    """1.10.0 after 1.9.0, and a beta before its release."""
    main, _, pre = v.partition("-")
    return [int(x) if x.isdigit() else 0 for x in main.split(".")], pre == "", pre


def tally(values):
    """[value, how many], most first."""
    seen = {}
    for v in values:
        seen[v] = seen.get(v, 0) + 1
    return [[k, n] for k, n in sorted(seen.items(), key=lambda kv: (-kv[1], str(kv[0])))]


def in_order(names, values):
    seen = dict(tally(values))
    return [[n, seen.get(n, 0)] for n in names]


def uses(rows, column):
    """[{id, count, people}] of a column of counts, most people first."""
    out = {}
    for r in rows:
        for k, n in (r[column] or {}).items():
            u = out.setdefault(k, {"id": k, "count": 0, "who": set()})
            u["count"] += n
            u["who"].add(r["install"])
    found = [{"id": u["id"], "count": u["count"], "people": len(u["who"])} for u in out.values()]
    return sorted(found, key=lambda u: (-u["people"], -u["count"], u["id"]))


def totals(rows, firsts, since):
    """The headline numbers of some events that start at `since`."""
    who = {r["install"] for r in rows}
    crashed = {r["install"] for r in rows if r["crashes"]}
    counted = {r["install"] for r in rows if r["crashes"] is not None}
    hours = sum(r["minutes"] for r in rows) / 60
    new = sum(1 for i in who if firsts[i] >= since)
    return {
        "people": len(who),
        "new": new,
        "returning": len(who) - new,
        "opens": sum(1 for r in rows if r["event"] == "opened"),
        "hours": round(hours, 1),
        "hoursPerPerson": round(hours / len(who), 1) if who else 0,
        "errors": sum(sum((r["errors"] or {}).values()) for r in rows),
        # None, not 0, when nobody's version reports crashes.
        "crashes": sum(sum((r["crashes"] or {}).values()) for r in rows) if counted else None,
        # Of the people whose version reports crashes; None when nobody's does.
        "crashFree": round(100 * (1 - len(crashed) / len(counted)), 1) if counted else None,
    }


def series(rows, firsts, since, until):
    """Totals per hour (one day), per day, or per week (over 92 days), oldest first."""
    length = until - since
    step = HOUR if length <= DAY else DAY if length <= 92 * DAY + 1 else WEEK
    first = since - since % min(step, DAY)
    count = max(1, -(-(until - first) // step))
    parts = [[] for _ in range(count)]
    for r in rows:
        parts[(r["at"] - first) // step].append(r)
    out = []
    for i, part in enumerate(parts):
        t = totals(part, firsts, first + i * step)
        out.append({"at": first + i * step, "step": step,
                    **{k: t[k] or 0 for k in ("people", "new", "opens", "hours", "errors", "crashes")}})
    return out


def retention(weeks, last, current, shown=8):
    """Of the people first seen in each week, the share who used Orbital in each later week."""
    seen = {}
    for install, week in weeks:
        seen.setdefault(install, set()).add(week)
    out = []
    for start in range(last - shown + 1, last + 1):
        group = [w for w in seen.values() if min(w) == start]
        later = [round(100 * sum(1 for w in group if start + n in w) / len(group)) for n in range(1, min(last, current - 1) - start + 1)] if group else []
        out.append({"week": time.strftime("%Y-%m-%d", time.gmtime(start * WEEK + MONDAY)), "people": len(group), "back": later})
    return out


def counts(v, key):
    if not isinstance(v, dict):
        return {}
    good = {k: n for k, n in v.items() if key.match(str(k)) and isinstance(n, int) and not isinstance(n, bool) and 0 < n <= 100000}
    return dict(list(good.items())[:200])


def listed(v, allowed):
    """Counts under names from a fixed list; a well-formed name that isn't in it (a newer app's) counts as "other".
    None when the app doesn't send them."""
    if not isinstance(v, dict):
        return None
    out = {}
    for k, n in counts(v, NAME_KEY).items():
        k = k if k in allowed else "other"
        out[k] = out.get(k, 0) + n
    return out


def one_of(v, allowed):
    return v if isinstance(v, str) and v in allowed else None


def matching(v, pattern):
    return v if isinstance(v, str) and pattern.match(v) else None


def clean(body):
    """The event as stored, or None if anything is off."""
    try:
        e = json.loads(body)
    except (ValueError, UnicodeDecodeError):
        return None
    if not isinstance(e, dict):
        return None
    try:
        out = {
            "install": str(e["install"]),
            "session": str(e["session"]),
            "event": str(e["event"]),
            "version": str(e["version"]),
            "os": str(e["os"]),
            "arch": str(e["arch"]),
            "connected": e["connected"],
            "saved": e["saved"],
        }
    except KeyError:
        return None
    # Newer fields: absent from older apps; anything odd in them is dropped, not the event.
    minutes = e.get("minutes")
    out["minutes"] = minutes if isinstance(minutes, int) and not isinstance(minutes, bool) and 0 <= minutes <= 10080 else None
    out["types"] = counts(e.get("types"), TYPE_KEY)
    out["errors"] = {k: n for k, n in counts(e.get("errors"), ERROR_KEY).items() if k.partition(":")[2] in ERROR_KINDS}
    out["os_version"] = matching(e.get("osVersion"), OS_VERSION)
    out["distro"] = one_of(e.get("distro"), DISTROS)
    out["language"] = one_of(e.get("language"), LANGUAGES)
    out["theme"] = one_of(e.get("theme"), THEMES)
    out["updated_from"] = matching(e.get("updatedFrom"), VERSION)
    out["last_session"] = one_of(e.get("lastSession"), SESSION_BANDS)
    out["views"] = listed(e.get("views"), VIEWS)
    out["features"] = listed(e.get("features"), FEATURES)
    out["crashes"] = listed(e.get("crashes"), PARTS + VIEWS)
    settings = e.get("settings")
    out["settings"] = [x for x in SETTINGS if x in settings] if isinstance(settings, list) else None
    name = e.get("name")
    name = CONTROL.sub("", name).replace("\n", " ").strip()[:MAX_NAME] if isinstance(name, str) else ""
    out["name"] = name or None
    ok = (
        UUID.match(out["install"])
        and UUID.match(out["session"])
        and out["event"] in EVENTS
        and VERSION.match(out["version"])
        and WORD.match(out["os"])
        and WORD.match(out["arch"])
        and all(isinstance(out[k], int) and not isinstance(out[k], bool) and 0 <= out[k] <= 100000 for k in ("connected", "saved"))
    )
    return out if ok else None


CONTROL = re.compile(r"[\x00-\x08\x0b\x0c\x0e-\x1f\x7f]")


def text(v, limit, required=False):
    """A typed text field: control characters removed, trimmed, within its limit."""
    if not isinstance(v, str):
        return None
    v = CONTROL.sub("", v).strip()
    if (required and not v) or len(v) > limit:
        return None
    return v


def clean_feedback(body):
    """The feedback as stored, or None if anything is off."""
    try:
        f = json.loads(body)
    except (ValueError, UnicodeDecodeError):
        return None
    if not isinstance(f, dict):
        return None
    out = {
        "kind": f.get("kind"),
        "about": text(f.get("about", ""), MAX_ABOUT),
        "message": text(f.get("message"), MAX_MESSAGE, required=True),
        "contact": text(f.get("contact", ""), MAX_CONTACT),
        "version": str(f.get("version", "")),
        "os": str(f.get("os", "")),
        "arch": str(f.get("arch", "")),
    }
    ok = (
        out["kind"] in KINDS
        and out["about"] is not None
        and out["message"] is not None
        and out["contact"] is not None
        and VERSION.match(out["version"])
        and WORD.match(out["os"])
        and WORD.match(out["arch"])
    )
    return out if ok else None


WEB_TYPES = {".html": "text/html; charset=utf-8", ".js": "text/javascript; charset=utf-8", ".css": "text/css; charset=utf-8", ".woff2": "font/woff2"}


def web_files(folder=os.path.join(os.path.dirname(os.path.abspath(__file__)), "web")):
    """The dashboard's files, read once: address → (content, type). Only these can be asked for."""
    files = {}
    for where, _, names in os.walk(folder):
        for name in names:
            kind = WEB_TYPES.get(os.path.splitext(name)[1])
            if kind:
                path = os.path.join(where, name)
                with open(path, "rb") as f:
                    files["/" + os.path.relpath(path, folder).replace(os.sep, "/")] = (f.read(), kind)
    if "/index.html" in files:
        files["/"] = files["/index.html"]
    return files


# The page runs only its own script and talks only to this server.
PAGE_HEADERS = (
    ("Content-Security-Policy", "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src data:; font-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"),
    ("X-Content-Type-Options", "nosniff"),
    ("Referrer-Policy", "no-referrer"),
)


def filters(query):
    """(since, until, version, os) from a dashboard address; anything odd is ignored."""
    q = {k: v[0] for k, v in urllib.parse.parse_qs(query).items()}

    def day(name):
        try:
            return calendar.timegm(time.strptime(q.get(name, ""), "%Y-%m-%d"))
        except ValueError:
            return None

    since, until = day("from"), day("to")
    version, os_name = q.get("version", ""), q.get("os", "")
    return (
        since,
        until + DAY if until is not None else None,
        version if VERSION.match(version) else "",
        os_name if WORD.match(os_name) else "",
    )


def make_handler(store, token, web=None):
    web = web_files() if web is None else web

    class Handler(BaseHTTPRequestHandler):
        server_version = "orbital-stats"
        sys_version = ""

        def log_message(self, *args):  # no request log: it would hold IP addresses
            pass

        def send(self, code, body=b"", ctype="text/plain; charset=utf-8", extra=()):
            self.send_response(code)
            self.send_header("Content-Type", ctype)
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Cache-Control", "no-store")
            for k, v in extra:
                self.send_header(k, v)
            self.end_headers()
            self.wfile.write(body)

        def authorized(self):
            if not token:
                return False
            got = self.headers.get("Authorization", "")
            want = "Basic " + base64.b64encode(f"orbital:{token}".encode()).decode()
            return hmac.compare_digest(got.encode(), want.encode())

        def do_POST(self):
            limit = {"/v1/events": MAX_BODY, "/v1/feedback": MAX_FEEDBACK_BODY}.get(self.path)
            if limit is None:
                return self.send(404)
            try:
                n = int(self.headers.get("Content-Length") or 0)
            except ValueError:
                return self.send(400)
            if n <= 0 or n > limit:
                return self.send(413 if n > limit else 400)
            body = self.rfile.read(n)
            if self.path == "/v1/feedback":
                f = clean_feedback(body)
                if f is None:
                    return self.send(400)
                return self.send(204 if store.add_feedback(f) else 429)
            e = clean(body)
            if e is None:
                return self.send(400)
            store.add(e)
            self.send(204)

        def do_GET(self):
            url = urllib.parse.urlsplit(self.path)
            path = url.path
            if path == "/healthz":
                return self.send(200, b"ok")
            if path not in ("/", "/v1/summary", "/v1/feedback") and path not in web:
                return self.send(404)
            if not self.authorized():
                return self.send(401, b"sign in", extra=[("WWW-Authenticate", 'Basic realm="Orbital usage"')])
            if path == "/v1/feedback":
                return self.send(200, json.dumps(store.feedback()).encode(), "application/json")
            if path == "/v1/summary":
                since, until, version, os_name = filters(url.query)
                s = store.summary(since=since, until=until, version=version, os_name=os_name)
                return self.send(200, json.dumps(s).encode(), "application/json")
            if path not in web:
                return self.send(500, b"The dashboard's files are missing: put the web folder next to orbital_stats.py and restart.")
            body, kind = web[path]
            self.send(200, body, kind, extra=PAGE_HEADERS)

    return Handler


def selftest_details(ev, a, b, now):
    """The details newer apps send: only known words are kept, and they add up."""
    sent = clean(json.dumps(ev(
        a, osVersion="15", language="ru", theme="dark", updatedFrom="1.3.3", lastSession="2to8h",
        settings=["auto_lock", "db.internal"], views={"docker": 3, "brand_new_page": 2, "db.internal": 1, "/etc/shadow": 4},
        features={"safe_save": 2, "rm -rf": 1}, crashes={"sidebar": 1},
        errors={"connect:AuthFailed": 1, "connect:Hunter": 1})).encode())
    assert sent["views"] == {"docker": 3, "other": 2} and sent["features"] == {"safe_save": 2}, sent
    assert sent["settings"] == ["auto_lock"] and sent["errors"] == {"connect:AuthFailed": 1}, sent
    odd = clean(json.dumps(ev(
        b, osVersion="15 on db.internal", distro="acme", language=["ru"], theme="/etc", updatedFrom="a b", lastSession="yesterday",
        settings="all", views="docker", features=[1], crashes={"sidebar": -1})).encode())
    assert odd and [odd[k] for k in ("os_version", "distro", "language", "theme", "updated_from", "last_session", "settings", "views", "features")] == [None] * 9 and odd["crashes"] == {}, odd
    s = Store(":memory:")
    s.add(sent, now)
    s.add(clean(json.dumps(ev(a, "opened", views={"docker": 1}, crashes={})).encode()), now - DAY)
    s.add(clean(json.dumps(ev(b, "opened", os="linux", distro="ubuntu", osVersion="24.04", saved=30, views={"files": 1, "docker": 1}, crashes={})).encode()), now - 2 * DAY)
    s.add(clean(json.dumps(ev(b, "opened")).encode()), now - 9 * DAY)  # an older app
    s.add(clean(json.dumps(ev(b)).encode()), now - 15 * DAY)
    x = s.summary(now, since=now - 7 * DAY)
    assert x["views"][0] == {"id": "docker", "count": 5, "people": 2}, x["views"]
    assert x["updates"] == [{"from": "1.3.3", "to": "1.3.4", "people": 1}] and x["languages"] == [["ru", 1]], x
    assert {"os": "linux", "distro": "ubuntu", "version": "24.04", "people": 1} in x["systems"], x["systems"]
    assert dict(x["sessions"])["2to8h"] == 1 and dict(x["servers"])["26+"] == 1 and x["settings"] == [["auto_lock", 1]], x
    assert x["totals"]["crashFree"] == 50.0 and x["totals"]["new"] == 1 and x["detailed"] == 2, x["totals"]
    assert x["previous"]["people"] == 1 and x["previous"]["crashFree"] is None, x["previous"]
    assert len(x["previous"]["series"]) == len(x["series"]) == 8, x
    assert sum(map(sum, x["hourly"])) == 2, x["hourly"]
    assert sum(w["people"] for w in x["retention"]) == 2 and any(w["back"] and max(w["back"]) == 100 for w in x["retention"]), x["retention"]
    long = s.summary(now, since=now - 200 * DAY)
    assert long["series"][0]["step"] == WEEK and sum(p["opens"] for p in long["series"]) == 3, long["series"]
    assert version_key("1.10.0") > version_key("1.9.0") > version_key("1.9.0-beta.1")


def selftest():
    s = Store(":memory:")
    ev = lambda install, event="active", **kw: {  # noqa: E731
        "install": install, "session": "00000000-0000-4000-8000-000000000001", "event": event,
        "version": "1.3.4", "os": "macos", "arch": "aarch64", "connected": 1, "saved": 3, **kw,
    }
    a, b = "11111111-1111-4111-8111-111111111111", "22222222-2222-4222-8222-222222222222"
    good = json.dumps(ev(a, "opened")).encode()
    assert clean(good)["install"] == a
    # Extra fields are dropped; bad values refused.
    assert "host" not in clean(json.dumps({**ev(a), "host": "db.internal"}).encode())
    for bad in [b"", b"[]", b"{", json.dumps(ev("not-a-uuid")).encode(), json.dumps(ev(a, "login")).encode(),
                json.dumps(ev(a, os="mac os")).encode(), json.dumps(ev(a, connected=-1)).encode(),
                json.dumps(ev(a, saved=True)).encode(), json.dumps(ev(a, version="1.0; drop")).encode()]:
        assert clean(bad) is None, bad
    now = 1_800_000_000
    s.add(clean(good), now - 40 * DAY)
    for i in range(4):
        s.add(clean(json.dumps(ev(a)).encode()), now - i * 60)
    s.add(clean(json.dumps(ev(b, "opened", os="linux", connected=3, saved=9)).encode()), now - 2 * DAY)
    r = s.summary(now)
    assert r["people"] == 2 and r["activeToday"] == 1 and r["active7"] == 2 and r["activeInRange"] == 2, r
    assert r["hours"] == 2.0 and r["hoursPerPerson"] == 1.0, r
    assert dict(r["os"]) == {"macos": 1, "linux": 1}, r
    assert len(r["series"]) == 31 and r["series"][-1]["people"] == 1, r["series"]
    assert r["previous"] is None, "no fair comparison without data for the whole earlier period"
    assert r["detailed"] == 0 and r["views"] == [] and r["totals"]["crashFree"] is None, "older apps don't send these"
    # Newer fields: counted, filtered by date and version; odd ones dropped, not the event.
    s2 = Store(":memory:")
    s2.add(clean(json.dumps(ev(a, minutes=180, types={"sftp": 3, "a b": 1}, errors={"connect:AuthFailed": 2, "x y": 1}, name=" Alex\x07 ")).encode()), now)
    s2.add(clean(json.dumps(ev(b, "opened", version="1.4.0", types={"sftp": 1, "s3": 2}, errors="nonsense")).encode()), now - 100)
    s2.add(clean(json.dumps(ev(b)).encode()), now - 60 * DAY)
    x = s2.summary(now)
    assert x["hours"] == 3.0 and x["activeInRange"] == 2 and x["newInRange"] == 1, x
    assert x["types"][0] == {"type": "sftp", "connections": 4, "people": 2}, x["types"]
    assert x["errors"] == [{"action": "connect", "kind": "AuthFailed", "version": "1.3.4", "count": 2, "people": 1}], x["errors"]
    assert [n["name"] for n in x["named"]] == ["Alex"], x["named"]
    assert s2.summary(now, version="1.4.0")["activeInRange"] == 1
    assert s2.summary(now, since=now - 70 * DAY, until=now - 50 * DAY)["activeInRange"] == 1
    assert filters("from=2027-01-01&to=2027-01-02&version=1.4.0&os=bad%20os")[2:] == ("1.4.0", "")
    f_since, f_until = filters("from=2027-01-01&to=2027-01-02")[:2]
    assert f_until - f_since == 2 * DAY and filters("from=junk")[0] is None
    selftest_details(ev, a, b, now)
    # A database from before these columns gets them.
    import tempfile
    with tempfile.TemporaryDirectory() as d:
        old = os.path.join(d, "old.db")
        c = sqlite3.connect(old)
        c.executescript(SCHEMA)
        c.execute("INSERT INTO events VALUES (?,?,?,?,?,?,?,?,?)", (now, a, a, "active", "1.3.4", "macos", "aarch64", 1, 2))
        c.commit()
        c.close()
        upgraded = Store(old)
        assert upgraded.summary(now + 1)["hours"] == 0.5
        upgraded.add(clean(json.dumps(ev(b, views={"docker": 1})).encode()), now)
        both = Store(old).summary(now + 1)  # and opening it again changes nothing
        assert both["activeInRange"] == 2 and both["detailed"] == 1, both
    # Old events go once a day.
    s.add(clean(json.dumps(ev(b)).encode()), now + KEEP_DAYS * DAY)
    assert s.db.execute("SELECT COUNT(*) FROM events WHERE at < ?", (now,)).fetchone()[0] == 0
    # Feedback: typed text is kept as typed (minus control characters), the rest checked.
    fb = lambda **kw: json.dumps({"kind": "idea", "about": "Docker", "message": "  Add <b>compose</b> logs\x07 ", "contact": "",  # noqa: E731
                                  "version": "1.4.1", "os": "macos", "arch": "aarch64", **kw}).encode()
    f = clean_feedback(fb())
    assert f and f["message"] == "Add <b>compose</b> logs" and f["about"] == "Docker", f
    assert "ip" not in clean_feedback(fb(ip="203.0.113.9"))
    for bad in [fb(kind="spam"), fb(message="   "), fb(message="x" * (MAX_MESSAGE + 1)), fb(contact="x" * 201),
                fb(about=["Docker"]), fb(os="mac os"), fb(version="1; drop"), b"[]", b"{"]:
        assert clean_feedback(bad) is None, bad
    assert s.add_feedback(f, now) is True
    assert s.add_feedback(clean_feedback(fb(kind="problem", contact="me@example.com")), now + 1) is True
    items = s.feedback()
    assert [i["kind"] for i in items] == ["problem", "idea"] and items[0]["contact"] == "me@example.com", items
    # The dashboard writes people's words as text only, never as HTML.
    web = web_files()
    assert {"/", "/app.js", "/style.css"} <= set(web), "the web folder must be next to orbital_stats.py"
    assert not re.search(rb"innerHTML|outerHTML|insertAdjacentHTML|document\.write|\beval\(", web["/app.js"][0])
    assert b"http" not in web["/"][0].replace(b"http://www.w3.org/2000/svg", b""), "nothing is loaded from elsewhere"
    for i in range(FEEDBACK_PER_HOUR - 2):
        assert s.add_feedback(f, now + 2 + i)
    assert s.add_feedback(f, now + 100) is False, "hourly brake"
    assert s.add_feedback(f, now + 3700) is True
    print("selftest ok")


def main():
    if sys.argv[1:] == ["selftest"]:
        return selftest()
    token = os.environ.get("ORBITAL_STATS_TOKEN", "")
    if len(token) < 16:
        sys.exit("set ORBITAL_STATS_TOKEN (16+ characters) for the dashboard")
    store = Store(os.environ.get("ORBITAL_STATS_DB", "/var/lib/orbital-stats/stats.db"))
    port = int(os.environ.get("ORBITAL_STATS_PORT", "8787"))
    srv = ThreadingHTTPServer(("127.0.0.1", port), make_handler(store, token))
    print(f"orbital-stats listening on 127.0.0.1:{port}", flush=True)
    srv.serve_forever()


if __name__ == "__main__":
    main()
