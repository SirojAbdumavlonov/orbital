#!/usr/bin/env python3
"""Orbital status page: asks each address once and writes a static page. Stdlib only, Python 3.6+.

Run every minute by orbital-status.timer as `nobody`. Paths can be moved with ORBITAL_STATUS_* for tests.
"""
import html, json, os, ssl, sys, time
from urllib import error, request

CONFIG = os.environ.get("ORBITAL_STATUS_CONFIG", "/opt/orbital-status/config.json")
STATE = os.environ.get("ORBITAL_STATUS_STATE", "/var/lib/orbital-status/history.json")
OUT = os.environ.get("ORBITAL_STATUS_OUT", "/var/www/orbital-status/index.html")
DAYS = 90


def ask(url):
    req = request.Request(url, headers={"User-Agent": "orbital-status"})
    try:
        with request.urlopen(req, timeout=10) as r:
            return r.status < 400
    except error.HTTPError as e:
        # A page behind a sign-in is still up.
        return e.code in (401, 403)
    except Exception:
        return False


def ask_twice(url):
    if ask(url):
        return True
    time.sleep(3)
    return ask(url)


def record(history, url, up, now):
    h = history.setdefault(url, {"days": {}})
    day = time.strftime("%Y-%m-%d", time.gmtime(now))
    ok, total = h["days"].get(day, [0, 0])
    h["days"][day] = [ok + (1 if up else 0), total + 1]
    for old in sorted(h["days"])[:-DAYS]:
        del h["days"][old]
    h["up"] = up
    return h


def bars(h, now):
    out = []
    for back in range(DAYS - 1, -1, -1):
        day = time.strftime("%Y-%m-%d", time.gmtime(now - back * 86400))
        v = h["days"].get(day)
        if not v:
            out.append('<i title="%s: no data"></i>' % day)
        else:
            pct = 100.0 * v[0] / v[1]
            cls = "ok" if pct >= 99.5 else "warn" if pct >= 95 else "bad"
            out.append('<i class="%s" title="%s: %.2f%% up"></i>' % (cls, day, pct))
    return "".join(out)


def uptime(h):
    ok = sum(v[0] for v in h["days"].values())
    total = sum(v[1] for v in h["days"].values())
    return "%.2f%%" % (100.0 * ok / total) if total else ""


def render(config, history, now):
    checks = config["checks"]
    down = [c for c in checks if not history[c["url"]]["up"]]
    if not down:
        headline, cls = "Everything is working", "ok"
    elif len(down) == len(checks):
        headline, cls = "Everything is down", "bad"
    else:
        headline, cls = "Some things are not working", "warn"
    rows = []
    for c in checks:
        h = history[c["url"]]
        rows.append(
            '<section><header><b>%s</b><span class="%s">%s</span></header><div class="bars">%s</div>'
            '<footer><span>90 days ago</span><span>%s up</span><span>today</span></footer></section>'
            % (html.escape(c["name"]), "ok" if h["up"] else "bad", "Working" if h["up"] else "Down", bars(h, now), uptime(h))
        )
    return """<!doctype html>
<html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="refresh" content="60"><title>%s</title>
<style>
:root{--bg:#f6f7f9;--card:#fff;--text:#1b2230;--dim:#5d6878;--ok:#1b704a;--warn:#87570c;--bad:#a8342b;--none:#e3e6eb}
@media (prefers-color-scheme:dark){:root{--bg:#10141c;--card:#1a202c;--text:#e8ecf3;--dim:#9aa5b5;--ok:#4fbf8b;--warn:#e8a23a;--bad:#ea827a;--none:#2b3342}}
body{margin:0;background:var(--bg);color:var(--text);font:15px/1.5 system-ui,sans-serif}
main{max-width:680px;margin:0 auto;padding:48px 20px}
h1{font-size:22px;margin:0 0 6px}
.now{font-size:17px;margin:0 0 28px}
.ok{color:var(--ok)}.warn{color:var(--warn)}.bad{color:var(--bad)}
section{background:var(--card);border-radius:12px;padding:14px 16px;margin-bottom:12px}
header,footer{display:flex;justify-content:space-between;gap:12px}
footer{font-size:12px;color:var(--dim);margin-top:6px}
.bars{display:flex;gap:2px;height:28px;margin-top:10px}
.bars i{flex:1;border-radius:2px;background:var(--none)}
.bars i.ok{background:var(--ok)}.bars i.warn{background:var(--warn)}.bars i.bad{background:var(--bad)}
small{color:var(--dim)}
</style>
<main><h1>%s</h1><p class="now %s">%s</p>%s<small>Checked %s UTC</small></main></html>
""" % (html.escape(config["title"]), html.escape(config["title"]), cls, headline, "".join(rows),
       time.strftime("%Y-%m-%d %H:%M", time.gmtime(now)))


def write(path, text):
    tmp = path + ".tmp"
    with open(tmp, "w") as f:
        f.write(text)
    os.chmod(tmp, 0o644)
    os.replace(tmp, path)


def main(now=None, probe=ask_twice):
    now = now or time.time()
    with open(CONFIG) as f:
        config = json.load(f)
    try:
        with open(STATE) as f:
            history = json.load(f)
    except (IOError, ValueError):
        history = {}
    urls = [c["url"] for c in config["checks"]]
    history = {u: h for u, h in history.items() if u in urls}
    for u in urls:
        record(history, u, probe(u), now)
    write(STATE, json.dumps(history))
    write(OUT, render(config, history, now))


def selftest():
    import tempfile
    global CONFIG, STATE, OUT
    d = tempfile.mkdtemp()
    CONFIG, STATE, OUT = d + "/c.json", d + "/h.json", d + "/index.html"
    write(CONFIG, json.dumps({"title": "Shop <status>", "checks": [{"name": "Website", "url": "https://example.com"}, {"name": "API", "url": "https://api.example.com"}]}))
    main(now=1767225600, probe=lambda u: True)
    page = open(OUT).read()
    assert "Everything is working" in page and "Shop &lt;status&gt;" in page, page
    main(now=1767225660, probe=lambda u: "api" not in u)
    page = open(OUT).read()
    assert "Some things are not working" in page and "50.00% up" in page, page
    h = {}
    for i in range(120):
        record(h, "u", True, 1767225600 + i * 86400)
    assert len(h["u"]["days"]) == DAYS
    import shutil
    shutil.rmtree(d)
    print("ok")


if __name__ == "__main__":
    selftest() if sys.argv[1:] == ["selftest"] else main()
