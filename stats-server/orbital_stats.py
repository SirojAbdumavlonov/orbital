#!/usr/bin/env python3
"""Orbital's usage statistics server: yours, on your server, nothing else involved.

Orbital (unless the user turned statistics off) sends small JSON events here:

    POST /v1/events
    {"install": "<uuid>", "session": "<uuid>", "event": "opened" | "active",
     "version": "1.3.4", "os": "macos", "arch": "aarch64",
     "connected": 2, "saved": 7, "minutes": 180,
     "types": {"sftp": 6, "s3": 1}, "errors": {"connect:AuthFailed": 2},
     "name": "only when the person chose Share details and wrote one"}

Only those fields are kept, each checked; anything else is dropped. No IP
address, no request log, no cookies. Events are kept for 400 days.

Feedback (sent only when someone writes it in Orbital's Feedback page and
clicks Send; it doesn't need the statistics "yes"):

    POST /v1/feedback
    {"kind": "problem" | "idea" | "praise" | "other", "about": "Docker",
     "message": "…", "contact": "", "version": "1.4.1", "os": "macos",
     "arch": "aarch64"}

The message (up to 4000 characters) and the optional contact (up to 200,
for a reply) are what the person typed; nothing else about them is kept.

    GET /            the dashboard (HTTP Basic auth: user "orbital", the token)
                     ?from=YYYY-MM-DD&to=YYYY-MM-DD&version=1.20.0&os=macos
    GET /v1/summary  the same numbers as JSON (same auth, same filters)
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
import html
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
TYPE_KEY = re.compile(r"^[a-z0-9]{1,16}$")
# Columns added after the first version, for databases made before them.
ADDED = (("minutes", "INTEGER"), ("types", "TEXT"), ("errors", "TEXT"), ("name", "TEXT"))
DAY = 86400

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
        with self.lock, self.db:
            self.db.execute(
                "INSERT INTO events (at, install, session, event, version, os, arch, connected, saved, minutes, types, errors, name) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?)",
                (now, e["install"], e["session"], e["event"], e["version"], e["os"], e["arch"], e["connected"], e["saved"],
                 e.get("minutes"), json.dumps(e.get("types") or {}), json.dumps(e.get("errors") or {}), e.get("name")),
            )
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

    def summary(self, now=None, since=None, until=None, version=None, os_name=None):
        """Numbers for the events between `since` and `until` (seconds; by default the last 30 days)."""
        now = int(now if now is not None else time.time())
        until = int(until if until is not None else now + 1)
        since = int(since if since is not None else now - 30 * DAY)
        where, args = ["at >= ?", "at < ?"], [since, until]
        for column, value in (("version", version), ("os", os_name)):
            if value:
                where.append(column + " = ?")
                args.append(value)
        cols = ("at", "install", "event", "version", "os", "connected", "saved", "minutes", "types", "errors", "name")
        with self.lock:
            rows = [dict(zip(cols, r)) for r in self.db.execute(
                "SELECT %s FROM events WHERE %s ORDER BY at" % (", ".join(cols), " AND ".join(where)), args)]
            q = lambda sql, *a: self.db.execute(sql, a).fetchall()  # noqa: E731
            everyone = q("SELECT COUNT(DISTINCT install) FROM events")[0][0]
            firsts = dict(q("SELECT install, MIN(at) FROM events GROUP BY install"))
            versions_all = sorted((r[0] for r in q("SELECT DISTINCT version FROM events")), reverse=True)
            os_all = sorted(r[0] for r in q("SELECT DISTINCT os FROM events"))
        active = lambda days: len({r["install"] for r in rows if r["at"] >= now - days * DAY})  # noqa: E731
        latest = {r["install"]: r for r in rows}  # rows are oldest first
        people = len(latest)
        # Newer apps say how many minutes they were open; each "active" of older ones was 30.
        minutes = sum(r["minutes"] if r["minutes"] is not None else (30 if r["event"] == "active" else 0) for r in rows)

        def count_by(key):
            seen = {}
            for r in latest.values():
                seen[r[key]] = seen.get(r[key], 0) + 1
            return sorted(seen.items(), key=lambda kv: (-kv[1], kv[0]))

        def read(text):
            try:
                v = json.loads(text or "{}")
                return v if isinstance(v, dict) else {}
            except ValueError:
                return {}

        types = {}
        for r in latest.values():
            for k, n in read(r["types"]).items():
                t = types.setdefault(k, {"type": k, "connections": 0, "people": 0})
                t["connections"] += n
                t["people"] += 1
        errors = {}
        for r in rows:
            for k, n in read(r["errors"]).items():
                action, _, kind = k.partition(":")
                e = errors.setdefault((action, kind, r["version"]), {"action": action, "kind": kind, "version": r["version"], "count": 0, "who": set()})
                e["count"] += n
                e["who"].add(r["install"])
        error_rows = sorted(errors.values(), key=lambda e: (-e["count"], e["action"]))[:100]
        for e in error_rows:
            e["people"] = len(e.pop("who"))
        # Every day of the range, newest last (at most the last 92).
        days = []
        last = (min(until, now + 1) - 1) // DAY
        first = max(since // DAY, last - 91)
        for day in range(first, last + 1):
            start = day * DAY
            days.append({
                "day": time.strftime("%Y-%m-%d", time.gmtime(start)),
                "people": len({r["install"] for r in rows if start <= r["at"] < start + DAY}),
                "new": sum(1 for at in firsts.values() if start <= at < start + DAY),
            })
        named = [
            {"name": r["name"], "version": r["version"], "os": r["os"], "last": r["at"]}
            for r in sorted(latest.values(), key=lambda r: -r["at"]) if r["name"]
        ]
        return {
            "from": time.strftime("%Y-%m-%d", time.gmtime(since)),
            "to": time.strftime("%Y-%m-%d", time.gmtime(until - 1)),
            "people": everyone,
            "activeToday": active(1),
            "active7": active(7),
            "activeInRange": people,
            "newInRange": sum(1 for at in firsts.values() if since <= at < until),
            "hours": round(minutes / 60, 1),
            "hoursPerPerson": round(minutes / 60 / people, 1) if people else 0,
            "avgConnected": round(sum(r["connected"] for r in rows) / len(rows), 1) if rows else 0,
            "avgSaved": round(sum(r["saved"] for r in latest.values()) / people, 1) if people else 0,
            "versions": count_by("version"),
            "os": count_by("os"),
            "types": sorted(types.values(), key=lambda t: (-t["connections"], t["type"])),
            "errors": error_rows,
            "named": named[:200],
            "allVersions": versions_all,
            "allOs": os_all,
            "daily": days,
        }


def counts(v, key):
    if not isinstance(v, dict):
        return {}
    good = {k: n for k, n in v.items() if key.match(str(k)) and isinstance(n, int) and not isinstance(n, bool) and 0 < n <= 100000}
    return dict(list(good.items())[:50])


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
    out["errors"] = counts(e.get("errors"), ERROR_KEY)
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


def feedback_html(items):
    if not items:
        return "<p>No feedback yet.</p>"
    out = []
    for f in items:
        when = time.strftime("%Y-%m-%d %H:%M", time.gmtime(f["at"]))
        meta = " · ".join(html.escape(x) for x in (f["kind"], f["about"], f"Orbital {f['version']}", f["os"]) if x)
        contact = f"<div class=contact>Reply to: {html.escape(f['contact'])}</div>" if f["contact"] else ""
        out.append(
            f"<article class='fb {html.escape(f['kind'])}'><header><b>{meta}</b><span>{when}</span></header>"
            f"<div class=msg>{html.escape(f['message'])}</div>{contact}</article>"
        )
    return "".join(out)


def page(s, items=(), version="", os_name=""):
    top = max([d["people"] for d in s["daily"]] + [1])
    rows = "".join(
        f"<tr><td>{d['day']}</td><td>{d['people']}</td><td>{d['new']}</td>"
        f"<td><div class=bar style='width:{min(100, d['people'] * 100 // top)}%'></div></td></tr>"
        for d in reversed(s["daily"])
    )
    esc = lambda v: html.escape(str(v))  # noqa: E731
    lst = lambda kv: "".join(f"<li><b>{esc(k)}</b> {n}</li>" for k, n in kv) or "<li>—</li>"  # noqa: E731
    card = lambda label, value, hint="": f"<div class=card><small>{label}</small><b>{value}</b><span>{hint}</span></div>"  # noqa: E731
    table = lambda head, body: f"<table><tr>{''.join(f'<th>{h}</th>' for h in head)}</tr>{body}</table>" if body else "<p>Nothing in these dates.</p>"  # noqa: E731
    types = "".join(f"<tr><td>{esc(t['type'])}</td><td>{t['connections']}</td><td>{t['people']}</td></tr>" for t in s["types"])
    errors = "".join(
        f"<tr><td>{esc(e['action'])}</td><td>{esc(e['kind'])}</td><td>{esc(e['version'])}</td><td>{e['count']}</td><td>{e['people']}</td></tr>"
        for e in s["errors"]
    )
    named = "".join(
        f"<tr><td>{esc(n['name'])}</td><td>{esc(n['version'])}</td><td>{esc(n['os'])}</td><td>{time.strftime('%Y-%m-%d %H:%M', time.gmtime(n['last']))}</td></tr>"
        for n in s["named"]
    )
    options = lambda values, chosen: "<option value=''>All</option>" + "".join(  # noqa: E731
        f"<option{' selected' if v == chosen else ''}>{esc(v)}</option>" for v in values
    )
    today = time.time()
    day = lambda back: time.strftime("%Y-%m-%d", time.gmtime(today - back * DAY))  # noqa: E731
    quick = " ".join(f"<a href='?from={day(n - 1)}&to={day(0)}'>{label}</a>" for n, label in ((1, "Today"), (7, "7 days"), (30, "30 days"), (90, "90 days")))
    return f"""<!doctype html><meta charset=utf-8><meta name=viewport content="width=device-width,initial-scale=1">
<title>Orbital usage</title>
<style>
:root{{--bg:#12161d;--card:#1a2029;--ink:#e6e9ef;--dim:#8a93a3;--amber:#f0b44c;--line:#262e3a}}
@media (prefers-color-scheme: light){{:root{{--bg:#f4f5f7;--card:#fff;--ink:#1b2230;--dim:#667085;--line:#e3e6eb}}}}
body{{margin:0;background:var(--bg);color:var(--ink);font:14px/1.5 -apple-system,"IBM Plex Sans",system-ui,sans-serif}}
main{{max-width:960px;margin:0 auto;padding:24px 16px}}
.filters{{display:flex;flex-wrap:wrap;gap:10px;align-items:center;margin-bottom:18px;color:var(--dim)}}.filters input,.filters select,.filters button{{background:var(--card);color:var(--ink);border:1px solid var(--line);border-radius:6px;padding:4px 8px;font:inherit}}
.filters a{{color:var(--amber);margin-right:8px}}.scroll{{max-height:420px;overflow:auto}}h1{{font-size:20px;margin:0 0 4px}}p{{color:var(--dim);margin:0 0 20px}}
.cards{{display:grid;grid-template-columns:repeat(auto-fit,minmax(170px,1fr));gap:10px;margin-bottom:22px}}
.card{{background:var(--card);border:1px solid var(--line);border-radius:10px;padding:12px 14px;display:flex;flex-direction:column}}
.card small{{color:var(--dim)}}.card b{{font-size:26px}}.card span{{color:var(--dim);font-size:12px}}
.cols{{display:grid;grid-template-columns:2fr 1fr;gap:16px}}@media (max-width:700px){{.cols{{grid-template-columns:1fr}}}}
table{{width:100%;border-collapse:collapse}}td,th{{padding:5px 6px;border-bottom:1px solid var(--line);text-align:left;font-variant-numeric:tabular-nums}}
th{{color:var(--dim);font-weight:500}}.bar{{height:8px;background:var(--amber);border-radius:4px;min-width:2px}}
ul{{list-style:none;padding:0;margin:0 0 16px}}li{{padding:3px 0;border-bottom:1px solid var(--line)}}li b{{display:inline-block;min-width:90px}}
h2{{font-size:14px;color:var(--dim);font-weight:500;margin:0 0 8px}}
.fb{{background:var(--card);border:1px solid var(--line);border-left:3px solid var(--dim);border-radius:8px;padding:10px 12px;margin-bottom:8px}}
.fb.problem{{border-left-color:#e5645a}}.fb.idea{{border-left-color:var(--amber)}}.fb.praise{{border-left-color:#4fbf8b}}
.fb header{{display:flex;justify-content:space-between;gap:10px;color:var(--dim);font-size:12px;margin-bottom:4px}}.fb header b{{color:var(--ink);font-weight:500}}
.msg{{white-space:pre-wrap;overflow-wrap:anywhere}}.contact{{color:var(--dim);font-size:12px;margin-top:6px}}
</style>
<main>
<h1>Orbital usage</h1><p>Anonymous counts from copies of Orbital with statistics on. Dates and times in UTC.</p>
<form method=get class=filters>
<label>From <input type=date name=from value="{s['from']}"></label>
<label>To <input type=date name=to value="{s['to']}"></label>
<label>Version <select name=version>{options(s['allVersions'], version)}</select></label>
<label>System <select name=os>{options(s['allOs'], os_name)}</select></label>
<button>Show</button> <span>{quick}</span>
</form>
<div class=cards>
{card("People, all time", s["people"])}
{card("Active today", s["activeToday"], "last 24 hours, within these dates")}
{card("Active this week", s["active7"], "last 7 days, within these dates")}
{card("Active in these dates", s["activeInRange"], f"{s['newInRange']} new")}
{card("Hours open", f"{s['hours']:g}", f"{s['hoursPerPerson']:g} h per person")}
{card("Servers per person", f"{s['avgSaved']:g}", f"saved · {s['avgConnected']:g} connected at a time")}
</div>
<div class=cols>
<div><h2>By day</h2><div class=scroll>{table(("Day", "People", "New", ""), rows)}</div></div>
<div><h2>Versions</h2><ul>{lst(s["versions"])}</ul><h2>Systems</h2><ul>{lst(s["os"])}</ul>
<h2>Connection types</h2>{table(("Type", "Saved", "People"), types)}</div>
</div>
<h2 style="margin-top:24px">Errors</h2>{table(("Action", "Kind", "Version", "Times", "People"), errors)}
<h2 style="margin-top:24px">People who chose to share their name</h2>{table(("Name or contact", "Version", "System", "Last seen"), named)}
<h2 style="margin-top:24px">Feedback (newest first)</h2>
{feedback_html(items)}
</main>"""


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


def make_handler(store, token):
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
            if path not in ("/", "/v1/summary", "/v1/feedback"):
                return self.send(404)
            if not self.authorized():
                return self.send(401, b"sign in", extra=[("WWW-Authenticate", 'Basic realm="Orbital usage"')])
            if path == "/v1/feedback":
                return self.send(200, json.dumps(store.feedback()).encode(), "application/json")
            since, until, version, os_name = filters(url.query)
            s = store.summary(since=since, until=until, version=version, os_name=os_name)
            if path == "/v1/summary":
                return self.send(200, json.dumps(s).encode(), "application/json")
            items = [f for f in store.feedback()
                     if (since is None or f["at"] >= since) and (until is None or f["at"] < until)
                     and (not version or f["version"] == version) and (not os_name or f["os"] == os_name)]
            self.send(200, page(s, items, version, os_name).encode(), "text/html; charset=utf-8")

    return Handler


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
    assert len(r["daily"]) == 31 and r["daily"][-1]["people"] == 1, r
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
    assert "Alex" in page(x) and "connect" in page(x)
    assert "<script>" not in page(s2.summary(now), (), "<script>", "")
    # A database from before these columns gets them.
    import tempfile
    with tempfile.TemporaryDirectory() as d:
        old = os.path.join(d, "old.db")
        c = sqlite3.connect(old)
        c.executescript(SCHEMA)
        c.execute("INSERT INTO events VALUES (?,?,?,?,?,?,?,?,?)", (now, a, a, "active", "1.3.4", "macos", "aarch64", 1, 2))
        c.commit()
        c.close()
        assert Store(old).summary(now + 1)["hours"] == 0.5
    assert "<title>Orbital usage</title>" in page(r)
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
    shown = page(r, items)
    assert "&lt;b&gt;compose&lt;/b&gt;" in shown and "<b>compose</b>" not in shown, "feedback must be escaped"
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
