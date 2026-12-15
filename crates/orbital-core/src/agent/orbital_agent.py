#!/usr/bin/env python3
"""Orbital's server agent: answers your questions about this server in a
Telegram chat, using Claude or ChatGPT, and messages you when something
breaks.

* Only the Telegram account that paired with the one-time code Orbital
  showed is answered; everyone else is ignored.
* Looking is free: status, logs, services, containers, disk, certificates,
  updates and ports. Anything that changes the server (restarting a service
  or container, running a command) is shown in the chat first and only runs
  after you tap Approve.
* Files that hold secrets (this agent's config, /etc/shadow, private keys)
  are never read, so they never reach the AI provider or Telegram.
* Every question, tool call and decision is written to
  /var/log/orbital-agent.log (never the keys).

Installed by Orbital: /opt/orbital-agent/agent.py, config in
/etc/orbital-agent/config.json (root only), state in /var/lib/orbital-agent.
Telegram is spoken with the standard library; the AI provider through its
official SDK, installed in /opt/orbital-agent/venv.
"""

import hashlib
import json
import os
import re
import shlex
import shutil
import socket
import subprocess
import sys
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid

VERSION = "1.6.1"
CONFIG = "/etc/orbital-agent/config.json"
STATE_DIR = "/var/lib/orbital-agent"
STATE = STATE_DIR + "/state.json"
LOG = "/var/log/orbital-agent.log"
# Present while the owner can't be messaged (bot blocked, account deleted):
# alerts and summaries wait instead of knocking on a closed door every few
# minutes. A message from the owner, or a test from Orbital, clears it.
BLOCKED = STATE_DIR + "/blocked.json"

CLAUDE_MODEL = "claude-opus-5-5"
MAX_HISTORY_MESSAGES = 60  # a conversation starts over after this many messages
IDLE_RESET_SECONDS = 2 * 3600  # or after two quiet hours
APPROVAL_TTL = 15 * 60
PAIR_ATTEMPTS = 5
TOOL_OUTPUT_LIMIT = 12000
ALERT_EVERY = 300

NAME_RE = re.compile(r"^[A-Za-z0-9@._:+-]{1,128}$")
# Never read (their contents could reach the AI provider and Telegram).
SECRET_PATHS = re.compile(
    r"^(/etc/orbital-agent(/|$)|/etc/shadow|/etc/gshadow|/etc/sudoers|/etc/ssl/private/|/root/\.ssh/|/home/[^/]+/\.ssh/|/etc/ssh/ssh_host_.*_key$|/etc/letsencrypt/(live|archive)/.*(privkey|key))"
    r"|(\.key|\.pem|id_rsa|id_ed25519|id_ecdsa|\.env)$"
)


# ---------------------------------------------------------------- utilities


def log(event, **fields):
    rec = {"time": time.strftime("%Y-%m-%dT%H:%M:%S"), "event": event, **fields}
    try:
        with open(LOG, "a") as f:
            f.write(json.dumps(rec, ensure_ascii=False) + "\n")
    except OSError:
        pass


def load_json(path, default):
    try:
        with open(path) as f:
            return json.load(f)
    except (OSError, ValueError):
        return default


def save_json(path, data, mode=0o600):
    tmp = path + ".tmp"
    fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, mode)
    with os.fdopen(fd, "w") as f:
        json.dump(data, f, indent=2)
    os.replace(tmp, path)


def clip(text, limit=TOOL_OUTPUT_LIMIT):
    text = text or ""
    return text if len(text) <= limit else text[: limit // 2] + "\n…(cut)…\n" + text[-limit // 2 :]


def run(args, timeout=60, shell=False):
    """Run a command (an argument list, never a shell unless asked) and return its output."""
    try:
        p = subprocess.run(args, shell=shell, capture_output=True, text=True, timeout=timeout)
        out = (p.stdout or "") + (("\n" + p.stderr) if p.stderr.strip() else "")
        return clip(out.strip() or "(no output)") + ("" if p.returncode == 0 else f"\n(exit code {p.returncode})")
    except FileNotFoundError:
        return f"{args[0] if isinstance(args, list) else args.split()[0]} is not installed on this server"
    except subprocess.TimeoutExpired:
        return f"(stopped after {timeout} s without finishing)"


def have(cmd):
    return subprocess.run(["sh", "-c", f"command -v {shlex.quote(cmd)} >/dev/null 2>&1"]).returncode == 0


def valid_name(name):
    if not isinstance(name, str) or not NAME_RE.match(name):
        raise ValueError("names are letters, digits and @ . _ : + - only")
    return name


def lines_arg(n, default=80, top=400):
    try:
        return max(1, min(top, int(n)))
    except (TypeError, ValueError):
        return default


def secret_path(path):
    """The path as written and where it really leads (a symlink can point into a secret folder)."""
    return any(SECRET_PATHS.search(p) for p in {os.path.normpath(path), os.path.realpath(path)})


# ------------------------------------------------------------------- tools

READ_TOOLS = {
    "server_overview": {
        "description": "Hostname, OS, uptime, load, memory, disks, failed services and pending updates. Start here for any general question about the server's health.",
        "properties": {},
    },
    "list_services": {
        "description": "systemd services: the failed ones, the running ones, or all.",
        "properties": {"state": {"type": "string", "enum": ["failed", "running", "all"]}},
    },
    "service_status": {
        "description": "Status of one systemd service (active or not, since when, main PID, memory, last lines).",
        "properties": {"name": {"type": "string", "description": "unit name, e.g. nginx or nginx.service"}},
        "required": ["name"],
    },
    "service_logs": {
        "description": "The last lines of a systemd service's journal.",
        "properties": {
            "name": {"type": "string"},
            "lines": {"type": "integer", "description": "how many lines, up to 400"},
            "since": {"type": "string", "description": "optional, journalctl --since value such as '1 hour ago' or 'today'"},
        },
        "required": ["name"],
    },
    "recent_errors": {
        "description": "Recent error-level messages from the whole system journal.",
        "properties": {"lines": {"type": "integer"}, "since": {"type": "string"}},
    },
    "list_containers": {
        "description": "All Docker containers with their state, image, ports and status.",
        "properties": {},
    },
    "container_logs": {
        "description": "The last lines of a Docker container's logs.",
        "properties": {"name": {"type": "string"}, "lines": {"type": "integer"}},
        "required": ["name"],
    },
    "container_details": {
        "description": "Why a container stopped or restarts: its state, exit code, OOM kill, restart count, health and restart policy.",
        "properties": {"name": {"type": "string"}},
        "required": ["name"],
    },
    "disk_usage": {
        "description": "Disk space per mounted filesystem, and the biggest folders inside a path.",
        "properties": {"path": {"type": "string", "description": "folder to look inside, default /"}},
    },
    "top_processes": {
        "description": "The processes using the most CPU and memory right now.",
        "properties": {"sort": {"type": "string", "enum": ["cpu", "memory"]}},
    },
    "listening_ports": {
        "description": "Which ports are open and which program listens on each, plus the firewall (ufw) status.",
        "properties": {},
    },
    "certificates": {
        "description": "Let's Encrypt certificates (certbot) with their domains and days left.",
        "properties": {},
    },
    "available_updates": {
        "description": "Package updates waiting to be installed (security ones marked where apt says so) and whether a reboot is needed.",
        "properties": {},
    },
    "read_file": {
        "description": "Read a text file such as a log or a config (the last lines for big files). Files holding secrets (keys, passwords, this agent's config) are refused.",
        "properties": {"path": {"type": "string"}, "lines": {"type": "integer", "description": "last N lines, up to 400"}},
        "required": ["path"],
    },
}

ACTION_TOOLS = {
    "service_action": {
        "description": "Start, stop, restart or reload a systemd service. The user is asked to approve it in Telegram first.",
        "properties": {
            "name": {"type": "string"},
            "action": {"type": "string", "enum": ["start", "stop", "restart", "reload"]},
            "reason": {"type": "string", "description": "one short sentence shown to the user"},
        },
        "required": ["name", "action", "reason"],
    },
    "container_action": {
        "description": "Start, stop or restart a Docker container. The user is asked to approve it first.",
        "properties": {
            "name": {"type": "string"},
            "action": {"type": "string", "enum": ["start", "stop", "restart"]},
            "reason": {"type": "string"},
        },
        "required": ["name", "action", "reason"],
    },
    "run_command": {
        "description": "Run a shell command as root, for anything the other tools can't do. Shown to the user exactly as written and run only after they approve. Prefer the read-only tools for looking.",
        "properties": {
            "command": {"type": "string"},
            "reason": {"type": "string", "description": "why, in one short sentence"},
        },
        "required": ["command", "reason"],
    },
}


def tool_schemas():
    """Tool definitions in a provider-neutral form: name, description, JSON schema."""
    out = []
    for name, t in {**READ_TOOLS, **ACTION_TOOLS}.items():
        schema = {"type": "object", "properties": t["properties"], "additionalProperties": False}
        if t.get("required"):
            schema["required"] = t["required"]
        out.append({"name": name, "description": t["description"], "schema": schema})
    return out


OVERVIEW = r"""
echo "host: $(hostname) · $(. /etc/os-release 2>/dev/null; echo "$PRETTY_NAME") · kernel $(uname -r)"
echo "uptime: $(uptime -p 2>/dev/null || uptime)"
echo "load: $(cut -d' ' -f1-3 /proc/loadavg) on $(nproc) cores"
free -h 2>/dev/null | sed -n '1,3p'
df -hT -x tmpfs -x devtmpfs -x squashfs -x overlay 2>/dev/null
f=$(systemctl --failed --no-legend --plain 2>/dev/null | awk '{print $1}' | tr '\n' ' ')
echo "failed services: ${f:-none}"
[ -x /usr/lib/update-notifier/apt-check ] && echo "updates (all;security): $(/usr/lib/update-notifier/apt-check 2>&1)"
[ -f /var/run/reboot-required ] && echo "reboot required: yes"
true
"""


def run_read_tool(name, a):
    if name == "server_overview":
        return run(OVERVIEW, shell=True)
    if name == "list_services":
        state = a.get("state", "failed")
        args = ["systemctl", "list-units", "--type=service", "--no-pager", "--plain", "--no-legend"]
        if state == "failed":
            args.append("--state=failed")
        elif state == "running":
            args.append("--state=running")
        else:
            args.append("--all")
        return run(args)
    if name == "service_status":
        return run(["systemctl", "status", "--no-pager", "-n", "15", "--", valid_name(a["name"])])
    if name == "service_logs":
        args = ["journalctl", "-u", valid_name(a["name"]), "-n", str(lines_arg(a.get("lines"))), "--no-pager"]
        if a.get("since"):
            args += ["--since", str(a["since"])[:40]]
        return run(args)
    if name == "recent_errors":
        args = ["journalctl", "-p", "err", "-n", str(lines_arg(a.get("lines"), 60)), "--no-pager"]
        if a.get("since"):
            args += ["--since", str(a["since"])[:40]]
        return run(args)
    if name == "list_containers":
        return run(["docker", "ps", "-a", "--format", "table {{.Names}}\t{{.State}}\t{{.Status}}\t{{.Image}}\t{{.Ports}}"])
    if name == "container_logs":
        return run(["docker", "logs", "--tail", str(lines_arg(a.get("lines"))), "--", valid_name(a["name"])])
    if name == "container_details":
        fmt = "status={{.State.Status}} exit_code={{.State.ExitCode}} oom_killed={{.State.OOMKilled}} restarts={{.RestartCount}} error={{.State.Error}} finished={{.State.FinishedAt}} health={{if .State.Health}}{{.State.Health.Status}}{{else}}none{{end}} restart_policy={{.HostConfig.RestartPolicy.Name}} memory_limit={{.HostConfig.Memory}} image={{.Config.Image}}"
        return run(["docker", "inspect", "--format", fmt, "--", valid_name(a["name"])])
    if name == "disk_usage":
        path = a.get("path") or "/"
        if not path.startswith("/"):
            return "give an absolute path, like /var"
        df = run(["df", "-hT", "-x", "tmpfs", "-x", "devtmpfs", "-x", "squashfs", "-x", "overlay"])
        du = run(f"du -xh --max-depth=1 -- {shlex.quote(path)} 2>/dev/null | sort -h | tail -20", shell=True, timeout=90)
        return f"{df}\n\nbiggest in {path}:\n{du}"
    if name == "top_processes":
        key = "-%mem" if a.get("sort") == "memory" else "-%cpu"
        return run(f"ps -eo pid,user,%cpu,%mem,rss,etime,comm --sort={key} | head -16", shell=True)
    if name == "listening_ports":
        ports = run(["ss", "-tulpn"]) if have("ss") else run(["netstat", "-tulpn"])
        fw = run(["ufw", "status", "verbose"]) if have("ufw") else "ufw is not installed"
        return f"{ports}\n\nfirewall:\n{fw}"
    if name == "certificates":
        return run(["certbot", "certificates"], timeout=90)
    if name == "available_updates":
        if have("apt"):
            out = run("apt list --upgradable 2>/dev/null | tail -n +2 | head -100", shell=True)
        elif have("dnf"):
            out = run("dnf -q check-update 2>/dev/null | head -100; true", shell=True, timeout=120)
        else:
            out = "no apt or dnf on this server"
        reboot = "\nreboot required: yes" if os.path.exists("/var/run/reboot-required") else ""
        return out + reboot
    if name == "read_file":
        path = a.get("path", "")
        if not path.startswith("/"):
            return "give an absolute path"
        if secret_path(path):
            return "refused: that file can hold secrets (keys, passwords or this agent's config), so it is never read"
        if not os.path.isfile(path):
            return f"{path} is not a file"
        return run(["tail", "-n", str(lines_arg(a.get("lines"), 200)), "--", path])
    return f"unknown tool {name}"


def describe_action(name, a):
    """The action as the user sees it in the approval message."""
    if name == "service_action":
        return f"systemctl {a.get('action')} {a.get('name')}"
    if name == "container_action":
        return f"docker {a.get('action')} {a.get('name')}"
    return a.get("command", "")


def run_action_tool(name, a):
    if name == "service_action":
        if a.get("action") not in ("start", "stop", "restart", "reload"):
            return "unknown action"
        return run(["systemctl", a["action"], "--", valid_name(a["name"])], timeout=120)
    if name == "container_action":
        if a.get("action") not in ("start", "stop", "restart"):
            return "unknown action"
        return run(["docker", a["action"], "--", valid_name(a["name"])], timeout=120)
    if name == "run_command":
        return run(["sh", "-c", str(a.get("command", ""))], timeout=300)
    return f"unknown tool {name}"


SYSTEM_PROMPT = """You are Orbital's assistant for the Linux server "{server}". The person chatting with you in Telegram owns it; they may be new to servers.

Answer their questions by looking at the server with your tools; don't guess what you can check. Keep replies short and plain (it's a phone chat): say what you found and what it means, then what to do. Use Telegram-friendly plain text, no tables or headings.

Tools that only look run at once. service_action, container_action and run_command change the server: they are shown to the person, who approves or rejects each one. Only propose a change that clearly helps with what they asked, give the reason in one short sentence, and prefer the narrowest action (restart one service rather than reboot). If they reject it, accept that and suggest what else they can do. Never try to read secrets (keys, passwords, tokens), and never print one if a tool output happens to contain it."""


# ---------------------------------------------------------------- providers


class Claude:
    """Claude through the official Anthropic SDK (manual tool loop: approvals arrive later)."""

    def __init__(self, key, model):
        import anthropic

        self.anthropic = anthropic
        self.client = anthropic.Anthropic(api_key=key)
        self.model = model or CLAUDE_MODEL
        self.tools = [{"name": t["name"], "description": t["description"], "input_schema": t["schema"]} for t in tool_schemas()]

    def user(self, text):
        return {"role": "user", "content": text}

    def step(self, system, messages):
        """One model turn. Returns (assistant message to append, [(id, name, input)], text, stop)."""
        try:
            r = self.client.beta.messages.create(
                model=self.model,
                max_tokens=16000,
                system=system,
                tools=self.tools,
                messages=messages,
                output_config={"effort": "medium"},
                # If Claude declines, the same request is retried on a fallback model.
                betas=["server-side-fallback-2026-07-01"],
                fallbacks="default",
            )
        except self.anthropic.AuthenticationError:
            raise ProviderError("the Claude API key was refused; set a new one in Orbital")
        except self.anthropic.RateLimitError:
            raise ProviderError("Claude is rate-limiting this key right now; try again in a minute")
        except self.anthropic.APIStatusError as e:
            raise ProviderError(f"Claude API error {e.status_code}: {e.message}")
        except self.anthropic.APIConnectionError:
            raise ProviderError("couldn't reach the Claude API from this server")
        calls = [(b.id, b.name, b.input) for b in r.content if b.type == "tool_use"]
        text = "\n".join(b.text for b in r.content if b.type == "text").strip()
        if r.stop_reason == "refusal":
            text = text or "I can't help with that one."
        # The whole content goes back unchanged on the next request.
        return {"role": "assistant", "content": r.content}, calls, text, r.stop_reason

    def results(self, results):
        return [
            {
                "role": "user",
                "content": [{"type": "tool_result", "tool_use_id": i, "content": out, **({"is_error": True} if err else {})} for i, out, err in results],
            }
        ]


# Services that speak OpenAI's API, function calls included: (address, default model, name).
COMPATIBLE = {
    "deepseek": ("https://api.deepseek.com/v1", "deepseek-chat", "DeepSeek"),
    "grok": ("https://api.x.ai/v1", "grok-4", "Grok"),
    "mistral": ("https://api.mistral.ai/v1", "mistral-large-latest", "Mistral"),
    "gemini": ("https://generativelanguage.googleapis.com/v1beta/openai", "gemini-2.5-flash", "Gemini"),
    "openrouter": ("https://openrouter.ai/api/v1", "openai/gpt-5", "OpenRouter"),
}


class ChatGPT:
    """ChatGPT, or a compatible service, through the official OpenAI SDK
    (Chat Completions with function calling)."""

    def __init__(self, key, model, provider="openai"):
        import openai

        base, default, name = COMPATIBLE.get(provider, (None, "gpt-5", "OpenAI"))
        self.openai = openai
        self.name = name
        self.client = openai.OpenAI(api_key=key, base_url=base)
        self.model = model or default
        self.tools = [{"type": "function", "function": {"name": t["name"], "description": t["description"], "parameters": t["schema"]}} for t in tool_schemas()]

    def user(self, text):
        return {"role": "user", "content": text}

    def step(self, system, messages):
        try:
            r = self.client.chat.completions.create(model=self.model, messages=[{"role": "system", "content": system}, *messages], tools=self.tools)
        except self.openai.AuthenticationError:
            raise ProviderError(f"the {self.name} API key was refused; set a new one in Orbital")
        except self.openai.RateLimitError:
            raise ProviderError(f"{self.name} is rate-limiting this key (or it has no credit left)")
        except self.openai.APIStatusError as e:
            raise ProviderError(f"{self.name} API error {e.status_code}: {e.message}")
        except self.openai.APIConnectionError:
            raise ProviderError(f"couldn't reach the {self.name} API from this server")
        m = r.choices[0].message
        calls = []
        for c in m.tool_calls or []:
            try:
                args = json.loads(c.function.arguments or "{}")
            except ValueError:
                args = {}
            calls.append((c.id, c.function.name, args))
        msg = {"role": "assistant", "content": m.content or ""}
        if m.tool_calls:
            msg["tool_calls"] = [{"id": c.id, "type": "function", "function": {"name": c.function.name, "arguments": c.function.arguments}} for c in m.tool_calls]
        return msg, calls, (m.content or "").strip(), "tool_use" if calls else "end_turn"

    def results(self, results):
        return [{"role": "tool", "tool_call_id": i, "content": out} for i, out, _ in results]


class ProviderError(Exception):
    pass


def make_provider(cfg):
    provider = cfg.get("provider")
    if provider == "none":
        return None
    if provider == "openai" or provider in COMPATIBLE:
        return ChatGPT(cfg["api_key"], cfg.get("model"), provider)
    return Claude(cfg["api_key"], cfg.get("model"))


# -------------------------------------------------------------------- menu
# Buttons that look after the server without any AI. A tap rewrites the same
# message (editMessageText), so lists, pages and details don't pile up in the chat.

PAGE = 8
CONFIRM_TTL = 120
# Stopping these from a phone can leave no way back in (or no bot).
KEEP_RUNNING = re.compile(r"^(ssh|sshd|dbus|networking|systemd-networkd|systemd-logind|NetworkManager|orbital-agent)(\.service|\.socket)?$")


def token(name):
    """A short, stable stand-in for a name: Telegram allows 64 bytes in a button."""
    return hashlib.sha1(name.encode()).hexdigest()[:10]


def button(text, data):
    return {"text": text, "callback_data": data}


def lines_of(args, timeout=30):
    try:
        p = subprocess.run(args, capture_output=True, text=True, timeout=timeout)
    except (OSError, subprocess.TimeoutExpired):
        return []
    return [l for l in p.stdout.splitlines() if l.strip()]


def services():
    """[(unit, active state)] of every service, failed ones first."""
    out = []
    for line in lines_of(["systemctl", "list-units", "--type=service", "--all", "--no-legend", "--plain", "--no-pager"]):
        f = line.split()
        if len(f) >= 4 and f[1] != "not-found" and NAME_RE.match(f[0]):
            out.append((f[0], f[2]))
    return sorted(out, key=lambda s: (s[1] != "failed", s[1] != "active", s[0].lower()))


def containers():
    out = []
    for line in lines_of(["docker", "ps", "-a", "--format", "{{json .}}"]):
        try:
            c = json.loads(line)
            out.append({"name": c["Names"].split(",")[0], "image": c.get("Image", ""), "state": c.get("State", ""), "status": c.get("Status", "")})
        except (ValueError, KeyError):
            pass
    return sorted(out, key=lambda c: (c["state"] == "running", c["name"]))


def images():
    out = []
    for line in lines_of(["docker", "images", "--format", "{{json .}}"]):
        try:
            i = json.loads(line)
            tagged = i["Repository"] != "<none>" and i["Tag"] != "<none>"
            ref = i["Repository"] + ":" + i["Tag"] if tagged else i["ID"]
            out.append({"name": ref, "size": i.get("Size", ""), "age": i.get("CreatedSince", ""), "tagged": tagged})
        except (ValueError, KeyError):
            pass
    return out


COMMANDS = [
    {"command": "menu", "description": "Buttons: services, containers, restart"},
    {"command": "status", "description": "Quick check"},
    {"command": "help", "description": "What I can do"},
]


def paged(items, page, prefix, label):
    """The buttons of one page: one per item, then the page turner."""
    pages = max(1, (len(items) + PAGE - 1) // PAGE)
    page = max(0, min(page, pages - 1))
    rows = [[button(*label(i))] for i in items[page * PAGE : (page + 1) * PAGE]]
    if pages > 1:
        rows.append([button("‹", f"{prefix}:{(page - 1) % pages}"), button(f"{page + 1}/{pages}", f"{prefix}:{page}"), button("›", f"{prefix}:{(page + 1) % pages}")])
    return rows


DOTS = {"active": "🟢", "failed": "🔴", "running": "🟢", "exited": "⚪", "paused": "🟡", "restarting": "🔴"}


def short_logs(args, limit=3000):
    """The newest log lines that fit in one message."""
    try:
        p = subprocess.run(args, capture_output=True, text=True, timeout=30, errors="replace")
    except (OSError, subprocess.TimeoutExpired):
        return "Couldn't read the logs."
    lines = [l[:160] for l in (p.stdout + p.stderr).splitlines()]
    kept, size = [], 0
    for line in reversed(lines):
        size += len(line) + 1
        if size > limit:
            break
        kept.append(line)
    return "\n".join(reversed(kept)) or "No log lines."


class Menu:
    """Each screen is (text, buttons). `handle` maps a tapped button to the next screen."""

    def __init__(self, server):
        self.server = server

    def home(self):
        load = os.getloadavg()[0]
        mem = dict(l.split(":", 1) for l in open("/proc/meminfo").read().splitlines()) if os.path.exists("/proc/meminfo") else {}
        total = int(mem.get("MemTotal", "0 kB").split()[0] or 0)
        free = int(mem.get("MemAvailable", "0 kB").split()[0] or 0)
        disk = shutil.disk_usage("/")
        text = f"🖥 {self.server}\nLoad {load:.2f} · Memory {100 * (total - free) // total if total else 0}% · Disk {100 * disk.used // disk.total}%"
        rows = [[button("Services", "m:s:0")]]
        if have("docker"):
            rows.append([button("Containers", "m:c:0"), button("Images", "m:i:0")])
        rows.append([button("↻ Refresh", "m:home"), button("Restart server", "ask:reboot:")])
        return text, rows

    def service_list(self, page):
        items = services()
        failed = sum(1 for _, s in items if s == "failed")
        rows = paged(items, page, "m:s", lambda s: (f"{DOTS.get(s[1], '⚪')} {s[0].replace('.service', '')}", f"m:sv:{token(s[0])}"))
        rows.append([button("« Menu", "m:home")])
        return f"Services: {len(items)}" + (f", {failed} failed" if failed else ""), rows

    def find(self, kind, t):
        names = {"sv": lambda: [s[0] for s in services()], "ct": lambda: [c["name"] for c in containers()], "im": lambda: [i["name"] for i in images()]}[kind]()
        return next((n for n in names if token(n) == t), None)

    def service(self, name, note=""):
        info = dict(l.split("=", 1) for l in lines_of(["systemctl", "show", "-p", "ActiveState,SubState,ActiveEnterTimestamp", "--", name]) if "=" in l)
        state = info.get("ActiveState", "?")
        since = info.get("ActiveEnterTimestamp", "")
        text = f"{note}{DOTS.get(state, '⚪')} {name}\n{state} ({info.get('SubState', '?')})" + (f" since {since}" if since and state == "active" else "")
        t = token(name)
        acts = [button("Restart", f"ask:sv.restart:{t}"), button("Stop", f"ask:sv.stop:{t}")] if state == "active" else [button("Start", f"do:sv.start:{t}")]
        return text, [acts, [button("Logs", f"m:svl:{t}"), button("↻", f"m:sv:{t}")], [button("« Services", "m:s:0")]]

    def container_list(self, page):
        items = containers()
        up = sum(1 for c in items if c["state"] == "running")
        rows = paged(items, page, "m:c", lambda c: (f"{DOTS.get(c['state'], '⚪')} {c['name']}", f"m:ct:{token(c['name'])}"))
        rows.append([button("« Menu", "m:home")])
        return f"Containers: {len(items)}, {up} running" if items else "No containers.", rows

    def container(self, name, note=""):
        c = next((c for c in containers() if c["name"] == name), None)
        if not c:
            return f"{note}{name} is gone.", [[button("« Containers", "m:c:0")]]
        t = token(name)
        text = f"{note}{DOTS.get(c['state'], '⚪')} {name}\n{c['status']}\n{c['image']}"
        acts = [button("Restart", f"ask:ct.restart:{t}"), button("Stop", f"ask:ct.stop:{t}")] if c["state"] == "running" else [button("Start", f"do:ct.start:{t}")]
        return text, [acts, [button("Logs", f"m:ctl:{t}"), button("↻", f"m:ct:{t}"), button("Remove", f"ask:ct.rm:{t}")], [button("« Containers", "m:c:0")]]

    def image_list(self, page):
        items = images()
        rows = paged(items, page, "m:i", lambda i: (f"{i['name'][-40:]} · {i['size']}", f"m:im:{token(i['name'])}"))
        rows.append([button("« Menu", "m:home")])
        return f"Images: {len(items)}" if items else "No images.", rows

    def image(self, name, note=""):
        i = next((i for i in images() if i["name"] == name), None)
        if not i:
            return f"{note}{name} is gone.", [[button("« Images", "m:i:0")]]
        t = token(name)
        acts = ([button("Pull newer", f"do:im.pull:{t}")] if i["tagged"] else []) + [button("Remove", f"ask:im.rm:{t}")]
        return f"{note}📦 {name}\n{i['size']} · made {i['age']}", [acts, [button("« Images", "m:i:0")]]

    def screen(self, data):
        """The screen a navigation button leads to."""
        parts = data.split(":")
        kind, arg = parts[1], parts[2] if len(parts) > 2 else ""
        if kind == "home":
            return self.home()
        if kind in ("s", "c", "i"):
            page = int(arg) if arg.isdigit() else 0
            return {"s": self.service_list, "c": self.container_list, "i": self.image_list}[kind](page)
        logs = kind in ("svl", "ctl")
        kind = kind[:2]
        name = self.find(kind, arg)
        if not name:
            return "That's no longer there.", [[button("« Menu", "m:home")]]
        if logs:
            args = ["journalctl", "-u", name, "-n", "40", "--no-pager", "-o", "cat"] if kind == "sv" else ["docker", "logs", "--tail", "40", "--", name]
            return f"📄 {name}\n\n{short_logs(args)}", [[button("↻ Refresh", data), button("« Back", f"m:{kind}:{arg}")]]
        return {"sv": self.service, "ct": self.container, "im": self.image}[kind](name)

    def confirm(self, what, t, now):
        """Ask before anything that interrupts or removes."""
        if what == "reboot":
            return f"Restart {self.server}?\nEverything on it goes offline for a few minutes.", [[button("Yes, restart", f"do:reboot::{int(now)}"), button("Cancel", "m:home")]]
        kind, verb = what.split(".")
        name = self.find(kind, t)
        if not name:
            return "That's no longer there.", [[button("« Menu", "m:home")]]
        if kind == "sv" and verb == "stop" and KEEP_RUNNING.match(name):
            return self.service(name, "⛔ Not from here: stopping it could lock you out.\n\n")
        word = {"rm": "Remove", "stop": "Stop", "restart": "Restart"}[verb]
        extra = "\nIts volumes are kept." if what == "ct.rm" else ""
        return f"{word} {name}?{extra}", [[button(f"Yes, {word.lower()}", f"do:{what}:{t}:{int(now)}"), button("Cancel", f"m:{kind}:{t}")]]

    def act(self, data, now, execute):
        """Do what a `do:` button says. `execute(args, timeout)` returns (ok, output)."""
        parts = data.split(":")
        what, t = parts[1], parts[2] if len(parts) > 2 else ""
        stamp = parts[3] if len(parts) > 3 else ""
        # Starting and pulling need no question; the rest only right after one.
        if what not in ("sv.start", "ct.start", "im.pull") and not (stamp.isdigit() and 0 <= now - int(stamp) <= CONFIRM_TTL):
            return "That question is too old. Nothing was done.", [[button("« Menu", "m:home")]], None
        if what == "reboot":
            ok, out = execute(["shutdown", "-r", "+1"], 30)
            text = f"🔄 {self.server} restarts in 1 minute." if ok else f"Couldn't restart: {out[:300]}"
            return text, [[button("Cancel the restart", "do:noreboot::%d" % now)]] if ok else [[button("« Menu", "m:home")]], "restart the server"
        if what == "noreboot":
            ok, out = execute(["shutdown", "-c"], 30)
            return "Restart cancelled." if ok else f"Couldn't cancel: {out[:300]}", [[button("« Menu", "m:home")]], "cancel the restart"
        kind, verb = what.split(".")
        name = self.find(kind, t)
        if not name or (kind == "sv" and verb == "stop" and KEEP_RUNNING.match(name)):
            return "Nothing was done.", [[button("« Menu", "m:home")]], None
        args = {
            "sv": ["systemctl", verb, "--", name],
            "ct": ["docker", "rm", "-f", "--", name] if verb == "rm" else ["docker", verb, "--", name],
            "im": ["docker", "rmi", "--", name] if verb == "rm" else ["docker", "pull", "--", name],
        }[kind]
        ok, out = execute(args, 600)
        note = "✅ Done\n\n" if ok else f"❌ {out.strip().splitlines()[-1][:300] if out.strip() else 'failed'}\n\n"
        screen = {"sv": self.service, "ct": self.container, "im": self.image}[kind]
        text, rows = screen(name, note)
        return text, rows, f"{' '.join(args[:-2])} {name}"


def execute(args, timeout):
    try:
        p = subprocess.run(args, capture_output=True, text=True, timeout=timeout, errors="replace")
    except (OSError, subprocess.TimeoutExpired) as e:
        return False, str(e)
    return p.returncode == 0, p.stderr or p.stdout


# ----------------------------------------------------------------- telegram


# Telegram over IPv4 only once IPv6 has stalled (servers with IPv6, like
# Hetzner's, sometimes can't keep a connection to Telegram over it).
_getaddrinfo = socket.getaddrinfo
IPV4_ONLY = set()


def _getaddrinfo_v4_first(host, *args, **kwargs):
    res = _getaddrinfo(host, *args, **kwargs)
    if host in IPV4_ONLY:
        return [r for r in res if r[0] == socket.AF_INET] or res
    return res


socket.getaddrinfo = _getaddrinfo_v4_first


def classify(error):
    """(kind, plain words) for a failed Telegram call."""
    text = str(error)
    reason = getattr(error, "reason", None)
    if isinstance(error, (socket.timeout, TimeoutError)) or isinstance(reason, (socket.timeout, TimeoutError)) or "timed out" in text:
        return "timeout", "Telegram didn't answer in time (the network between this server and Telegram stalled)"
    if isinstance(reason, socket.gaierror) or "Name or service not known" in text or "Temporary failure in name resolution" in text:
        return "dns", "this server couldn't look up api.telegram.org (its DNS isn't answering)"
    if "Conflict" in text:
        return "conflict", "another program is reading this bot's messages: the same bot token is used somewhere else (stop the other one, or make a new bot)"
    if "Unauthorized" in text:
        return "token", "Telegram no longer accepts the bot token (it was revoked or regenerated in @BotFather): set it again with Change bot or AI key"
    if "SSL" in text or "CERTIFICATE" in text:
        return "tls", f"the secure connection to Telegram failed ({text})"
    return "network", f"this server couldn't connect to Telegram ({text})"


REFUSALS = ("blocked by the user", "user is deactivated", "chat not found", "bot can't initiate", "Unauthorized")


def refused(error):
    """Telegram won't deliver to the owner whatever we retry."""
    return any(r in str(error) for r in REFUSALS)


def owner_blocked():
    return load_json(BLOCKED, None)


def mark_blocked(error):
    if not owner_blocked():
        why = str(error).split(": ", 1)[-1]
        save_json(BLOCKED, {"since": int(time.time()), "why": why})
        log("owner_blocked", error=why)


def clear_blocked():
    if os.path.exists(BLOCKED):
        try:
            os.unlink(BLOCKED)
        except OSError:
            pass
        log("owner_back")


class Outage:
    """Telegram's long poll fails now and then: a stalled connection times out
    and the next poll works. Network trouble is reported only when it lasts
    (REPORT_AFTER seconds without a working poll); a revoked token or a second
    program using the bot is reported at once. One more line when it's back."""

    REPORT_AFTER = 300
    AT_ONCE = ("conflict", "token")

    def __init__(self):
        self.fails, self.since, self.reported, self.timeouts = 0, None, False, 0

    def failed(self, error, now, host="api.telegram.org"):
        """Returns (event to log or None, seconds to wait before the next try)."""
        kind, words = classify(error)
        self.fails += 1
        self.since = self.since or now
        if kind == "timeout":
            self.timeouts += 1
            if self.timeouts >= 2:
                IPV4_ONLY.add(host)
        event = None
        if not self.reported and (kind in self.AT_ONCE or now - self.since >= self.REPORT_AFTER):
            self.reported = True
            event = {"event": "telegram_down", "kind": kind, "error": words, "minutes": round((now - self.since) / 60)}
        wait = 60 if kind in self.AT_ONCE else min(30, 2 ** (self.fails - 1))
        return event, wait

    def ok(self, now):
        event = None
        if self.reported:
            event = {"event": "telegram_back", "minutes": max(1, round((now - self.since) / 60))}
        self.fails, self.since, self.reported, self.timeouts = 0, None, False, 0
        return event


class Telegram:
    def __init__(self, token):
        self.base = f"https://api.telegram.org/bot{token}/"

    def call(self, method, http_timeout=30, **params):
        """Call a Bot API method. `http_timeout` is how long to wait for the reply;
        it has its own name because Telegram's methods have parameters called
        `timeout` too (getUpdates' long-poll time), which go in `params`."""
        data = json.dumps(params).encode()
        req = urllib.request.Request(self.base + method, data=data, headers={"Content-Type": "application/json"})
        try:
            with urllib.request.urlopen(req, timeout=http_timeout) as r:
                body = json.loads(r.read())
        except urllib.error.HTTPError as e:
            body = json.loads(e.read() or b"{}")
        if not body.get("ok"):
            raise RuntimeError(f"telegram {method}: {body.get('description', 'failed')}")
        return body["result"]

    def send(self, chat, text, buttons=None):
        """Send text, split to Telegram's 4096-character limit. Returns the last message id."""
        text = text or "…"
        parts = [text[i : i + 4000] for i in range(0, len(text), 4000)]
        last = None
        for n, part in enumerate(parts):
            extra = {}
            if buttons and n == len(parts) - 1:
                extra["reply_markup"] = {"inline_keyboard": buttons}
            last = self.call("sendMessage", chat_id=chat, text=part, disable_web_page_preview=True, **extra)["message_id"]
        return last

    def screen(self, chat, text, rows, mid=None):
        """Show a menu screen: in place of message `mid` when given."""
        markup = {"inline_keyboard": rows}
        if mid is None:
            return self.call("sendMessage", chat_id=chat, text=text[:4000], disable_web_page_preview=True, reply_markup=markup)["message_id"]
        try:
            self.call("editMessageText", chat_id=chat, message_id=mid, text=text[:4000], disable_web_page_preview=True, reply_markup=markup)
        except RuntimeError as e:
            if "not modified" not in str(e):  # Refresh with nothing new
                raise
        return mid

    def typing(self, chat):
        try:
            self.call("sendChatAction", http_timeout=10, chat_id=chat, action="typing")
        except Exception:
            pass


# -------------------------------------------------------------------- agent


class Conversation:
    def __init__(self):
        self.messages = []
        self.last = time.time()
        # Waiting for approvals: the assistant turn, results so far, and the approvals still open.
        self.waiting = None


class Agent:
    def __init__(self):
        self.cfg = {}
        self.cfg_mtime = 0
        self.state = load_json(STATE, {})
        self.tg = None
        self.commands_for = None
        self.provider = None
        self.conv = Conversation()
        self.approvals = {}  # id -> (tool_id, name, input, message_id, created)
        self.lock = threading.Lock()
        self.alerted = set(self.state.get("alerted", []))
        self.server = socket.gethostname()

    # -- config and state

    def reload_config(self):
        try:
            m = os.stat(CONFIG).st_mtime
        except OSError:
            return
        if m == self.cfg_mtime:
            return
        before = (self.cfg.get("provider"), self.cfg.get("model"))
        self.cfg = load_json(CONFIG, {})
        self.cfg_mtime = m
        if before != (self.cfg.get("provider"), self.cfg.get("model")):
            # Another model or provider: the next question starts a fresh conversation.
            self.conv = Conversation()
        self.tg = Telegram(self.cfg["telegram_token"])
        self.server = self.cfg.get("server_name") or socket.gethostname()
        try:
            self.provider = make_provider(self.cfg)
        except ImportError as e:
            self.provider = None
            log("error", error=f"AI library missing: {e}")
        log("config", provider=self.cfg.get("provider"), model=self.cfg.get("model"))

    def save_state(self):
        self.state["alerted"] = sorted(self.alerted)
        self.state["version"] = VERSION
        save_json(STATE, self.state)

    def owner(self):
        return self.state.get("owner_id")

    # -- pairing

    def pair(self, msg, code):
        user = msg.get("from", {})
        want = self.cfg.get("pair_code")
        if not want or time.time() > float(self.cfg.get("pair_expires", 0)):
            self.tg.send(msg["chat"]["id"], "There is no pairing code waiting. Make a new one in Orbital (AI agent tab), then send /start CODE.")
            return
        tries = self.state.get("pair_tries", 0)
        if tries >= PAIR_ATTEMPTS:
            self.tg.send(msg["chat"]["id"], "Too many wrong codes. Make a new one in Orbital.")
            return
        if code.strip().upper() != want.upper():
            self.state["pair_tries"] = tries + 1
            self.save_state()
            log("pair_failed", user_id=user.get("id"))
            self.tg.send(msg["chat"]["id"], "That code doesn't match.")
            return
        self.state.update(owner_id=user["id"], owner_name=user.get("username") or user.get("first_name") or str(user["id"]), paired_at=int(time.time()), pair_tries=0, paired_code=want)
        self.save_state()
        log("paired", user_id=user["id"], name=self.state["owner_name"])
        self.tg.send(
            msg["chat"]["id"],
            f"Paired with {self.server}. " + self.hello(),
        )
        self.show_menu(msg["chat"]["id"])

    def register_commands(self):
        """Telegram's command list and Menu button. Once per bot, on every start:
        a bot paired before the list existed would otherwise never get it."""
        token = self.cfg.get("telegram_token")
        if self.commands_for == token:
            return
        try:
            self.tg.call("setMyCommands", commands=COMMANDS)
            self.commands_for = token
        except Exception as e:
            log("error", error=f"command list: {e}")

    def hello(self):
        if self.cfg.get("provider") == "none":
            return "Use the buttons, or send /menu any time."
        return "Send /menu for buttons, or ask in plain words, for example: why is the site slow? I only change things after you approve."

    def show_menu(self, chat):
        self.tg.screen(chat, *Menu(self.server).home())

    # -- messages

    def handle_update(self, u):
        if "callback_query" in u:
            return self.handle_callback(u["callback_query"])
        msg = u.get("message") or {}
        text = (msg.get("text") or "").strip()
        user = msg.get("from", {}).get("id")
        chat = msg.get("chat", {})
        if not text or chat.get("type") != "private":
            return
        if text.startswith("/start"):
            if self.owner() and user != self.owner():
                return  # already paired with someone else: stay silent
            code = text[len("/start") :].strip()
            if self.owner() == user and not code:
                clear_blocked()  # Restart after unblocking sends /start
                self.show_menu(chat["id"])
                return
            return self.pair(msg, code)
        if user != self.owner():
            return  # strangers get no answer at all
        clear_blocked()  # the owner wrote: they can be messaged again
        if text == "/menu":
            self.show_menu(chat["id"])
            return
        if text == "/new":
            self.conv = Conversation()
            self.tg.send(chat["id"], "Started a fresh conversation.")
            return
        if text == "/status":
            self.tg.send(chat["id"], run_read_tool("server_overview", {}))
            return
        if text == "/help":
            self.tg.send(chat["id"], self.hello() + " /status is a quick check" + ("" if self.cfg.get("provider") == "none" else ", /new forgets the conversation") + ".")
            return
        self.ask(chat["id"], text)

    def ask(self, chat, text):
        if self.cfg.get("provider") == "none":
            self.show_menu(chat)
            return
        if not self.provider:
            self.tg.send(chat, "The AI library isn't installed on the server. Update the agent from Orbital.")
            return
        c = self.conv
        if c.waiting:
            self.tg.send(chat, "I'm waiting for you to approve or reject the change above first.")
            return
        if time.time() - c.last > IDLE_RESET_SECONDS or len(c.messages) > MAX_HISTORY_MESSAGES:
            c = self.conv = Conversation()
        c.last = time.time()
        c.messages.append(self.provider.user(text))
        log("question", chars=len(text))
        self.loop(chat)

    def loop(self, chat):
        """Run model turns until it answers, or stops to wait for approvals."""
        c = self.conv
        system = SYSTEM_PROMPT.format(server=self.server)
        for _ in range(20):
            self.tg.typing(chat)
            try:
                assistant, calls, text, stop = self.provider.step(system, c.messages)
            except ProviderError as e:
                log("error", error=str(e))
                # Half a tool exchange can't be sent again, so the conversation starts over.
                self.conv = Conversation()
                self.tg.send(chat, f"⚠️ {e}\nAsk again when it's fixed.")
                return
            c.messages.append(assistant)
            if text and calls:
                self.tg.send(chat, text)
            if not calls:
                self.tg.send(chat, text or "(no answer)")
                return
            results, pending = [], []
            for tid, name, args in calls:
                if name in ACTION_TOOLS:
                    pending.append((tid, name, args))
                    continue
                log("tool", tool=name)
                try:
                    results.append((tid, run_read_tool(name, args or {}), False))
                except (ValueError, KeyError) as e:
                    results.append((tid, f"error: {e}", True))
            if pending:
                c.waiting = {"results": results, "open": {}}
                for tid, name, args in pending:
                    aid = uuid.uuid4().hex[:12]
                    what = describe_action(name, args or {})
                    mid = self.tg.send(
                        chat,
                        f"Approve this change?\n\n{what}\n\nWhy: {(args or {}).get('reason', '')}",
                        buttons=[[{"text": "✅ Approve", "callback_data": f"ok:{aid}"}, {"text": "❌ Reject", "callback_data": f"no:{aid}"}]],
                    )
                    self.approvals[aid] = (tid, name, args or {}, mid, time.time())
                    c.waiting["open"][aid] = tid
                    log("approval_asked", tool=name, action=what)
                return
            c.messages.extend(self.provider.results(results))
        self.tg.send(chat, "That took too many steps; ask me again more specifically.")

    def handle_callback(self, q):
        user = q.get("from", {}).get("id")
        data = q.get("data", "")
        try:
            self.tg.call("answerCallbackQuery", callback_query_id=q["id"])
        except Exception:
            pass
        if user != self.owner() or ":" not in data:
            return
        if data.split(":", 1)[0] in ("m", "ask", "do"):
            return self.menu_tap(q["message"]["chat"]["id"], q["message"]["message_id"], data)
        verdict, aid = data.split(":", 1)
        item = self.approvals.pop(aid, None)
        chat = q["message"]["chat"]["id"]
        c = self.conv
        if not item or not c.waiting or aid not in c.waiting["open"]:
            self.tg.send(chat, "That request is no longer open.")
            return
        tid, name, args, mid, created = item
        what = describe_action(name, args)
        if time.time() - created > APPROVAL_TTL:
            verdict = "expired"
        if verdict == "ok":
            log("approved", tool=name, action=what)
            self.edit(chat, mid, f"✅ Approved: {what}\nRunning…")
            try:
                out = run_action_tool(name, args)
                err = False
            except ValueError as e:
                out, err = f"error: {e}", True
            log("action_done", tool=name, action=what)
            self.edit(chat, mid, f"✅ Done: {what}")
            c.waiting["results"].append((tid, out, err))
        else:
            word = "Rejected" if verdict == "no" else "Expired (not approved in time)"
            log("rejected" if verdict == "no" else "expired", tool=name, action=what)
            self.edit(chat, mid, f"❌ {word}: {what}")
            c.waiting["results"].append((tid, "The user did not approve this; it was not run.", True))
        del c.waiting["open"][aid]
        if not c.waiting["open"]:
            results = c.waiting["results"]
            c.waiting = None
            c.messages.extend(self.provider.results(results))
            self.loop(chat)

    def menu_tap(self, chat, mid, data):
        menu = Menu(self.server)
        kind, rest = data.split(":", 1)
        if kind == "m":
            text, rows = menu.screen(data)
        elif kind == "ask":
            what, _, t = rest.partition(":")
            text, rows = menu.confirm(what, t, time.time())
        else:
            if not rest.startswith("noreboot"):
                self.tg.screen(chat, "Working…", [], mid)
            text, rows, done = menu.act(data, int(time.time()), execute)
            if done:
                log("menu_action", action=done)
        self.tg.screen(chat, text, rows, mid)

    def edit(self, chat, mid, text):
        try:
            self.tg.call("editMessageText", chat_id=chat, message_id=mid, text=text)
        except Exception:
            pass

    # -- alerts

    def check_alerts(self):
        """Message the owner once per new problem, and once when it's fixed."""
        if not self.owner() or not self.cfg.get("alerts", True) or owner_blocked():
            return
        now = set()
        texts = {}
        ai = self.cfg.get("provider") != "none"
        opens = {}  # key -> the menu screen that shows it
        failed = subprocess.run(["systemctl", "--failed", "--no-legend", "--plain"], capture_output=True, text=True).stdout.split("\n") if have("systemctl") else []
        for line in failed:
            if line.strip():
                unit = line.split()[0]
                key = f"service:{unit}"
                now.add(key)
                texts[key] = f"🔴 {unit} has failed on {self.server}." + (f" Ask me why (for example: why did {unit} fail?)." if ai else "")
                opens[key] = f"m:sv:{token(unit)}"
        df = subprocess.run(["df", "-P", "-x", "tmpfs", "-x", "devtmpfs", "-x", "squashfs", "-x", "overlay"], capture_output=True, text=True).stdout.split("\n")[1:]
        for line in df:
            f = line.split()
            if len(f) >= 6 and f[4].endswith("%") and int(f[4][:-1]) >= 90:
                key = f"disk:{f[5]}"
                now.add(key)
                texts[key] = f"🟠 Disk {f[5]} on {self.server} is {f[4]} full." + (" Ask me what uses the space." if ai else "")
        if have("docker"):
            ps = subprocess.run(["docker", "ps", "-a", "--filter", "status=restarting", "--format", "{{.Names}}"], capture_output=True, text=True).stdout.split()
            for name in ps:
                key = f"container:{name}"
                now.add(key)
                texts[key] = f"🔴 Container {name} on {self.server} keeps restarting." + (" Ask me why." if ai else "")
                opens[key] = f"m:ct:{token(name)}"
        before = set(self.alerted)
        try:
            # Each one is recorded as it goes, so a failure halfway doesn't send the first ones twice.
            for key in sorted(now - before):
                self.tg.send(self.owner(), texts[key], buttons=[[button("Open", opens[key])]] if key in opens else None)
                self.alerted.add(key)
                log("alert", key=key)
            for key in sorted(before - now):
                self.tg.send(self.owner(), f"🟢 Fixed on {self.server}: {key.split(':', 1)[1]} is back to normal.")
                self.alerted.discard(key)
                log("alert_cleared", key=key)
        except Exception as e:
            if not refused(e):
                raise
            mark_blocked(e)
        finally:
            if self.alerted != before:
                self.save_state()

    # -- daily summary

    def daily_summary(self):
        """A morning report at the time set in Orbital, from the server's own data (no AI, no cost)."""
        at = self.cfg.get("daily_report")
        if not at or not self.owner() or owner_blocked():
            return
        now = time.localtime()
        today = time.strftime("%Y-%m-%d", now)
        if time.strftime("%H:%M", now) < at or self.state.get("last_report") == today:
            return
        self.state["last_report"] = today
        self.save_state()
        problems = [k.replace(":", " ") for k in sorted(self.alerted)]
        head = f"☀️ Daily summary for {self.server}\n" + (("Needs attention: " + ", ".join(problems)) if problems else "Nothing needs attention.")
        try:
            self.tg.send(self.owner(), head + "\n\n" + summary_text())
        except Exception as e:
            if not refused(e):
                raise
            mark_blocked(e)
            return
        log("daily_summary")

    # -- main loop

    def run(self):
        os.makedirs(STATE_DIR, mode=0o700, exist_ok=True)
        self.reload_config()
        if not self.tg:
            sys.exit("no config at " + CONFIG)
        log("start", version=VERSION)
        offset = None
        outage = Outage()
        next_alert = time.time() + 30
        while True:
            self.reload_config()
            if time.time() >= next_alert:
                next_alert = time.time() + ALERT_EVERY
                try:
                    self.daily_summary()
                except Exception as e:
                    log("error", error=f"daily summary: {e}")
                try:
                    self.check_alerts()
                except Exception as e:
                    log("error", error=f"alerts: {e}")
            try:
                params = {"timeout": 25, "allowed_updates": ["message", "callback_query"]}
                if offset is not None:
                    params["offset"] = offset
                updates = self.tg.call("getUpdates", http_timeout=40, **params)
            except Exception as e:
                ev, wait = outage.failed(e, time.time())
                if ev:
                    log(ev.pop("event"), **ev)
                time.sleep(wait)
                continue
            back = outage.ok(time.time())
            if back:
                log(back.pop("event"), **back)
            self.register_commands()
            for u in updates:
                offset = u["update_id"] + 1
                try:
                    self.handle_update(u)
                except Exception as e:
                    log("error", error=f"{type(e).__name__}: {e}")


# ----------------------------------------------------------------- commands


SUMMARY = r"""
echo "uptime: $(uptime -p 2>/dev/null)"
echo "load: $(cut -d' ' -f1-3 /proc/loadavg) on $(nproc) cores"
free -h 2>/dev/null | awk '/^Mem:/ {print "memory: " $3 " used of " $2 ", " $7 " available"}'
df -h -x tmpfs -x devtmpfs -x squashfs -x overlay 2>/dev/null | awk 'NR>1 {print "disk " $6 ": " $5 " full, " $4 " free"}'
f=$(systemctl --failed --no-legend --plain 2>/dev/null | awk '{print $1}' | tr '\n' ' ')
echo "failed services: ${f:-none}"
[ -x /usr/lib/update-notifier/apt-check ] && echo "updates waiting (all;security): $(/usr/lib/update-notifier/apt-check 2>&1)"
[ -f /var/run/reboot-required ] && echo "a reboot is needed"
true
"""


def summary_text():
    return run(SUMMARY, shell=True)


def send_test():
    """Message the paired account, to prove the bot reaches it (no AI involved)."""
    cfg = load_json(CONFIG, {})
    st = load_json(STATE, {})
    if not st.get("owner_id"):
        print(json.dumps({"error": "not paired yet: make a pairing code and send it to the bot first"}))
        sys.exit(1)
    server = cfg.get("server_name") or socket.gethostname()
    try:
        Telegram(cfg["telegram_token"]).send(st["owner_id"], f"✅ Test from Orbital: the agent on {server} can reach you. Send /menu for buttons.")
    except Exception as e:
        if refused(e):
            mark_blocked(e)
        print(json.dumps({"error": str(e)}))
        sys.exit(1)
    clear_blocked()
    log("test_message")
    print(json.dumps({"ok": True, "to": st.get("owner_name")}))


def say():
    """Message the paired account with the text on stdin: Orbital's alerts (no AI involved)."""
    text = sys.stdin.read().strip()[:3500]
    if not text:
        print(json.dumps({"error": "nothing to send"}))
        sys.exit(1)
    cfg = load_json(CONFIG, {})
    st = load_json(STATE, {})
    if not st.get("owner_id"):
        print(json.dumps({"error": "the agent isn't paired with a Telegram account yet"}))
        sys.exit(1)
    if owner_blocked():
        print(json.dumps({"error": "the owner blocked the bot in Telegram, so nothing is sent until they unblock it"}))
        sys.exit(1)
    try:
        Telegram(cfg["telegram_token"]).send(st["owner_id"], text)
    except Exception as e:
        if refused(e):
            mark_blocked(e)
        print(json.dumps({"error": str(e)}))
        sys.exit(1)
    log("orbital_alert")
    print(json.dumps({"ok": True, "to": st.get("owner_name")}))


def status():
    """What Orbital shows: never the keys."""
    cfg = load_json(CONFIG, {})
    st = load_json(STATE, {})
    print(json.dumps({
        "version": VERSION,
        "provider": cfg.get("provider"),
        "model": cfg.get("model") or default_model(cfg.get("provider")),
        "bot": cfg.get("bot_username"),
        "alerts": cfg.get("alerts", True),
        "pairCodeActive": bool(cfg.get("pair_code")) and time.time() < float(cfg.get("pair_expires", 0)) and cfg.get("pair_code") != st.get("paired_code"),
        "owner": st.get("owner_name"),
        "ownerId": st.get("owner_id"),
        "pairedAt": st.get("paired_at"),
        "alerting": st.get("alerted", []),
        "dailyReport": cfg.get("daily_report"),
        "ownerBlocked": (owner_blocked() or {}).get("why"),
    }))


def set_pair_code():
    """Read a new pairing code from stdin (never the command line); unpairs the current owner."""
    code = sys.stdin.readline().strip()
    if not re.match(r"^[A-Z2-9]{6,12}$", code):
        sys.exit("bad code")
    cfg = load_json(CONFIG, {})
    cfg["pair_code"] = code
    cfg["pair_expires"] = time.time() + 15 * 60
    save_json(CONFIG, cfg)
    st = load_json(STATE, {})
    for k in ("owner_id", "owner_name", "paired_at", "paired_code"):
        st.pop(k, None)
    st["pair_tries"] = 0
    os.makedirs(STATE_DIR, mode=0o700, exist_ok=True)
    save_json(STATE, st)
    print("ok")


MODEL_RE = re.compile(r"^[A-Za-z0-9._:/-]{1,80}$")

# OpenAI lists every model (embeddings, audio, images); only chat models can run the agent.
NOT_CHAT = ("embedding", "audio", "realtime", "transcribe", "tts", "image", "dall-e", "whisper", "moderation", "search", "instruct", "codex")


def default_model(provider):
    if provider in COMPATIBLE:
        return COMPATIBLE[provider][1]
    return "gpt-5" if provider == "openai" else CLAUDE_MODEL


def chat_model(provider, model_id):
    if provider in COMPATIBLE:
        return not any(w in model_id for w in ("embed", "tts", "image", "moderation", "whisper", "ocr", "rerank"))
    if provider != "openai":
        return True
    is_chat = model_id.startswith(("gpt-", "chatgpt-")) or (model_id[:1] == "o" and model_id[1:2].isdigit())
    return is_chat and not any(w in model_id for w in NOT_CHAT)


def set_option():
    """Change a non-secret option: `set alerts on|off`, `set model <id>`. The
    running agent notices the changed config and uses it for the next message."""
    key, value = sys.argv[2], sys.argv[3]
    cfg = load_json(CONFIG, {})
    if key == "alerts":
        cfg["alerts"] = value == "on"
    elif key == "daily":
        if value == "off":
            cfg.pop("daily_report", None)
        elif re.match(r"^([01][0-9]|2[0-3]):[0-5][0-9]$", value):
            cfg["daily_report"] = value
        else:
            sys.exit("bad time")
    elif key == "model":
        if not MODEL_RE.match(value):
            sys.exit("bad model name")
        cfg["model"] = value
    else:
        sys.exit("unknown option")
    save_json(CONFIG, cfg)
    print("ok")


def list_models():
    """The models the configured key can use, newest first, as JSON: [{"id", "name"}]."""
    cfg = load_json(CONFIG, {})
    provider = cfg.get("provider")
    try:
        if provider == "openai" or provider in COMPATIBLE:
            import openai

            client = openai.OpenAI(api_key=cfg["api_key"], base_url=COMPATIBLE.get(provider, (None,))[0])
            items = sorted(client.models.list(), key=lambda m: getattr(m, "created", 0) or 0, reverse=True)
            ids = [m.id[7:] if m.id.startswith("models/") else m.id for m in items]
            out = [{"id": i, "name": i} for i in ids if chat_model(provider, i)]
        else:
            import anthropic

            out = [{"id": m.id, "name": getattr(m, "display_name", None) or m.id} for m in anthropic.Anthropic(api_key=cfg["api_key"]).models.list(limit=100)]
    except Exception as e:  # the provider's message is what the user needs to see
        print(json.dumps({"error": f"{type(e).__name__}: {e}"}))
        sys.exit(1)
    print(json.dumps(out))


def selftest():
    """Checks of the parts that don't need the network (run by Orbital's tests)."""
    assert secret_path("/etc/shadow") and secret_path("/etc/orbital-agent/config.json") and secret_path("/root/.ssh/id_ed25519")
    assert secret_path("/srv/app/.env") and secret_path("/etc/ssl/private/site.key")
    assert not secret_path("/var/log/nginx/error.log") and not secret_path("/etc/nginx/nginx.conf")
    for bad in ["nginx; rm -rf /", "a b", "", "x" * 200, "$(id)"]:
        try:
            valid_name(bad)
            raise AssertionError(f"accepted {bad!r}")
        except ValueError:
            pass
    assert valid_name("php8.3-fpm.service") and valid_name("shop-web-1")
    assert lines_arg("9999") == 400 and lines_arg(None) == 80
    assert describe_action("service_action", {"name": "nginx", "action": "restart"}) == "systemctl restart nginx"
    names = [t["name"] for t in tool_schemas()]
    assert len(names) == len(set(names)) and "run_command" in names
    assert all(t["schema"]["additionalProperties"] is False for t in tool_schemas())
    assert clip("x" * 20000).count("…(cut)…") == 1
    assert refused(RuntimeError("telegram sendMessage: Forbidden: bot was blocked by the user"))
    assert refused(RuntimeError("telegram sendMessage: Bad Request: chat not found"))
    assert not refused(RuntimeError("telegram sendMessage: Too Many Requests: retry after 5"))

    assert MODEL_RE.match("claude-sonnet-5-5") and MODEL_RE.match("gpt-5") and not MODEL_RE.match("x; rm -rf /")
    assert chat_model("openai", "gpt-5") and chat_model("openai", "o3") and not chat_model("openai", "text-embedding-3-large")
    assert not chat_model("openai", "gpt-4o-audio-preview") and chat_model("claude", "claude-opus-5-5")

    # The button menus, on made-up services.
    real = lines_of
    fake = [f"svc{i}.service loaded active running x" for i in range(10)] + ["ssh.service loaded active running x", "bad.service loaded failed failed x"]
    globals()["lines_of"] = lambda args, timeout=30: fake if "list-units" in args else (["ActiveState=active", "SubState=running"] if "show" in args else [])
    try:
        menu, ran = Menu("web-01"), []
        text, rows = menu.screen("m:s:0")
        assert text == "Services: 12, 1 failed" and rows[0][0]["text"] == "🔴 bad" and len(rows) == PAGE + 2, (text, rows)
        assert menu.screen("m:s:1")[1][-2][1]["text"] == "2/2"
        assert all(len(b["callback_data"].encode()) <= 64 for r in rows for b in r)
        run_it = lambda args, timeout: (ran.append(args) or (True, ""))
        assert menu.act(f"do:sv.restart:{token('svc1.service')}:100", 100 + CONFIRM_TTL + 1, run_it)[2] is None and not ran
        assert menu.act(f"do:sv.restart:{token('svc1.service')}", 100, run_it)[2] is None and not ran
        assert menu.act(f"do:sv.stop:{token('ssh.service')}:100", 101, run_it)[2] is None and not ran
        assert "lock you out" in menu.confirm("sv.stop", token("ssh.service"), 100)[0]
        assert menu.act(f"do:sv.restart:{token('svc1.service')}:100", 101, run_it)[0].startswith("✅ Done") and ran == [["systemctl", "restart", "--", "svc1.service"]]
        assert menu.act("do:reboot::100", 101, run_it)[2] and ran[-1] == ["shutdown", "-r", "+1"]
    finally:
        globals()["lines_of"] = real

    # getUpdates' own `timeout` (the long poll) reaches Telegram, and the HTTP
    # wait is separate: the two once clashed and every poll failed.
    sent = {}

    class Reply:
        def __init__(self, body):
            self.body = body

        def read(self):
            return self.body

        def __enter__(self):
            return self

        def __exit__(self, *a):
            return False

    def fake_urlopen(req, timeout):
        sent["body"] = json.loads(req.data)
        sent["http_timeout"] = timeout
        return Reply(b'{"ok": true, "result": []}')

    real = urllib.request.urlopen
    urllib.request.urlopen = fake_urlopen
    try:
        assert Telegram("1:x").call("getUpdates", http_timeout=40, timeout=25, offset=7) == []
        assert sent == {"body": {"timeout": 25, "offset": 7}, "http_timeout": 40}, sent
        Telegram("1:x").typing(42)
        assert sent["body"] == {"chat_id": 42, "action": "typing"} and sent["http_timeout"] == 10, sent
    finally:
        urllib.request.urlopen = real
    # Stalls are silent unless they last 5 minutes; a second stall switches Telegram to IPv4.
    IPV4_ONLY.clear()
    o = Outage()
    t = TimeoutError("The read operation timed out")
    assert o.failed(t, 0) == (None, 1) and "api.telegram.org" not in IPV4_ONLY
    assert o.ok(40) is None
    assert o.failed(t, 100) == (None, 1) and o.failed(t, 141) == (None, 2) and "api.telegram.org" in IPV4_ONLY
    ev, wait = o.failed(t, 400)
    assert ev and ev["event"] == "telegram_down" and ev["kind"] == "timeout" and ev["minutes"] == 5 and wait == 4, (ev, wait)
    assert "stalled" in ev["error"] and o.failed(t, 500)[0] is None
    assert o.ok(640) == {"event": "telegram_back", "minutes": 9}
    # A revoked token or a second poller is said at once, in plain words.
    o = Outage()
    ev, wait = o.failed(RuntimeError("telegram getUpdates: Conflict: terminated by other getUpdates request"), 0)
    assert ev and ev["kind"] == "conflict" and wait == 60, ev
    assert classify(RuntimeError("telegram getUpdates: Unauthorized"))[0] == "token"
    assert classify(urllib.error.URLError(socket.gaierror(-3, "Temporary failure in name resolution")))[0] == "dns"
    assert classify(ConnectionRefusedError(111, "Connection refused"))[0] == "network"
    # IPv4 only for the hosts in IPV4_ONLY (no network: the real lookup is replaced).
    global _getaddrinfo
    real_gai = _getaddrinfo
    _getaddrinfo = lambda host, *a, **k: [(socket.AF_INET6, 1, 6, "", ("2001:db8::1", 443)), (socket.AF_INET, 1, 6, "", ("192.0.2.1", 443))]
    IPV4_ONLY.clear()
    try:
        assert len(socket.getaddrinfo("api.telegram.org", 443)) == 2
        IPV4_ONLY.add("api.telegram.org")
        assert [r[0] for r in socket.getaddrinfo("api.telegram.org", 443)] == [socket.AF_INET]
        assert len(socket.getaddrinfo("example.com", 443)) == 2
    finally:
        _getaddrinfo = real_gai
        IPV4_ONLY.clear()
    print("selftest ok")


if __name__ == "__main__":
    cmd = sys.argv[1] if len(sys.argv) > 1 else "run"
    {"run": lambda: Agent().run(), "status": status, "pair": set_pair_code, "set": set_option, "models": list_models, "test": send_test, "say": say, "selftest": selftest}.get(cmd, lambda: sys.exit(f"unknown command {cmd}"))()
