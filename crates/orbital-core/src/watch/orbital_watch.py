#!/usr/bin/env python3
"""Orbital server alerts: checks this server every few minutes and messages you
on Telegram when something needs attention, and again when it's fine.

It runs on the server itself, so alerts arrive while Orbital is closed and
your computer is off. It is one file using only Python's standard library
(3.6 or newer): no packages, no daemon. A systemd timer (or cron) starts
`watch.py run` every 1 to 15 minutes (your choice); each run takes well under a second.

Installed by Orbital:
  /opt/orbital-watch/watch.py         this file
  /etc/orbital-watch/config.json      bot token, chat, checks (root only)
  /var/lib/orbital-watch/state.json   what was already reported, unsent messages
  /var/log/orbital-watch.log          what it did, one JSON line each (never the token)

Sending is careful:
  * A problem is reported once, after it lasted (a load spike is not an
    alert), and once more when it's fixed. Everything found in one run goes
    out as one message, and at most 20 messages leave in an hour.
  * Messages that can't be sent wait (up to a day) and are retried with
    growing pauses; Telegram's "too many requests" wait is respected.
  * If you blocked the bot, deleted the chat, removed the bot from the group
    or revoked its token, it stops sending at once (no retries against a
    door that is closed) and says why in Orbital. "Send a test message" in
    Orbital starts it again once that's fixed.
"""

import fcntl
import json
import os
import re
import socket
import ssl
import subprocess
import sys
import time
import urllib.error
import urllib.request

VERSION = "1.6.0"

# Tests point everything at a scratch folder; the installed service never sets this.
_BASE = os.environ.get("ORBITAL_WATCH_DIR")
CONFIG = (_BASE or "/etc/orbital-watch") + "/config.json"
STATE_DIR = _BASE or "/var/lib/orbital-watch"
STATE = STATE_DIR + "/state.json"
# A copy in memory (tmpfs) for when the disk is too full to save the state:
# without it, every run would report the same problems again.
RUN_DIR = (_BASE + "/run") if _BASE else "/run/orbital-watch"
LOG = (_BASE + "/watch.log") if _BASE else "/var/log/orbital-watch.log"

HTTP_TIMEOUT = 15
RUN_BUDGET = 40  # seconds a run may spend sending (the timer allows 55)
MAX_PER_HOUR = 20
OUTBOX_MAX = 20
OUTBOX_TTL = 24 * 3600
LATE_AFTER = 120  # a message sent later than this says when it was noticed
RECOVER_CHECKS = 3
FLAP_WINDOW = 30 * 60
FLAP_EXTRA = 3
LOG_MAX = 512 * 1024
CERT_WARN_DAYS = 14
CERT_BAD_DAYS = 3

# Checks in a row before a problem is reported.
NEED = {"disk": 2, "inode": 2, "memory": 3, "load": 5, "service": 1, "stopped": 2, "firewall": 2, "container": 2, "cert": 1, "backup": 1, "config": 1, "smart": 1, "weberrors": 2, "cron": 1}

DEFAULT_CHECKS = {"disk": True, "memory": True, "load": True, "services": True, "containers": True, "restart": True, "certificates": True, "backups": True, "configs": True, "logins": True, "weberrors": True, "cron": True}
DEFAULT_THRESHOLDS = {"diskWarn": 85, "diskBad": 95, "memWarn": 90, "memBad": 95, "loadWarn": 1.2, "loadBad": 2.0}

IGNORED_FS = re.compile(r"^(tmpfs|devtmpfs|overlay|squashfs|iso9660|udf|efivarfs|ramfs|nsfs|autofs|proc|sysfs|cgroup2?|fuse\..*)$")

# Telegram refusals that won't change by trying again: sending stops until
# the owner fixes it and sends a test message from Orbital.
STOP_KINDS = ("blocked", "deactivated", "removed", "not_started", "forbidden", "token", "chat")

# ---------------------------------------------------------------- small helpers


def now():
    return time.time()


_TOKEN = [None]


def scrub(text):
    """Never let the bot token reach a log, the status or Orbital."""
    text = str(text)
    if _TOKEN[0]:
        text = text.replace(_TOKEN[0], "<token>")
    return re.sub(r"bot[0-9]{5,15}:[A-Za-z0-9_-]{20,}", "bot<token>", text)


def log(event, **fields):
    rec = {"time": time.strftime("%Y-%m-%dT%H:%M:%S"), "event": event}
    rec.update(fields)
    line = scrub(json.dumps(rec, ensure_ascii=False))
    try:
        if os.path.exists(LOG) and os.path.getsize(LOG) > LOG_MAX:
            with open(LOG, "rb") as f:
                f.seek(-LOG_MAX // 2, 2)
                tail = f.read().split(b"\n", 1)[-1]
            with open(LOG, "wb") as f:
                f.write(tail)
        with open(LOG, "a") as f:
            f.write(line + "\n")
    except OSError:
        # A full disk: the journal still gets it.
        sys.stderr.write(line + "\n")


def write_json(path, data, mode=0o600):
    """Atomic: a crash or a full disk leaves the old file, never half of one."""
    d = os.path.dirname(path)
    if not os.path.isdir(d):
        os.makedirs(d, 0o700)
    tmp = "%s.%d.tmp" % (path, os.getpid())
    try:
        fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, mode)
        with os.fdopen(fd, "w") as f:
            json.dump(data, f, ensure_ascii=False)
            f.flush()
            os.fsync(f.fileno())
        os.rename(tmp, path)
    except BaseException:
        try:
            os.unlink(tmp)
        except OSError:
            pass
        raise


def read_json(path):
    with open(path) as f:
        return json.load(f)


def run(args, timeout=15):
    """(exit code, stdout) of a command; (None, error) if it's missing or hangs."""
    try:
        p = subprocess.run(args, stdout=subprocess.PIPE, stderr=subprocess.PIPE, universal_newlines=True, timeout=timeout)
        return p.returncode, p.stdout if p.returncode == 0 else (p.stderr or p.stdout)
    except FileNotFoundError:
        return None, "missing"
    except subprocess.TimeoutExpired:
        return None, "timed out after %ds" % timeout
    except OSError as e:
        return None, str(e)


def human(n):
    n = float(n)
    for unit in ("B", "KB", "MB", "GB", "TB"):
        if n < 1024 or unit == "TB":
            return ("%.0f %s" if n >= 10 or unit == "B" else "%.1f %s") % (n, unit)
        n /= 1024


def ago(seconds):
    m = int(seconds // 60)
    if m < 60:
        return "%d min" % max(1, m)
    if m < 48 * 60:
        return "%d h" % (m // 60)
    return "%d days" % (m // 1440)


# ---------------------------------------------------------------- config and state


class ConfigError(Exception):
    pass


INTERVALS = (1, 2, 5, 10, 15)


def interval_of(cfg):
    v = cfg.get("interval")
    return v if v in INTERVALS else 1


def load_config():
    try:
        cfg = read_json(CONFIG)
    except FileNotFoundError:
        raise ConfigError("the settings file %s is missing: set the alerts up again in Orbital" % CONFIG)
    except (OSError, ValueError) as e:
        raise ConfigError("the settings file %s can't be read (%s): set the alerts up again in Orbital" % (CONFIG, e))
    if not isinstance(cfg, dict) or not cfg.get("token") or not str(cfg.get("chat_id", "")).strip():
        raise ConfigError("the settings file has no bot token or chat: set the alerts up again in Orbital")
    _TOKEN[0] = cfg["token"]
    checks = dict(DEFAULT_CHECKS)
    checks.update(cfg.get("checks") or {})
    th = dict(DEFAULT_THRESHOLDS)
    th.update(cfg.get("thresholds") or {})
    cfg["checks"], cfg["thresholds"] = checks, th
    cfg.setdefault("server", socket.gethostname())
    cfg.setdefault("api_base", "https://api.telegram.org")
    return cfg


def save_config(cfg):
    write_json(CONFIG, cfg)


def fresh_state():
    return {
        "keys": {},  # problem key -> {seen, gone, level, alerted, text, label}
        "recovered": {},  # key -> when it last recovered (flapping brake)
        "outbox": [],  # [{text, at}]
        "sent": [],  # send times in the last hour
        "held": 0,  # messages not sent because of the hourly brake
        "dropped": 0,  # messages given up on (too old, or the outbox was full)
        "delivery": {"state": "ok"},
        "boot_id": None,
        "last_run": None,
        "last_sent": None,
        "check_errors": {},
        "ipv4_until": 0,
    }


def load_state():
    """The newest readable state, from the disk or the memory copy. A damaged
    file is set aside, never fatal."""
    best = None
    for path in (STATE, RUN_DIR + "/state.json"):
        try:
            s = read_json(path)
            if isinstance(s, dict) and (best is None or s.get("saved_at", 0) > best.get("saved_at", 0)):
                best = s
        except FileNotFoundError:
            pass
        except (OSError, ValueError) as e:
            log("state_damaged", file=path, error=str(e))
            try:
                os.rename(path, path + ".bad")
            except OSError:
                pass
    state = fresh_state()
    if best:
        state.update(best)
    return state


def save_state(state):
    state["saved_at"] = now()
    try:
        write_json(STATE, state)
        try:
            os.unlink(RUN_DIR + "/state.json")
        except OSError:
            pass
        return True
    except OSError as e:
        try:
            write_json(RUN_DIR + "/state.json", state)
            log("state_in_memory", error=str(e))
            return True
        except OSError as e2:
            log("state_not_saved", error=str(e2))
            return False


# ---------------------------------------------------------------- what is wrong


def disk_problems(th):
    """(problems, error). Local file systems only: a hung network mount must not hang the check."""
    code, out = run(["df", "-P", "-T", "-l", "-k"])
    if code != 0:
        # BusyBox and other small df's: no types, so only /dev/… file systems count.
        code, plain = run(["df", "-P", "-k"])
        if code != 0:
            return {}, "df: %s" % (out or plain).strip()[:200]
        out = "\n".join(
            [plain.splitlines()[0]]
            + [" ".join([l.split()[0], "disk"] + l.split()[1:]) for l in plain.splitlines()[1:] if l.startswith("/dev/")]
        )
    found = {}
    for line in out.splitlines()[1:]:
        f = line.split()
        if len(f) < 7 or not f[2].isdigit():
            continue
        fstype, total, used, avail = f[1], int(f[2]) * 1024, int(f[3]) * 1024, int(f[4]) * 1024
        mount = " ".join(f[6:])
        if IGNORED_FS.match(fstype) or mount.startswith("/snap/") or total < 64 * 1024 * 1024 or used + avail == 0:
            continue
        pct = round(100.0 * used / (used + avail))
        level = "bad" if pct >= th["diskBad"] else "warn" if pct >= th["diskWarn"] else None
        if level:
            found["disk:" + mount] = (level, "Disk %s is %d%% full (%s free)" % (mount, pct, human(avail)), "Disk " + mount)
    code, out = run(["df", "-P", "-T", "-l", "-i"])
    if code == 0:
        for line in out.splitlines()[1:]:
            f = line.split()
            if len(f) < 7 or not f[2].isdigit() or int(f[2]) == 0 or IGNORED_FS.match(f[1]):
                continue
            mount = " ".join(f[6:])
            if mount.startswith("/snap/"):
                continue
            pct = round(100.0 * int(f[3]) / int(f[2]))
            if pct >= 95:
                found["inode:" + mount] = ("bad", "Disk %s has almost no room for new files (%d%% of its file entries used)" % (mount, pct), "Files on " + mount)
    return found, None


def memory_problem(th):
    info = {}
    with open("/proc/meminfo") as f:
        for line in f:
            k, _, v = line.partition(":")
            info[k] = int(v.split()[0]) * 1024
    total = info.get("MemTotal", 0)
    avail = info.get("MemAvailable", info.get("MemFree", 0) + info.get("Buffers", 0) + info.get("Cached", 0))
    if total <= 0:
        return {}
    used = 100.0 - 100.0 * avail / total
    if used >= th["memBad"]:
        return {"memory": ("bad", "Memory is %d%% used (%s available)" % (round(used), human(avail)), "Memory")}
    return {}


def load_problem(th):
    with open("/proc/loadavg") as f:
        load = float(f.read().split()[0])
    cores = os.cpu_count() or 1
    if load / cores >= th["loadBad"]:
        return {"load": ("bad", "Load %.1f on %d cores for 5 minutes" % (load, cores), "Load")}
    return {}


def failed_services():
    if not os.path.isdir("/run/systemd/system"):
        return {}, None
    code, out = run(["systemctl", "list-units", "--state=failed", "--no-legend", "--plain", "--no-pager"])
    if code is None:
        return {}, "systemctl: " + out
    found = {}
    for line in out.splitlines():
        parts = line.replace("●", " ").replace("*", " ").split()
        if parts and "." in parts[0]:
            unit = parts[0]
            name = unit[:-8] if unit.endswith(".service") else unit
            found["service:" + unit] = ("bad", "%s failed" % name, name)
    return found, None


def container_problems():
    if not any(os.path.exists(p + "/docker") for p in ("/usr/bin", "/usr/local/bin", "/bin", "/snap/bin")):
        return {}, None
    code, out = run(["docker", "ps", "-a", "--format", "{{.Names}}\t{{.State}}\t{{.Status}}"], timeout=20)
    if code != 0:
        return {}, "docker: %s" % (out or "").strip()[:200]
    found = {}
    for line in out.splitlines():
        f = line.split("\t")
        if len(f) < 3:
            continue
        name, st, status = f[0], f[1], f[2]
        if st == "restarting":
            found["container:" + name] = ("bad", "Container %s keeps restarting" % name, "Container " + name)
        elif "(unhealthy)" in status:
            found["container:" + name] = ("bad", "Container %s is unhealthy" % name, "Container " + name)
        elif st == "dead":
            found["container:" + name] = ("bad", "Container %s is dead" % name, "Container " + name)
    for k, v in crashed_containers().items():
        found.setdefault(k, v)
    return found, None


def cert_problems(at):
    """Let's Encrypt certificates close to expiry: certbot renews 30 days
    ahead, so two weeks left means renewing keeps failing."""
    live = "/etc/letsencrypt/live"
    if not os.path.isdir(live):
        return {}, None
    found = {}
    for name in sorted(os.listdir(live)):
        path = os.path.join(live, name, "cert.pem")
        if not os.path.isfile(path):
            continue
        try:
            end = ssl.cert_time_to_seconds(ssl._ssl._test_decode_cert(path)["notAfter"])
        except Exception:  # an unreadable certificate isn't worth an alert
            continue
        days = int((end - at) // 86400)
        if days < CERT_WARN_DAYS:
            level = "bad" if days < CERT_BAD_DAYS else "warn"
            when = "has expired" if days < 0 else "expires today" if days == 0 else "expires in %d day%s" % (days, "" if days == 1 else "s")
            found["cert:" + name] = (
                level,
                "Certificate %s %s: renewing it seems to fail (sudo certbot renew --cert-name %s shows why; if it's no longer used, remove it with certbot delete)" % (name, when, name),
                "Certificate " + name,
            )
    return found, None


# ---------------------------------------------------------------- Orbital's tools
#
# What Orbital sets up or offers (tools.rs CATALOG, units.rs, backups.rs,
# agent.rs) is watched too: a service that should run but doesn't, a config
# that would no longer load, a backup that failed, a container that crashed
# for good, a firewall that didn't come up, a disk that says it's failing.

# Services Orbital knows (its "+" menu); enabled but not running is a problem.
# Patterns are fnmatch-style. Oneshot units (ufw, the postgresql wrapper) are
# left out: "inactive" is normal for them.
TOOL_UNITS = (
    "nginx.service", "openresty.service", "apache2.service", "httpd.service", "caddy.service",
    "haproxy.service", "docker.service", "postgresql@*.service", "mysql.service", "mariadb.service",
    "mysqld.service", "redis-server.service", "redis.service", "redis-server@*.service", "valkey-server.service",
    "valkey.service", "mongod.service", "mongodb.service", "ssh.service", "sshd.service", "fail2ban.service",
    "cron.service", "crond.service", "memcached.service", "supervisor.service", "supervisord.service",
    "chrony.service", "chronyd.service", "php-fpm.service", "php*-fpm.service", "rabbitmq-server.service", "mosquitto.service",
    "varnish.service", "squid.service", "netdata.service", "prometheus-node-exporter.service",
    "node_exporter.service", "orbital-agent.service", "firewalld.service",
)
UNIT_MARK = "# Created by Orbital"  # units.rs MARK: services made in Orbital (New service)
UNIT_DIR = (_BASE + "/systemd") if _BASE else "/etc/systemd/system"
BACKUP_SCRIPTS = (_BASE + "/orbital-lib") if _BASE else "/usr/local/lib/orbital"
BACKUP_DIR = (_BASE + "/backups") if _BASE else "/var/backups/orbital"
SLOW_EVERY = {"cert": 3600, "smart": 3600, "config": 600}
# Exit codes of a container someone stopped (docker stop: SIGTERM, then SIGKILL).
STOP_CODES = (0, 137, 143)


def is_tool_unit(name):
    import fnmatch

    return any(fnmatch.fnmatchcase(name, p) for p in TOOL_UNITS)


def orbital_units():
    """Services made in Orbital (New service): marked in their first lines."""
    found = []
    try:
        names = sorted(os.listdir(UNIT_DIR))
    except OSError:
        return found
    for n in names:
        if not n.endswith(".service"):
            continue
        try:
            with open(os.path.join(UNIT_DIR, n)) as f:
                head = f.read(400)
        except OSError:
            continue
        if UNIT_MARK in head:
            found.append(n)
    return found


def parse_unit_show(out):
    """`systemctl show -p Id -p ActiveState -p SubState -p Type -p UnitFileState` for
    several units → the ones enabled but not running. Pure; the selftest feeds it."""
    found = {}
    for block in out.strip().split("\n\n"):
        v = dict(l.split("=", 1) for l in block.splitlines() if "=" in l)
        unit = v.get("Id", "")
        if not unit or v.get("UnitFileState") not in ("enabled", "enabled-runtime"):
            continue
        if v.get("Type") == "oneshot" or v.get("ActiveState") != "inactive":
            continue  # running, starting, or failed (told as a failed service)
        name = unit[:-8] if unit.endswith(".service") else unit
        found["stopped:" + unit] = ("bad", "%s is set to start with the server but isn't running" % name, name)
    return found


def stopped_services():
    if not os.path.isdir("/run/systemd/system"):
        return {}, None
    code, out = run(["systemctl", "list-unit-files", "--type=service", "--state=enabled", "--no-legend", "--no-pager"])
    if code != 0:
        return {}, "systemctl: %s" % (out or "").strip()[:200]
    units = [l.split()[0] for l in out.splitlines() if l.split() and is_tool_unit(l.split()[0])]
    units += [u for u in orbital_units() if u not in units]
    if not units:
        return {}, None
    args = ["systemctl", "show", "-p", "Id", "-p", "ActiveState", "-p", "Type", "-p", "UnitFileState", "--no-pager"]
    code, out = run(args + units[:80])
    if code != 0:
        return {}, "systemctl: %s" % (out or "").strip()[:200]
    return parse_unit_show(out), None


def parse_ufw(conf, status):
    """The firewall is turned on (ENABLED=yes) but isn't filtering. Pure."""
    on = re.search(r"^\s*ENABLED\s*=\s*yes\s*$", conf, re.M | re.I)
    if on and "Status: inactive" in status:
        return {"firewall": ("bad", "The firewall (ufw) is turned on but isn't running: nothing is filtered (sudo ufw enable starts it again)", "Firewall")}
    return {}


def firewall_problem():
    try:
        with open("/etc/ufw/ufw.conf") as f:
            conf = f.read()
    except OSError:
        return {}, None
    code, out = run(["ufw", "status"])
    if code is None:
        return {}, None
    return parse_ufw(conf, out or ""), None


def parse_crashed(out):
    """`docker inspect` lines name<TAB>restart policy<TAB>exit code<TAB>OOM killed for
    exited containers → those meant to run that stopped with an error. Pure."""
    found = {}
    for line in out.splitlines():
        f = line.split("\t")
        if len(f) < 4:
            continue
        name, policy, code, oom = f[0].lstrip("/"), f[1], f[2], f[3] == "true"
        try:
            code = int(code)
        except ValueError:
            continue
        if policy in ("", "no") and not oom:
            continue  # not meant to keep running: exiting is its business
        if oom:
            found["container:" + name] = ("bad", "Container %s stopped: it ran out of memory" % name, "Container " + name)
        elif code not in STOP_CODES:
            found["container:" + name] = ("bad", "Container %s stopped with an error (exit code %d)" % (name, code), "Container " + name)
    return found


def crashed_containers():
    code, ids = run(["docker", "ps", "-a", "-q", "--filter", "status=exited"], timeout=20)
    if code != 0 or not ids.split():
        return {}
    fmt = "{{.Name}}\t{{.HostConfig.RestartPolicy.Name}}\t{{.State.ExitCode}}\t{{.State.OOMKilled}}"
    code, out = run(["docker", "inspect", "--format", fmt] + ids.split()[:100], timeout=20)
    return parse_crashed(out) if code == 0 else {}


def backup_problems():
    """Backups scheduled in Orbital (Backups): the last run failed."""
    found = {}
    try:
        names = sorted(os.listdir(BACKUP_SCRIPTS))
    except OSError:
        return found, None
    for n in names:
        m = re.match(r"^backup-([a-z0-9-]{1,40})\.sh$", n)
        if not m:
            continue
        bid, name, folder = m.group(1), m.group(1), None
        try:
            with open(os.path.join(BACKUP_SCRIPTS, n)) as f:
                head = f.read(4000).splitlines()
            if len(head) > 1 and head[1].startswith("# orbital-backup "):
                name = str(json.loads(head[1][len("# orbital-backup "):]).get("name") or bid)[:80]
            for l in head[:4]:
                if l.startswith("# orbital-dir "):
                    folder = l[len("# orbital-dir "):].strip()
        except (OSError, ValueError):
            continue
        log_file = os.path.join(folder or os.path.join(BACKUP_DIR, bid), "backup.log")
        try:
            with open(log_file, "rb") as f:
                f.seek(0, 2)
                f.seek(max(0, f.tell() - 2000))
                last = f.read().decode("utf-8", "replace").strip().splitlines()[-1]
        except (OSError, IndexError):
            continue
        parts = last.split(" ", 2)
        if len(parts) >= 2 and parts[1] == "failed":
            why = (parts[2] if len(parts) > 2 else "").strip()[:200]
            found["backup:" + bid] = ("bad", "Backup %s failed%s" % (name, ": " + why if why else ""), "Backup " + name)
    return found, None


# Config tests: the service runs, but its next reload or restart would fail.
CONFIG_TESTS = (
    ("nginx", ("nginx.service", "openresty.service"), ["nginx", "-t", "-q"]),
    ("apache", ("apache2.service", "httpd.service"), ["apachectl", "configtest"]),
    ("haproxy", ("haproxy.service",), ["haproxy", "-c", "-q", "-f", "/etc/haproxy/haproxy.cfg"]),
)


def config_problems():
    if not os.path.isdir("/run/systemd/system"):
        return {}, None
    found = {}
    for name, units, test in CONFIG_TESTS:
        code, out = run(["systemctl", "is-active"] + list(units))
        if code is None or "active" not in [l.strip() for l in (out or "").splitlines()]:
            continue
        code, out = run(test, timeout=20)
        if code not in (0, None):
            why = " ".join((out or "").strip().splitlines()[-2:])[:240]
            found["config:" + name] = ("bad", "The %s configuration has an error: its next reload or restart will fail (%s)" % (name, why), name + " configuration")
    return found, None


def parse_smart(dev, out):
    """`smartctl -H` says the disk itself expects to fail. Pure."""
    if re.search(r"self-assessment test result:\s*FAILED|SMART Health Status:\s*(?!OK)\S", out):
        return {"smart:" + dev: ("bad", "Disk %s reports it is failing (SMART): back up what's on it and plan to replace it" % dev, "Disk health " + dev)}
    return {}


def smart_problems():
    code, out = run(["smartctl", "--scan"])
    if code != 0:
        return {}, None  # not installed, or nothing it can read (virtual disks)
    found = {}
    for line in out.splitlines()[:16]:
        dev = line.split()[0] if line.split() else ""
        if not dev.startswith("/dev/"):
            continue
        _, h = run(["smartctl", "-H", dev], timeout=20)
        found.update(parse_smart(dev, h or ""))
    return found, None


# ---------------------------------------------------------------- sign-ins and web errors

ACCEPTED_RE = re.compile(r"Accepted (\S+) for (\S+) from (\S+) port \d+")
KNOWN_IPS_MAX = 500
LOGIN_EVENTS_MAX = 3


def parse_accepted(text):
    """[(user, address, method)] for sshd's "Accepted …" lines. Pure."""
    out = []
    for m in ACCEPTED_RE.finditer(text or ""):
        method, user, addr = m.groups()
        if len(user) <= 64 and re.match(r"^[0-9A-Fa-f:.]{2,45}$", addr):
            out.append((user, addr, method))
    return out


def login_log_text(since):
    """sshd's recent lines: the journal since `since`, else the auth log's tail."""
    code, out = run(["journalctl", "-u", "ssh", "-u", "sshd", "--since", "@%d" % since, "--no-pager", "-o", "cat"], timeout=20)
    if code == 0 and "Accepted" in out:
        return out
    for path in ("/var/log/auth.log", "/var/log/secure"):
        try:
            with open(path, "rb") as f:
                f.seek(0, 2)
                size = f.tell()
                f.seek(max(0, size - 400000))
                return f.read().decode("utf-8", "replace")
        except OSError:
            continue
    return out if code == 0 else ""


def new_logins(state, lines, server):
    """Message for sign-ins from addresses never seen before; the first look only learns. Pure."""
    known = state.setdefault("known_ips", [])
    learning = not state.get("login_seeded")
    state["login_seeded"] = True
    fresh = []
    for user, addr, method in lines:
        if addr in known or addr.startswith("127.") or addr == "::1":
            continue
        known.append(addr)
        fresh.append((user, addr, method))
    del known[:-KNOWN_IPS_MAX]
    if learning or not fresh:
        return None
    nice = {"publickey": "a key", "password": "a password", "keyboard-interactive/pam": "a password"}
    rows = ["\U0001F511 %s: %s signed in from %s with %s" % (server, u, a, nice.get(m, m)) for u, a, m in fresh[:LOGIN_EVENTS_MAX]]
    if len(fresh) > LOGIN_EVENTS_MAX:
        rows.append("… and %d more new addresses" % (len(fresh) - LOGIN_EVENTS_MAX))
    return "\n".join(rows) + "\nFirst time from this address. If it wasn't you, check Logins and your SSH keys.\n\u2014 Orbital server alerts"


WEB_LOGS = (("nginx", "/var/log/nginx/access.log"), ("apache", "/var/log/apache2/access.log"), ("apache", "/var/log/httpd/access_log"))
STATUS_RE = re.compile(r'" (\d{3}) ')
WEB_RUNS = 5  # the rate is judged over the last few runs, not one minute
WEB_READ_MAX = 2000000


def count_statuses(text):
    """(requests, server errors) in access-log lines (combined format). Pure."""
    total = errors = 0
    for m in STATUS_RE.finditer(text or ""):
        total += 1
        if m.group(1).startswith("5"):
            errors += 1
    return total, errors


def judge_web(name, window):
    """A problem when many of the recent requests failed with 5xx. Pure."""
    total = sum(t for t, _ in window)
    errors = sum(e for _, e in window)
    if total < 50 or errors < 10:
        return {}
    rate = errors / float(total)
    if rate < 0.2:
        return {}
    level = "bad" if rate >= 0.5 else "warn"
    return {"weberrors:" + name: (level, "%s answered %d of its last %d requests with a server error (%d%%)" % (name, errors, total, round(rate * 100)), name + " errors")}


def web_error_problems(state):
    """Reads what was added to each access log since the last run."""
    found = {}
    marks = state.setdefault("weblogs", {})
    seen = set()
    for name, path in WEB_LOGS:
        try:
            st = os.stat(path)
        except OSError:
            continue
        seen.add(path)
        mark = marks.get(path) or {}
        offset = mark.get("offset") if mark.get("inode") == st.st_ino and mark.get("offset", 0) <= st.st_size else None
        window = list(mark.get("window") or [])
        try:
            with open(path, "rb") as f:
                if offset is None:
                    offset = st.st_size  # first look (or rotated): only what comes next
                f.seek(offset)
                chunk = f.read(WEB_READ_MAX)
                offset += len(chunk)
        except OSError:
            continue
        window.append(list(count_statuses(chunk.decode("utf-8", "replace"))))
        window = window[-WEB_RUNS:]
        marks[path] = {"inode": st.st_ino, "offset": offset, "window": window}
        found.update(judge_web(name, window))
    for path in list(marks):
        if path not in seen:
            del marks[path]
    return found, None


# ---------------------------------------------------------------- cron jobs

# Debian and Ubuntu's cron says which job failed when started with -L 4 (or 5),
# in its log only: the job's process id, not its command. Other crons never do.
CRON_BIN = "/usr/sbin/cron"
CRON_PID = "/run/crond.pid"
CRON_CMD_RE = re.compile(r"^(\d+\.\d+) \S+ CRON\[(\d+)\]: \(([^)]+)\) CMD \((.*)\)\s*$")
CRON_BAD_RE = re.compile(r"^(\d+\.\d+) \S+ CRON\[\d+\]: \(CRON\) error \(grandchild #(\d+) (?:failed with exit status (\d+)|terminated by signal (\d+))")
# Packaged jobs that skip themselves: "test -x /usr/bin/x && x" ends with 1 when there's nothing to do.
CRON_GUARD_RE = re.compile(r"^\s*(?:test\s|\[\[?\s|command -v\s|which\s)[^|;]*&&")
CRON_FAILED_MAX = 100


def cron_recording():
    """"on", "off" (this cron can say which jobs failed, but isn't asked to) or "none"."""
    try:
        with open(CRON_BIN, "rb") as f:
            if b"grandchild #%d failed" not in f.read(4000000):
                return "none"
        with open(CRON_PID) as f:
            pid = int(f.read().split()[0])
        with open("/proc/%d/cmdline" % pid, "rb") as f:
            args = f.read().decode("utf-8", "replace").replace("\0", " ")
    except (OSError, ValueError, IndexError):
        return "none"
    level = re.findall(r" -L *(\d{1,3})\b", args)[-1:]  # given twice, the last one counts
    return "on" if level and int(level[0]) & 4 else "off"


def hide_secrets(cmd):
    """A command as it may appear in a message: no passwords, tokens or keys. Pure."""
    cmd = re.sub(r"(://[^/\s:@]*:)[^@\s]+@", r"\1***@", cmd)
    cmd = re.sub(r"(?i)\b(bearer|basic)\s+[^\s'\"]+", r"\1 ***", cmd)
    word = r"[\w-]*(?:pass(?:word|wd|phrase)?|pwd|token|secret|api[_-]?key|access[_-]?key|auth)[\w-]*"
    value = r"(\"[^\"]*\"|'[^']*'|\S+)"
    cmd = re.sub(r"(?i)(%s\s*[=:]\s*)%s" % (word, value), r"\1***", cmd)
    cmd = re.sub(r"(?i)(\s--?%s\s+)%s" % (word, value), r"\1***", cmd)
    # mysql's -pPASSWORD, but not find's -print, -path, -perm, -prune.
    cmd = re.sub(r"(\s-p)(?!rint|ath|erm|rune|roto|ort|rofile|rogress|reserve)(?=\S*[A-Za-z!@#$%^&*])[^\s/-]\S{3,}", r"\1***", cmd)
    return re.sub(r"(?=[A-Za-z_+=-]*\d)(?=[\d_+=-]*[A-Za-z])[A-Za-z0-9_+=-]{32,}", "***", cmd)


CRON_WHEN_RE = re.compile(r"^\s*(?:@\S+|(?:[\w*/,~-]+\s+){4}[\w*/,~-]+)\s+")


def cron_command(line, system):
    """The command of a crontab line as cron logs it: cut at the first unescaped %. Pure."""
    m = CRON_WHEN_RE.match(line)
    if not m or line.lstrip().startswith("#"):
        return None
    cmd = line[m.end():].rstrip("\n")
    if system:
        cmd = (cmd.split(None, 1) + [""])[1]
    return re.split(r"(?<!\\)%", cmd)[0].replace("\\%", "%").strip()


def cron_tables():
    """[(system file?, command)] of every job on the server."""
    out = []
    files = [(True, "/etc/crontab")]
    for system, folder in ((True, "/etc/cron.d"), (False, "/var/spool/cron/crontabs")):
        try:
            files += [(system, os.path.join(folder, n)) for n in sorted(os.listdir(folder))]
        except OSError:
            pass
    for system, path in files:
        try:
            with open(path, errors="replace") as f:
                out += [(system, c) for c in (cron_command(l, system) for l in f) if c]
        except OSError:
            continue
    return out


def cron_runs(st, text, alive, lookup):
    """Brings `st["failed"]` ("user cmd" -> what went wrong) up to date with new
    log lines. `alive(pid)`: still running; `lookup(pid)`: (user, cmd) of a job
    that started before these lines. Pure."""
    failed = st.setdefault("failed", {})
    seen = st.get("seen") or 0
    starts, bad = [], {}
    for line in (text or "").splitlines():
        m = CRON_CMD_RE.match(line) or CRON_BAD_RE.match(line)
        if not m or float(m.group(1)) <= seen:
            continue
        st["seen"] = max(st.get("seen") or 0, float(m.group(1)))
        if m.re is CRON_CMD_RE:
            starts.append((int(m.group(2)), m.group(3), m.group(4)[:500]))
        else:
            bad[int(m.group(2))] = {"code": int(m.group(3))} if m.group(3) else {"signal": int(m.group(4))}
    # Runs that were still going last time and have ended well since.
    for key in list(failed):
        nxt = failed[key].get("next")
        if nxt and nxt not in bad and not alive(nxt):
            del failed[key]
    known = set()
    for pid, user, cmd in starts:
        known.add(pid)
        key = user + " " + cmd
        if pid in bad:
            failed[key] = dict(bad[pid], user=user, cmd=cmd)
        elif key in failed:
            if alive(pid):
                failed[key]["next"] = pid
            else:
                del failed[key]
    for pid, why in bad.items():
        if pid not in known:
            who = lookup(pid)
            if who:
                failed[who[0] + " " + who[1]] = dict(why, user=who[0], cmd=who[1])
    for key in list(failed)[:-CRON_FAILED_MAX]:
        del failed[key]


def cron_text(f):
    """(key, words) of a failed job. Pure."""
    cmd = " ".join(hide_secrets(f["cmd"]).split())
    cmd = "".join(c for c in cmd if c >= " ")
    short = cmd if len(cmd) <= 120 else cmd[:119] + "\u2026"
    code = f.get("code")
    why = "stopped by signal %d" % f["signal"] if f.get("signal") else "exit %s" % code
    why += {126: ", not allowed to run", 127: ", command not found"}.get(code, "")
    return "cron:%s: %s" % (f["user"][:32], short), "Cron job failed (%s): %s (runs as %s)" % (why, short, f["user"][:32])


def cron_problems(state, at, backups=True):
    st = state.setdefault("cron", {})
    if cron_recording() != "on":
        st.clear()
        return {}, None
    st.setdefault("seen", at - 3600)
    code, out = run(["journalctl", "-t", "CRON", "--since", "@%d" % (int(st["seen"]) - 1), "--no-pager", "-q", "-o", "short-unix"], timeout=20)
    if code != 0:
        return {}, "cron's log can't be read: %s" % (out or "").strip()[:200]

    def lookup(pid):
        _, past = run(["journalctl", "-t", "CRON", "_PID=%d" % pid, "--since", "-7d", "--no-pager", "-q", "-o", "short-unix"], timeout=20)
        hits = [m for m in map(CRON_CMD_RE.match, (past or "").splitlines()) if m and int(m.group(2)) == pid]
        return (hits[-1].group(3), hits[-1].group(4)[:500]) if hits else None

    cron_runs(st, out, lambda pid: os.path.exists("/proc/%d" % pid), lookup)
    found = {}
    tables = cron_tables()
    for key, f in list(st["failed"].items()):
        where = [system for system, cmd in tables if cmd[:500] == f["cmd"].strip()]
        if not where:
            del st["failed"][key]  # deleted, changed or paused since
            continue
        if f.get("code") == 1 and all(where) and CRON_GUARD_RE.match(f["cmd"]):
            continue
        if backups and "/orbital/backup-" in f["cmd"]:
            continue  # the backups check tells about these, with the reason
        name, words = cron_text(f)
        found[name] = ("bad", words, "Cron job " + name[5:])
    return found, None


def collect(cfg, at, skip=(), state=None):
    """(problems {key: (level, text, label)}, kinds that couldn't be checked {kind: error}).
    Kinds in `skip` aren't looked at this time."""
    checks, th = cfg["checks"], cfg["thresholds"]
    problems, errors = {}, {}

    def guard(kind, fn):
        try:
            res = fn()
        except Exception as e:  # one broken check must not stop the others
            errors[kind] = "%s: %s" % (type(e).__name__, e)
            return
        found, err = res if isinstance(res, tuple) else (res, None)
        if err:
            errors[kind] = err
        problems.update(found)

    if checks.get("disk"):
        guard("disk", lambda: disk_problems(th))
    if checks.get("memory"):
        guard("memory", lambda: memory_problem(th))
    if checks.get("load"):
        guard("load", lambda: load_problem(th))
    if checks.get("services"):
        guard("service", failed_services)
    if checks.get("containers"):
        guard("container", container_problems)
    if checks.get("services"):
        guard("stopped", stopped_services)
        guard("firewall", firewall_problem)
    if checks.get("certificates") and "cert" not in skip:
        guard("cert", lambda: cert_problems(at))
    if checks.get("backups"):
        guard("backup", backup_problems)
    if checks.get("configs") and "config" not in skip:
        guard("config", config_problems)
    if checks.get("disk") and "smart" not in skip:
        guard("smart", smart_problems)
    if checks.get("weberrors") and state is not None:
        guard("weberrors", lambda: web_error_problems(state))
    if checks.get("cron") and state is not None:
        guard("cron", lambda: cron_problems(state, at, checks.get("backups")))
    if "disk" in errors:
        errors["inode"] = errors["disk"]
    return problems, errors


def boot_facts():
    with open("/proc/sys/kernel/random/boot_id") as f:
        boot = f.read().strip()
    with open("/proc/uptime") as f:
        up = float(f.read().split()[0])
    return boot, up


# ---------------------------------------------------------------- deciding what to say


def kind_of(key):
    return key.split(":", 1)[0]


def checks_needed(kind, every):
    """Checks in a row before a problem is told. With longer pauses between
    checks fewer are needed, but never just one for something that can spike."""
    need = NEED.get(kind, 2)
    if every <= 1 or need <= 1:
        return need
    return max(2, -(-need // every))


def step(state, problems, errors, at, server, restarted=None, every=1):
    """Updates the per-problem state; returns the message to send now, or None. Pure."""
    keys = state["keys"]
    recovered = {k: t for k, t in state["recovered"].items() if at - t < FLAP_WINDOW}
    new, worse, fixed = [], [], []
    for key, (level, text, label) in sorted(problems.items()):
        st = keys.get(key) or {"seen": 0, "gone": 0, "alerted": None}
        st["seen"] += 1
        st["gone"] = 0
        st.update(level=level, text=text, label=label)
        need = checks_needed(kind_of(key), every) + (checks_needed(kind_of(key), every) if key in recovered and every > 1 else FLAP_EXTRA if key in recovered else 0)
        if st["seen"] >= need:
            if st["alerted"] is None:
                new.append((level, text))
                st["alerted"] = level
            elif st["alerted"] == "warn" and level == "bad":
                worse.append(text)
                st["alerted"] = level
        keys[key] = st
    for key in list(keys):
        if key in problems or kind_of(key) in errors:
            continue  # still there, or couldn't be checked this time
        st = keys[key]
        if not st.get("alerted"):
            del keys[key]
            continue
        st["gone"] = st.get("gone", 0) + 1
        if st["gone"] >= (RECOVER_CHECKS if every <= 1 else 2):
            fixed.append(st.get("label") or key.split(":", 1)[-1])
            recovered[key] = at
            del keys[key]
    state["recovered"] = recovered

    parts = []
    if restarted:
        parts.append(restarted)
    if new or worse:
        icon = "\U0001F534" if worse or any(l == "bad" for l, _ in new) else "\U0001F7E0"
        lines = ["%s %s needs attention" % (icon, server)]
        lines += ["• " + t for _, t in new]
        lines += ["• Worse: " + t for t in worse]
        parts.append("\n".join(lines))
    if fixed:
        still = [st["text"] for st in keys.values() if st.get("alerted")]
        lines = ["✅ %s: fixed" % server] + ["• %s is fine again" % f for f in fixed]
        if still:
            lines.append("Still open: " + "; ".join(still[:3]) + (" and %d more" % (len(still) - 3) if len(still) > 3 else ""))
        parts.append("\n".join(lines))
    if not parts:
        return None
    return "\n\n".join(parts) + "\n— Orbital server alerts"


def restart_text(server, uptime):
    return "\U0001F501 %s restarted (up again for %s). If you didn't restart it, check its logs." % (server, ago(uptime))


def queue(state, text, at):
    """Adds a message to the outbox, unless the hourly brake is on."""
    state["sent"] = [t for t in state["sent"] if at - t < 3600]
    if len(state["sent"]) + len(state["outbox"]) >= MAX_PER_HOUR:
        state["held"] = state.get("held", 0) + 1
        log("held_back", reason="more than %d messages in an hour" % MAX_PER_HOUR)
        return
    held = state.get("held", 0)
    if held:
        text += "\n(%d more alert%s held back in the last hour to avoid flooding you.)" % (held, "" if held == 1 else "s")
        state["held"] = 0
    state["outbox"].append({"text": text, "at": at})
    while len(state["outbox"]) > OUTBOX_MAX:
        state["outbox"].pop(0)
        state["dropped"] = state.get("dropped", 0) + 1


# ---------------------------------------------------------------- Telegram


def classify_reply(status, body):
    """(kind, detail) for Telegram's answer. Pure; the selftest feeds it real replies."""
    body = body if isinstance(body, dict) else {}
    if status == 200 and body.get("ok"):
        return "ok", ""
    desc = str(body.get("description") or "")
    low = desc.lower()
    params = body.get("parameters") or {}
    if params.get("migrate_to_chat_id"):
        return "migrated", str(params["migrate_to_chat_id"])
    if status == 429 or params.get("retry_after"):
        try:
            wait = int(params.get("retry_after") or 30)
        except (TypeError, ValueError):
            wait = 30
        return "rate", max(1, min(wait, 3600))
    if status in (401, 404):
        return "token", "Telegram no longer accepts the bot token (it was revoked or regenerated in @BotFather)"
    if status == 403:
        if "blocked by the user" in low:
            return "blocked", "the bot was blocked in Telegram"
        if "deactivated" in low:
            return "deactivated", "the Telegram account the alerts went to was deleted"
        if "kicked" in low or "not a member" in low or "removed" in low:
            return "removed", "the bot was removed from the group or channel"
        if "initiate" in low:
            return "not_started", "the chat with the bot was never started (open the bot in Telegram and tap Start)"
        return "forbidden", "Telegram refused to deliver: " + desc
    if status == 400:
        if "chat not found" in low:
            return "chat", "Telegram doesn't know the chat any more (it was deleted, or the bot isn't in it)"
        if "not enough rights" in low or "have no rights" in low or "need administrator rights" in low:
            return "removed", "the bot isn't allowed to post in that group or channel"
        return "bad_message", desc or "bad request"
    if status >= 500:
        return "server", "Telegram had a problem on its side (%d)" % status
    return "server", "Telegram answered %d: %s" % (status, desc or "no details")


def classify_error(error):
    """(kind, words) for a send that got no answer from Telegram."""
    text = scrub(error)
    reason = getattr(error, "reason", None)
    if isinstance(error, (socket.timeout, TimeoutError)) or isinstance(reason, (socket.timeout, TimeoutError)) or "timed out" in text:
        return "timeout", "Telegram didn't answer in time"
    if isinstance(reason, socket.gaierror) or "Name or service not known" in text or "name resolution" in text or "nodename nor servname" in text:
        return "dns", "this server can't look up api.telegram.org (its DNS isn't answering)"
    if "CERTIFICATE" in text or "SSL" in text:
        hint = " This server's clock looks wrong." if time.gmtime().tm_year < 2025 else " Its CA certificates may be missing (install the ca-certificates package)."
        return "tls", "the secure connection to Telegram couldn't be verified." + hint
    if "refused" in text.lower():
        return "network", "the connection to Telegram was refused (a firewall or proxy on the way?)"
    return "network", "this server couldn't reach Telegram (%s)" % text[:200]


_getaddrinfo = socket.getaddrinfo
_IPV4 = [False]


def _getaddrinfo_v4(host, *args, **kwargs):
    res = _getaddrinfo(host, *args, **kwargs)
    if _IPV4[0]:
        return [r for r in res if r[0] == socket.AF_INET] or res
    return res


socket.getaddrinfo = _getaddrinfo_v4


def telegram_send(cfg, text):
    """One sendMessage. (kind, detail): see classify_reply / classify_error."""
    url = "%s/bot%s/sendMessage" % (cfg["api_base"].rstrip("/"), cfg["token"])
    data = json.dumps({"chat_id": cfg["chat_id"], "text": text[:4000], "disable_web_page_preview": True}).encode()
    req = urllib.request.Request(url, data=data, headers={"Content-Type": "application/json", "User-Agent": "orbital-watch/" + VERSION})
    try:
        with urllib.request.urlopen(req, timeout=HTTP_TIMEOUT) as r:
            status, raw = r.status, r.read()
    except urllib.error.HTTPError as e:
        status = e.code
        try:
            raw = e.read()
        except Exception:
            raw = b""
    except Exception as e:  # no answer at all
        return classify_error(e)
    try:
        body = json.loads(raw.decode("utf-8", "replace") or "{}")
    except ValueError:
        body = {}
    return classify_reply(status, body)


def backoff(fails):
    return min(1800, 60 * 2 ** max(0, fails - 1))


def deliver(state, cfg, at, send=telegram_send, deadline=None):
    """Sends what's waiting, oldest first, stopping at the first failure."""
    d = state["delivery"]
    deadline = deadline or at + RUN_BUDGET
    if d.get("state") == "stopped":
        return
    if at < d.get("next_try", 0):
        return
    keep = [m for m in state["outbox"] if at - m["at"] < OUTBOX_TTL]
    if len(keep) < len(state["outbox"]):
        state["dropped"] = state.get("dropped", 0) + len(state["outbox"]) - len(keep)
        log("dropped", count=len(state["outbox"]) - len(keep), reason="older than a day")
    state["outbox"] = keep
    _IPV4[0] = state.get("ipv4_until", 0) > at
    migrations = 0
    while state["outbox"] and time.time() < deadline:
        msg = state["outbox"][0]
        text = msg["text"]
        late = at - msg["at"]
        if late > LATE_AFTER:
            text = "⏱ Noticed %s ago, sent late:\n%s" % (ago(late), text)
        kind, detail = send(cfg, text)
        if kind == "ok":
            state["outbox"].pop(0)
            state["sent"].append(at)
            state["last_sent"] = at
            if d.get("state") != "ok":
                log("delivery_back", after=d.get("reason"))
            state["delivery"] = d = {"state": "ok"}
            log("sent", chars=len(text))
            continue
        if kind == "migrated" and migrations < 2:
            migrations += 1
            log("chat_moved", detail="the group became a supergroup; using its new id")
            cfg["chat_id"] = detail
            try:
                save_config(cfg)
            except OSError as e:
                log("config_not_saved", error=str(e))
            continue
        if kind in STOP_KINDS or kind == "migrated":
            dropped = len(state["outbox"])
            state["outbox"] = []
            state["dropped"] = state.get("dropped", 0) + dropped
            state["delivery"] = {"state": "stopped", "reason": kind, "words": scrub(detail), "since": at}
            log("stopped", reason=kind, words=scrub(detail), dropped=dropped)
            return
        if kind == "rate":
            d.update(state="retrying", reason="rate", words="Telegram asked to wait %ds (too many messages)" % detail, next_try=at + detail)
            d.setdefault("since", at)
            log("rate_limited", wait=detail)
            return
        if kind == "bad_message":
            state["outbox"].pop(0)
            state["dropped"] = state.get("dropped", 0) + 1
            log("message_refused", words=scrub(detail))
            continue
        # timeout, dns, tls, network, server: try again later, waiting longer each time
        fails = d.get("fails", 0) + 1
        if kind == "timeout" and fails >= 2:
            state["ipv4_until"] = at + 86400  # a stalled IPv6 route: IPv4 for a day
        d.update(state="retrying", reason=kind, words=scrub(detail), fails=fails, next_try=at + backoff(fails) - 5)
        d.setdefault("since", at)
        log("send_failed", reason=kind, words=scrub(detail), retry_in=backoff(fails))
        return


# ---------------------------------------------------------------- commands


class Lock:
    """One run at a time (a slow run and the next minute's must not both send)."""

    def __init__(self, wait):
        self.wait, self.fd = wait, None

    def __enter__(self):
        if not os.path.isdir(RUN_DIR):
            os.makedirs(RUN_DIR, 0o700)
        self.fd = os.open(RUN_DIR + "/lock", os.O_RDWR | os.O_CREAT, 0o600)
        end = time.time() + self.wait
        while True:
            try:
                fcntl.flock(self.fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
                return True
            except OSError:
                if time.time() >= end:
                    return False
                time.sleep(0.5)

    def __exit__(self, *a):
        os.close(self.fd)


KEY_RE = re.compile(r"^(disk|inode|memory|load|service|stopped|firewall|container|cert|backup|config|smart|weberrors|cron)(:[^\x00-\x1f]{1,200})?$")
DAILY_RE = re.compile(r"^([01][0-9]|2[0-3]):[0-5][0-9]$")


def without_ignored(cfg, state, problems):
    """Problems the owner chose to ignore are dropped, silently (no "fixed" message)."""
    ignored = set(cfg.get("ignore") or [])
    for key in list(state["keys"]):
        if key in ignored:
            del state["keys"][key]
    return {k: v for k, v in problems.items() if k not in ignored}


def snapshot():
    """A few plain numbers for the daily summary; whatever can't be read is left out."""
    lines = []
    try:
        code, out = run(["df", "-P", "-T", "-l", "-k"])
        disks = []
        for line in out.splitlines()[1:] if code == 0 else []:
            f = line.split()
            if len(f) < 7 or not f[2].isdigit() or IGNORED_FS.match(f[1]):
                continue
            mount, used, avail = " ".join(f[6:]), int(f[3]) * 1024, int(f[4]) * 1024
            if mount.startswith("/snap/") or int(f[2]) * 1024 < 64 * 1024 * 1024 or used + avail == 0:
                continue
            disks.append("%s %d%%" % (mount, round(100.0 * used / (used + avail))))
        if disks:
            lines.append("Disks: " + ", ".join(disks[:6]))
    except Exception:
        pass
    try:
        info = {}
        with open("/proc/meminfo") as f:
            for line in f:
                k, _, v = line.partition(":")
                info[k] = int(v.split()[0]) * 1024
        if info.get("MemTotal"):
            lines.append("Memory: %d%% used" % round(100 - 100.0 * info.get("MemAvailable", 0) / info["MemTotal"]))
    except Exception:
        pass
    try:
        with open("/proc/loadavg") as f:
            load = f.read().split()[:3]
        lines.append("Load: %s (%d cores)" % (" ".join(load), os.cpu_count() or 1))
        with open("/proc/uptime") as f:
            lines.append("Up for %s" % ago(float(f.read().split()[0])))
    except Exception:
        pass
    return lines


def daily_text(cfg, state, at):
    """Once a day at the chosen time (server time): all fine, or what's open.
    If these stop arriving, the watcher (or the server) is down."""
    want = cfg.get("daily")
    if not want or not DAILY_RE.match(str(want)):
        return None
    t = time.localtime(at)
    today = time.strftime("%Y-%m-%d", t)
    if time.strftime("%H:%M", t) < want or state.get("last_daily") == today:
        return None
    state["last_daily"] = today
    open_now = [st["text"] for st in state["keys"].values() if st.get("alerted")]
    head = "\u2600\ufe0f %s daily check: " % cfg["server"]
    head += "all fine." if not open_now else "%d open problem%s:\n%s" % (len(open_now), "" if len(open_now) == 1 else "s", "\n".join("\u2022 " + x for x in open_now[:8]))
    return "\n".join([head] + snapshot()) + "\n\u2014 Orbital server alerts"


def cmd_run():
    with Lock(0) as got:
        if not got:
            return 0  # the previous run is still going
        try:
            cfg = load_config()
        except ConfigError as e:
            log("config_error", error=str(e))
            print(str(e), file=sys.stderr)
            return 2
        state = load_state()
        at = now()
        restarted = None
        try:
            boot, up = boot_facts()
            if state.get("boot_id") and state["boot_id"] != boot:
                log("restarted", uptime=int(up))
                if cfg["checks"].get("restart"):
                    restarted = restart_text(cfg["server"], up)
            state["boot_id"] = boot
        except (OSError, ValueError, IndexError):
            pass
        # Slow checks (certificates, disk health, config tests) run less often.
        skip = set()
        checked = state.setdefault("slow_checked", {"cert": state.get("cert_checked", 0)})
        for kind, every in SLOW_EVERY.items():
            if at - checked.get(kind, 0) < every:
                skip.add(kind)
            else:
                checked[kind] = at
        problems, errors = collect(cfg, at, skip, state)
        problems = without_ignored(cfg, state, problems)
        for kind, err in errors.items():
            if state["check_errors"].get(kind) != err:
                log("check_failed", check=kind, error=scrub(err))
        state["check_errors"] = errors
        # Kinds not looked at this time keep their state, like ones that failed.
        unchecked = dict(errors)
        unchecked.update({k: "not checked this time" for k in skip})
        text = step(state, problems, unchecked, at, cfg["server"], restarted, interval_of(cfg))
        if cfg["checks"].get("logins"):
            try:
                since = int(state.get("login_scan") or at - 120)
                said = new_logins(state, parse_accepted(login_log_text(since - 60)), cfg["server"])
                state["login_scan"] = at
                if said:
                    log("new_login")
                    queue(state, said, at)
            except Exception as e:  # a broken log must not stop the rest
                log("check_failed", check="logins", error=scrub("%s: %s" % (type(e).__name__, e)))
        if text:
            log("alert", lines=text.count("•"))
            queue(state, text, at)
        daily = daily_text(cfg, state, at)
        if daily:
            log("daily")
            queue(state, daily, at)
        state["last_run"] = at
        save_state(state)  # before sending: a crash mid-send must not report twice
        deliver(state, cfg, at)
        save_state(state)
    return 0


def cmd_test():
    """Sends a test message now. When it arrives, stopped sending starts again
    (the owner fixed what was wrong), with a fresh line about what is open."""
    with Lock(30) as got:
        if not got:
            print(json.dumps({"error": "a check is running right now; try again in a minute"}))
            return 1
        try:
            cfg = load_config()
        except ConfigError as e:
            print(json.dumps({"error": str(e), "kind": "config"}))
            return 1
        state = load_state()
        open_now = [st["text"] for st in state["keys"].values() if st.get("alerted")]
        text = "✅ Test from Orbital: alerts about %s will arrive here, even while Orbital is closed." % cfg["server"]
        if open_now:
            text += "\nOpen right now:\n" + "\n".join("• " + t for t in open_now[:8])
        kind, detail = telegram_send(cfg, text)
        if kind == "migrated":
            cfg["chat_id"] = detail
            save_config(cfg)
            kind, detail = telegram_send(cfg, text)
        if kind == "ok":
            was = state["delivery"].get("state")
            if was == "stopped":
                log("resumed", after=state["delivery"].get("reason"))
            # Whatever waited is in the summary above; stale copies aren't sent.
            state["outbox"] = []
            state["delivery"] = {"state": "ok"}
            state["last_sent"] = now()
            state["sent"].append(now())
            log("test_sent")
            save_state(state)
            print(json.dumps({"ok": True, "resumed": was == "stopped"}))
            return 0
        words = detail if isinstance(detail, str) else "Telegram asked to wait %ss" % detail
        log("test_failed", reason=kind, words=scrub(words))
        if kind in STOP_KINDS and state["delivery"].get("state") != "stopped":
            state["delivery"] = {"state": "stopped", "reason": kind, "words": scrub(words), "since": now()}
            save_state(state)
        print(json.dumps({"error": scrub(words), "kind": kind}))
        return 1


def cmd_change(args):
    """`ignore add|remove KEY` and `set daily HH:MM|off`: small changes to the
    settings, made here so Orbital doesn't need the bot token for them."""
    with Lock(30) as got:
        if not got:
            print("a check is running right now; try again in a minute", file=sys.stderr)
            return 1
        try:
            cfg = read_json(CONFIG)
        except (OSError, ValueError) as e:
            print("the settings can't be read: %s" % e, file=sys.stderr)
            return 2
        if len(args) == 3 and args[0] == "ignore" and args[1] in ("add", "remove") and KEY_RE.match(args[2]):
            keys = [k for k in (cfg.get("ignore") or []) if k != args[2]]
            if args[1] == "add":
                keys.append(args[2])
            cfg["ignore"] = keys[-50:]
            log("ignore_" + args[1], key=args[2])
        elif len(args) == 3 and args[:2] == ["set", "daily"] and (args[2] == "off" or DAILY_RE.match(args[2])):
            cfg["daily"] = None if args[2] == "off" else args[2]
            if cfg["daily"]:
                # Set after today's time: the first one comes tomorrow, not now.
                state = load_state()
                if time.strftime("%H:%M") >= cfg["daily"]:
                    state["last_daily"] = time.strftime("%Y-%m-%d")
                else:
                    state.pop("last_daily", None)
                save_state(state)
            log("daily_set", at=args[2])
        elif len(args) == 8 and args[:2] == ["set", "limits"]:
            try:
                v = [float(x) for x in args[2:]]
            except ValueError:
                v = []
            good = len(v) == 6 and all(50 <= x <= 100 for x in v[:4]) and all(0.5 <= x <= 50 for x in v[4:]) and v[0] <= v[1] and v[2] <= v[3] and v[4] <= v[5]
            if not good:
                print("those limits aren't valid", file=sys.stderr)
                return 64
            cfg["thresholds"] = dict(zip(("diskWarn", "diskBad", "memWarn", "memBad", "loadWarn", "loadBad"), v))
            log("limits_set")
        else:
            print("unknown change: %s" % " ".join(args)[:200], file=sys.stderr)
            return 64
        save_config(cfg)
        print("ok")
        return 0


def cmd_status():
    out = {"version": VERSION}
    try:
        cfg = load_config()
        out.update(server=cfg["server"], channel=cfg.get("channel"), channelId=cfg.get("channel_id"), chatId=str(cfg.get("chat_id") or ""), checks=cfg["checks"], thresholds=cfg["thresholds"], interval=interval_of(cfg), ignore=cfg.get("ignore") or [], daily=cfg.get("daily"))
    except ConfigError as e:
        out["configError"] = str(e)
    st = load_state()
    out.update(
        delivery=st["delivery"],
        outbox=len(st["outbox"]),
        held=st.get("held", 0),
        dropped=st.get("dropped", 0),
        cronLog=cron_recording(),
        lastRun=st.get("last_run"),
        lastSent=st.get("last_sent"),
        checkErrors=st.get("check_errors", {}),
        problems=[{"key": k, "level": v.get("level"), "text": v.get("text"), "alerted": bool(v.get("alerted"))} for k, v in sorted(st["keys"].items())],
        now=now(),
    )
    print(scrub(json.dumps(out, ensure_ascii=False)))
    return 0


# ---------------------------------------------------------------- selftest


def selftest():
    import tempfile

    global CONFIG, STATE_DIR, STATE, RUN_DIR, LOG
    tmp = tempfile.mkdtemp()
    CONFIG, STATE_DIR, STATE, RUN_DIR, LOG = tmp + "/config.json", tmp, tmp + "/state.json", tmp + "/run", tmp + "/watch.log"
    T0 = 1_800_000_000.0

    # Telegram's real answers are told apart.
    assert classify_reply(200, {"ok": True, "result": {}}) == ("ok", "")
    assert classify_reply(403, {"ok": False, "error_code": 403, "description": "Forbidden: bot was blocked by the user"})[0] == "blocked"
    assert classify_reply(403, {"ok": False, "description": "Forbidden: user is deactivated"})[0] == "deactivated"
    assert classify_reply(403, {"ok": False, "description": "Forbidden: bot was kicked from the supergroup chat"})[0] == "removed"
    assert classify_reply(403, {"ok": False, "description": "Forbidden: bot is not a member of the channel chat"})[0] == "removed"
    assert classify_reply(403, {"ok": False, "description": "Forbidden: bot can't initiate conversation with a user"})[0] == "not_started"
    assert classify_reply(401, {"ok": False, "description": "Unauthorized"})[0] == "token"
    assert classify_reply(404, {"ok": False, "description": "Not Found"})[0] == "token"
    assert classify_reply(400, {"ok": False, "description": "Bad Request: chat not found"})[0] == "chat"
    assert classify_reply(400, {"ok": False, "description": "Bad Request: not enough rights to send text messages to the chat"})[0] == "removed"
    assert classify_reply(400, {"ok": False, "description": "Bad Request: group chat was upgraded to a supergroup chat", "parameters": {"migrate_to_chat_id": -1001234}}) == ("migrated", "-1001234")
    assert classify_reply(429, {"ok": False, "description": "Too Many Requests: retry after 17", "parameters": {"retry_after": 17}}) == ("rate", 17)
    assert classify_reply(400, {"ok": False, "description": "Bad Request: message is too long"})[0] == "bad_message"
    assert classify_reply(502, {})[0] == "server"
    assert classify_error(socket.timeout("timed out"))[0] == "timeout"
    assert classify_error(urllib.error.URLError(socket.gaierror(-2, "Name or service not known")))[0] == "dns"
    assert classify_error(urllib.error.URLError(ConnectionRefusedError(111, "Connection refused")))[0] == "network"
    assert classify_error(urllib.error.URLError(ssl.SSLError(1, "[SSL: CERTIFICATE_VERIFY_FAILED] certificate verify failed")))[0] == "tls"

    # The token never shows.
    _TOKEN[0] = "123456789:AAH0abcdefghijklmnopqrstuvwxyz012345"
    assert "AAH0" not in scrub("https://api.telegram.org/bot123456789:AAH0abcdefghijklmnopqrstuvwxyz012345/sendMessage failed")
    assert "AAH0" not in scrub("bot987654321:ZZZ0abcdefghijklmnopqrstuvwxyz")
    cfg = {"token": _TOKEN[0], "chat_id": "42", "server": "web-1", "api_base": "https://api.telegram.org", "checks": dict(DEFAULT_CHECKS), "thresholds": dict(DEFAULT_THRESHOLDS)}
    save_config(cfg)

    # A disk problem is reported after two checks, once, then fixed after three calm ones.
    s = fresh_state()
    disk = {"disk:/": ("bad", "Disk / is 97% full (1.0 GB free)", "Disk /")}
    assert step(s, disk, {}, T0, "web-1") is None
    msg = step(s, disk, {}, T0 + 60, "web-1")
    assert msg and "web-1 needs attention" in msg and "Disk / is 97% full" in msg, msg
    assert step(s, disk, {}, T0 + 120, "web-1") is None
    assert step(s, {}, {}, T0 + 180, "web-1") is None
    assert step(s, {}, {"disk": "df: timed out"}, T0 + 200, "web-1") is None  # unknown isn't calm
    assert step(s, {}, {}, T0 + 240, "web-1") is None
    msg = step(s, {}, {}, T0 + 300, "web-1")
    assert msg and "fixed" in msg and "Disk / is fine again" in msg, msg
    # Back soon after: it must last longer before a second alert (flapping).
    for i in range(4):
        assert step(s, disk, {}, T0 + 360 + i * 60, "web-1") is None
    assert step(s, disk, {}, T0 + 600, "web-1")
    # A problem that went away before it was reported says nothing.
    s = fresh_state()
    assert step(s, {"load": ("bad", "Load 9", "Load")}, {}, T0, "web-1") is None
    assert step(s, {}, {}, T0 + 60, "web-1") is None and not s["keys"]
    # A failed service is reported at once; warn → bad says "Worse".
    s = fresh_state()
    msg = step(s, {"service:nginx.service": ("bad", "nginx failed", "nginx")}, {}, T0, "web-1")
    assert "nginx failed" in msg and "\U0001F534" in msg
    d1 = {"disk:/data": ("warn", "Disk /data is 88% full", "Disk /data")}
    step(s, d1, {}, T0, "web-1")
    assert "\U0001F7E0" in step(s, d1, {}, T0 + 60, "web-1")
    assert "Worse: Disk /data is 96% full" in step(s, {"disk:/data": ("bad", "Disk /data is 96% full", "Disk /data")}, {}, T0 + 120, "web-1")
    # Checking less often needs fewer checks in a row, but never one for a spike.
    assert [checks_needed(k, 1) for k in ("memory", "load", "service")] == [3, 5, 1]
    assert [checks_needed(k, 5) for k in ("disk", "memory", "load", "service", "cert")] == [2, 2, 2, 1, 1]
    assert checks_needed("load", 2) == 3
    s = fresh_state()
    busy = {"load": ("bad", "Load 9", "Load")}
    assert step(s, busy, {}, T0, "web-1", every=5) is None
    assert step(s, busy, {}, T0 + 300, "web-1", every=5)
    assert step(s, {}, {}, T0 + 600, "web-1", every=5) is None
    assert "fixed" in step(s, {}, {}, T0 + 900, "web-1", every=5)

    # A kind not checked this time (certificates, hourly) keeps its state.
    s = fresh_state()
    cert = {"cert:a.example.com": ("warn", "Certificate a.example.com expires in 9 days", "Certificate a.example.com")}
    assert step(s, cert, {}, T0, "web-1")
    for i in range(5):
        assert step(s, {}, {"cert": "not checked this time"}, T0 + 60 * (i + 1), "web-1") is None
    assert "cert:a.example.com" in s["keys"]
    # A restart is said at once.
    assert "restarted" in step(fresh_state(), {}, {}, T0, "web-1", restart_text("web-1", 180))

    # Sending: in order; a late one says so.
    sent = []

    def ok(cfg, text):
        sent.append(text)
        return "ok", ""

    s = fresh_state()
    queue(s, "first", T0)
    queue(s, "second", T0 + 10)
    deliver(s, cfg, T0 + 400, send=ok)
    assert sent[0].startswith("⏱ Noticed") and sent[0].endswith("first") and sent[1].endswith("second") and not s["outbox"]
    assert s["delivery"]["state"] == "ok" and s["last_sent"] == T0 + 400

    # Blocked: stops at once, drops what waited, and stays stopped (no more tries).
    calls = []

    def blocked(cfg, text):
        calls.append(text)
        return classify_reply(403, {"ok": False, "description": "Forbidden: bot was blocked by the user"})

    s = fresh_state()
    queue(s, "a", T0)
    queue(s, "b", T0)
    deliver(s, cfg, T0, send=blocked)
    assert s["delivery"]["state"] == "stopped" and s["delivery"]["reason"] == "blocked" and not s["outbox"] and len(calls) == 1
    queue(s, "c", T0 + 60)
    deliver(s, cfg, T0 + 60, send=blocked)
    assert len(calls) == 1, "a blocked bot must not be tried again"

    # Network trouble: kept, retried later with longer pauses, never twice in the same minute.
    calls = []

    def down(cfg, text):
        calls.append(text)
        return classify_error(urllib.error.URLError(ConnectionRefusedError(111, "Connection refused")))

    s = fresh_state()
    queue(s, "x", T0)
    deliver(s, cfg, T0, send=down)
    assert s["delivery"]["state"] == "retrying" and len(s["outbox"]) == 1
    deliver(s, cfg, T0 + 30, send=down)
    assert len(calls) == 1
    deliver(s, cfg, T0 + 60, send=down)
    assert len(calls) == 2 and s["delivery"]["next_try"] > T0 + 150
    deliver(s, cfg, T0 + 200, send=ok)
    assert not s["outbox"] and s["delivery"] == {"state": "ok"}
    # Waiting messages expire after a day.
    s = fresh_state()
    queue(s, "old", T0)
    deliver(s, cfg, T0 + OUTBOX_TTL + 1, send=ok)
    assert s["dropped"] == 1 and not s["outbox"]
    # Timeouts twice: IPv4 for a day.
    s = fresh_state()
    queue(s, "t", T0)
    for i in range(2):
        s["delivery"]["next_try"] = 0
        deliver(s, cfg, T0 + i, send=lambda c, t: classify_error(socket.timeout("timed out")))
    assert s["ipv4_until"] > T0

    # Too many requests: waits as long as Telegram says.
    s = fresh_state()
    queue(s, "r", T0)
    deliver(s, cfg, T0, send=lambda c, t: classify_reply(429, {"parameters": {"retry_after": 300}}))
    assert s["delivery"]["next_try"] == T0 + 300 and s["outbox"]

    # A group that became a supergroup: the new id is saved and used.
    tries = []

    def moved(c, text):
        tries.append(c["chat_id"])
        if c["chat_id"] == "42":
            return classify_reply(400, {"parameters": {"migrate_to_chat_id": -100777}})
        return "ok", ""

    s = fresh_state()
    queue(s, "m", T0)
    deliver(s, dict(cfg), T0, send=moved)
    assert tries == ["42", "-100777"] and not s["outbox"] and read_json(CONFIG)["chat_id"] == "-100777"
    save_config(cfg)

    # A message Telegram refuses is dropped; the rest still go.
    s = fresh_state()
    queue(s, "bad", T0)
    queue(s, "good", T0)
    replies = iter([classify_reply(400, {"description": "Bad Request: message is too long"}), ("ok", "")])
    deliver(s, cfg, T0, send=lambda c, t: next(replies))
    assert not s["outbox"] and s["dropped"] == 1

    # The hourly brake, and the note about what it held back.
    s = fresh_state()
    for i in range(MAX_PER_HOUR + 3):
        queue(s, "n%d" % i, T0)
    assert len(s["outbox"]) == MAX_PER_HOUR and s["held"] == 3
    s["outbox"], s["sent"] = [], []
    queue(s, "later", T0 + 3700)
    assert "3 more alerts held back" in s["outbox"][0]["text"]

    # State: saved atomically, a damaged file is set aside, the memory copy wins when newer.
    s = fresh_state()
    s["boot_id"] = "disk"
    save_state(s)
    assert load_state()["boot_id"] == "disk"
    s["boot_id"] = "memory"
    s["saved_at"] = now() + 10
    write_json(RUN_DIR + "/state.json", s)
    assert load_state()["boot_id"] == "memory"
    with open(STATE, "w") as f:
        f.write("{half")
    os.unlink(RUN_DIR + "/state.json")
    assert load_state()["keys"] == {} and os.path.exists(STATE + ".bad")
    assert oct(os.stat(CONFIG).st_mode & 0o777) == "0o600"

    # A config without a token is refused in words.
    write_json(CONFIG, {"chat_id": "1"})
    try:
        load_config()
        raise AssertionError("no token accepted")
    except ConfigError as e:
        assert "set the alerts up again" in str(e)

    # The log never holds the token, and stays small.
    log("x", detail="bot123456789:AAH0abcdefghijklmnopqrstuvwxyz012345")
    assert "AAH0" not in open(LOG).read()

    # Ignored problems are dropped without a "fixed" message.
    s = fresh_state()
    step(s, {"cert:old.example.com": ("warn", "Certificate old.example.com expires in 9 days", "Certificate old.example.com")}, {}, T0, "web-1")
    assert s["keys"]
    cfg2 = {"ignore": ["cert:old.example.com"]}
    left = without_ignored(cfg2, s, {"cert:old.example.com": ("warn", "x", "y"), "load": ("bad", "Load 9", "Load")})
    assert list(left) == ["load"] and not s["keys"]
    assert KEY_RE.match("disk:/var/lib/docker") and KEY_RE.match("memory") and not KEY_RE.match("disk:/a\nb") and not KEY_RE.match("x; rm -rf /")
    # The daily summary: once a day after its time, saying what's open.
    s = fresh_state()
    dcfg = {"server": "web-1", "daily": "00:00"}
    assert daily_text(dict(dcfg, daily=None), s, T0) is None
    first = daily_text(dcfg, s, T0)
    assert first and "web-1 daily check: all fine." in first, first
    assert daily_text(dcfg, s, T0 + 60) is None
    s["keys"]["disk:/"] = {"alerted": "bad", "text": "Disk / is 97% full"}
    s["last_daily"] = "1999-01-01"
    assert "1 open problem:\n\u2022 Disk / is 97% full" in daily_text(dcfg, s, T0)

    # Orbital's tools: enabled services that don't run (not oneshot, not failed).
    show = "Id=nginx.service\nActiveState=inactive\nType=forking\nUnitFileState=enabled\n\nId=ufw.service\nActiveState=inactive\nType=oneshot\nUnitFileState=enabled\n\nId=redis-server.service\nActiveState=failed\nType=notify\nUnitFileState=enabled\n\nId=mysql.service\nActiveState=inactive\nType=notify\nUnitFileState=disabled\n\nId=myapp.service\nActiveState=active\nType=simple\nUnitFileState=enabled\n"
    assert list(parse_unit_show(show)) == ["stopped:nginx.service"], parse_unit_show(show)
    assert is_tool_unit("php8.2-fpm.service") and is_tool_unit("postgresql@16-main.service") and not is_tool_unit("ufw.service")
    # The firewall: on in its settings but not filtering.
    assert parse_ufw("ENABLED=yes\n", "Status: inactive\n") and not parse_ufw("ENABLED=no\n", "Status: inactive")
    assert not parse_ufw("ENABLED=yes\n", "Status: active\n")
    # Containers meant to run that stopped with an error; someone's docker stop isn't one.
    crashed = parse_crashed("/api\tunless-stopped\t1\tfalse\n/worker\talways\t137\tfalse\n/job\tno\t2\tfalse\n/cache\tno\t137\ttrue\n")
    assert sorted(crashed) == ["container:api", "container:cache"] and "exit code 1" in crashed["container:api"][1] and "memory" in crashed["container:cache"][1]
    # Orbital's scheduled backups: the last run failed.
    global BACKUP_SCRIPTS, BACKUP_DIR, UNIT_DIR
    BACKUP_SCRIPTS, BACKUP_DIR, UNIT_DIR = tmp + "/lib", tmp + "/backups", tmp + "/units"
    for d in (BACKUP_SCRIPTS, BACKUP_DIR + "/site", BACKUP_DIR + "/db", tmp + "/elsewhere", UNIT_DIR):
        os.makedirs(d)
    with open(BACKUP_SCRIPTS + "/backup-site.sh", "w") as f:
        f.write('#!/bin/sh\n# orbital-backup {"id": "site", "name": "Site files"}\n')
    with open(BACKUP_SCRIPTS + "/backup-db.sh", "w") as f:
        f.write('#!/bin/sh\n# orbital-backup {"id": "db", "name": "Shop database"}\n# orbital-dir %s/elsewhere\n' % tmp)
    with open(BACKUP_DIR + "/site/backup.log", "w") as f:
        f.write("1 failed old\n2 ok /x 10\n")
    with open(tmp + "/elsewhere/backup.log", "w") as f:
        f.write("1 ok /x 10\n2 failed pg_dump: connection refused\n")
    found, _ = backup_problems()
    assert list(found) == ["backup:db"] and "Shop database failed: pg_dump: connection refused" in found["backup:db"][1], found
    # Services made in Orbital are found by their mark.
    with open(UNIT_DIR + "/myapp.service", "w") as f:
        f.write("# Created by Orbital\n[Unit]\n")
    with open(UNIT_DIR + "/other.service", "w") as f:
        f.write("[Unit]\n")
    assert orbital_units() == ["myapp.service"]
    # A disk that says it's failing.
    assert parse_smart("/dev/sda", "SMART overall-health self-assessment test result: FAILED!\n")
    assert not parse_smart("/dev/sda", "SMART overall-health self-assessment test result: PASSED\n")
    assert parse_smart("/dev/sdb", "SMART Health Status: FIRMWARE IMPENDING FAILURE\n") and not parse_smart("/dev/sdb", "SMART Health Status: OK\n")
    for k in ("stopped:nginx.service", "firewall", "backup:db", "config:nginx", "smart:/dev/sda"):
        assert KEY_RE.match(k), k

    # New sign-in addresses: the first look only learns, later ones are said once.
    log_text = (
        "sshd[1]: Accepted publickey for alex from 203.0.113.9 port 51000 ssh2: ED25519 SHA256:x\n"
        "sshd[2]: Accepted password for deploy from 198.51.100.4 port 40000 ssh2\n"
        "sshd[3]: Failed password for root from 192.0.2.7 port 1 ssh2\n"
        "sshd[4]: Accepted publickey for alex from 127.0.0.1 port 2 ssh2\n"
    )
    seen = parse_accepted(log_text)
    assert seen == [("alex", "203.0.113.9", "publickey"), ("deploy", "198.51.100.4", "password"), ("alex", "127.0.0.1", "publickey")], seen
    ls = {}
    assert new_logins(ls, seen, "web-1") is None and ls["known_ips"] == ["203.0.113.9", "198.51.100.4"]
    assert new_logins(ls, seen, "web-1") is None
    msg = new_logins(ls, [("sam", "192.0.2.50", "publickey"), ("alex", "203.0.113.9", "publickey")], "web-1")
    assert "sam signed in from 192.0.2.50 with a key" in msg and "alex" not in msg, msg
    many = new_logins(ls, [("u", "192.0.2.%d" % i, "password") for i in range(100, 106)], "web-1")
    assert "and 3 more new addresses" in many and many.count("signed in") == 3
    assert parse_accepted("Accepted publickey for ; rm -rf from 1.2.3.4 port 1") == []

    # Web server errors: judged over the last runs, and only with enough requests.
    ok_line = '203.0.113.5 - - [12/Dec/2026:10:00:00 +0000] "GET / HTTP/1.1" 200 12 "-" "x"\n'
    bad_line = '203.0.113.5 - - [12/Dec/2026:10:00:01 +0000] "GET /a HTTP/1.1" 502 12 "-" "x"\n'
    assert count_statuses(ok_line * 30 + bad_line * 20) == (50, 20)
    assert judge_web("nginx", [[30, 0], [20, 1]]) == {}
    warn = judge_web("nginx", [[40, 20], [30, 5]])  # 25 of 70: over a fifth
    assert warn["weberrors:nginx"][0] == "warn" and "25 of its last 70" in warn["weberrors:nginx"][1], warn
    assert judge_web("nginx", [[100, 15]]) == {}  # 15%: not enough
    bad = judge_web("nginx", [[40, 20], [40, 30]])  # 50 of 80
    assert bad["weberrors:nginx"][0] == "bad", bad
    assert judge_web("nginx", [[5, 5]]) == {}  # too few requests to say anything
    # Reading a real file: the first look skips what was already there, later runs read only what was added.
    import tempfile

    global WEB_LOGS
    saved_logs = WEB_LOGS
    with tempfile.TemporaryDirectory() as d:
        path = d + "/access.log"
        with open(path, "w") as f:
            f.write(bad_line * 100)
        WEB_LOGS = (("nginx", path),)
        ws = {}
        assert web_error_problems(ws) == ({}, None)  # old lines aren't news
        with open(path, "a") as f:
            f.write(ok_line * 20 + bad_line * 60)
        found, err = web_error_problems(ws)
        assert "weberrors:nginx" in found and err is None, found
        with open(path, "w") as f:  # rotated: starts over, nothing carried
            f.write(ok_line * 3)
        found, err = web_error_problems(ws)
        assert err is None and ws["weblogs"][path]["offset"] == len(ok_line) * 3, ws
    WEB_LOGS = saved_logs

    # Cron jobs: told apart by their process id, over several runs of the watcher.
    def cl(t, pid, what):
        return "%d.5 web CRON[%d]: %s\n" % (t, pid, what)

    going = set()
    past = {40: ("deploy", "/srv/report.sh")}
    cs = {"seen": 90.0}
    cron_runs(cs, cl(80, 7, "(root) CMD (old)") + cl(80, 6, "(CRON) error (grandchild #7 failed with exit status 1)")
              + cl(100, 11, "(deploy) CMD (backup.sh a)") + cl(100, 12, "(deploy) CMD (ping (x))") + cl(100, 13, "(root) CMD (slow)")
              + cl(101, 10, "(CRON) error (grandchild #11 failed with exit status 3)") + cl(101, 9, "(CRON) error (grandchild #40 terminated by signal 9)")
              + cl(101, 9, "(CRON) info (No MTA installed, discarding output)"), lambda p: p in going, past.get)
    assert set(cs["failed"]) == {"deploy backup.sh a", "deploy /srv/report.sh"} and cs["seen"] == 101.5, cs
    assert cs["failed"]["deploy backup.sh a"]["code"] == 3 and cs["failed"]["deploy /srv/report.sh"]["signal"] == 9
    # The next run is still going: open until it ends; the same lines again change nothing.
    going.add(21)
    cron_runs(cs, cl(100, 11, "(deploy) CMD (backup.sh a)") + cl(200, 21, "(deploy) CMD (backup.sh a)"), lambda p: p in going, past.get)
    assert "deploy backup.sh a" in cs["failed"], cs
    going.clear()
    cron_runs(cs, "", lambda p: p in going, past.get)
    assert set(cs["failed"]) == {"deploy /srv/report.sh"}, cs
    cron_runs(cs, cl(300, 31, "(deploy) CMD (/srv/report.sh)"), lambda p: p in going, past.get)
    assert not cs["failed"], cs
    assert cron_command("*/5 * * * *  tar cf /b/$(date +\\%F).tar /srv%in\n", False) == "tar cf /b/$(date +%F).tar /srv"
    assert cron_command("@daily root\texit 3\n", True) == "exit 3" and cron_command("MAILTO=a@b.c d e f g h i\n", False) is None
    assert cron_command("#orbital-paused# 0 3 * * * x\n", False) is None and cron_command("0 3 * * * x || exit 3\n", False) == "x || exit 3"
    k, words = cron_text({"user": "deploy", "cmd": "/opt/x.sh  --token abc123", "code": 127})
    assert k == "cron:deploy: /opt/x.sh --token ***" and KEY_RE.match(k), k
    assert words == "Cron job failed (exit 127, command not found): /opt/x.sh --token *** (runs as deploy)", words
    for raw in ("mysqldump -u root -phunter2x shop", "PGPASSWORD=hunter2x pg_dump", "curl https://u:hunter2x@h.example.com/", "curl -H 'Authorization: Bearer hunter2x' x", "x --password 'hunter2x y'", "x --api-key=hunter2x", "x --token hunter2x"):
        assert "hunter2x" not in hide_secrets(raw), hide_secrets(raw)
    assert hide_secrets("/opt/auth-sync daily") == "/opt/auth-sync daily"
    assert hide_secrets("rsync -a -p /srv /backup && tar -pczf /b/x.tgz /srv") == "rsync -a -p /srv /backup && tar -pczf /b/x.tgz /srv"
    for raw in ("find /tmp -path './x*' -mtime +7 -print -delete", "/opt/send-the-weekly-report-to-every-customer.sh"):
        assert hide_secrets(raw) == raw, hide_secrets(raw)
    assert hide_secrets("x 0123456789abcdef0123456789abcdef01") == "x ***"
    assert CRON_GUARD_RE.match("test -x /usr/bin/certbot -a \\! -d /run/systemd/system && certbot -q renew")
    assert CRON_GUARD_RE.match("[ -x /usr/lib/x ] && /usr/lib/x") and not CRON_GUARD_RE.match("cd /srv && ./x.sh")

    print("ok")
    return 0


def main(argv):
    cmd = argv[1] if len(argv) > 1 else "run"
    if cmd == "run":
        return cmd_run()
    if cmd == "test":
        return cmd_test()
    if cmd == "status":
        return cmd_status()
    if cmd in ("ignore", "set"):
        return cmd_change(argv[1:])
    if cmd == "selftest":
        return selftest()
    if cmd == "version":
        print(VERSION)
        return 0
    print("usage: watch.py run|test|status|version", file=sys.stderr)
    return 64


if __name__ == "__main__":
    sys.exit(main(sys.argv))
