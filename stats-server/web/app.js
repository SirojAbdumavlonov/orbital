// The dashboard: reads v1/summary and v1/feedback and draws them. No libraries.
// Everything is written as text (textContent), never as HTML: names and
// feedback are typed by other people.
"use strict";

/* ---------- small helpers ---------- */
const $ = (id) => document.getElementById(id);
const SVG = "http://www.w3.org/2000/svg";

function fill(el, attrs, children) {
  for (const [k, v] of Object.entries(attrs || {})) {
    if (v == null || v === false) continue;
    if (k.startsWith("on")) el.addEventListener(k.slice(2), v);
    else if (k.startsWith("--")) el.style.setProperty(k, v);
    else if (k === "width%") el.style.width = `${v}%`;
    else el.setAttribute(k, v === true ? "" : v);
  }
  for (const c of children.flat(3)) if (c != null && c !== false) el.append(c);
  return el;
}
const h = (tag, attrs, ...children) => fill(document.createElement(tag), attrs, children);
const s = (tag, attrs, ...children) => fill(document.createElementNS(SVG, tag), attrs, children);

const whole = new Intl.NumberFormat("en");
const short = new Intl.NumberFormat("en", { notation: "compact", maximumFractionDigits: 1 });
const num = (n) => (Math.abs(n) >= 10000 ? short.format(n) : whole.format(Math.abs(n) >= 100 ? Math.round(n) : n));
const pct = (part, all) => (all ? Math.round((100 * part) / all) : 0);
const plural = (n, one, many = `${one}s`) => `${whole.format(n)} ${n === 1 ? one : many}`;
const DAY = 86400;
const iso = (secs) => new Date(secs * 1000).toISOString().slice(0, 10);
const utc = (options) => new Intl.DateTimeFormat("en-GB", { ...options, timeZone: "UTC" });
const dayMonth = utc({ day: "numeric", month: "short" });
const dayFull = utc({ weekday: "short", day: "numeric", month: "short" });
const dayYear = utc({ day: "numeric", month: "short", year: "numeric" });
const hourOf = utc({ hour: "2-digit", minute: "2-digit" });
const at = (format, secs) => format.format(new Date(secs * 1000));
const local = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "short", year: "numeric", hour: "2-digit", minute: "2-digit" });
const saved = {
  get(k) { try { return localStorage.getItem(`orbital-usage.${k}`); } catch { return null; } },
  set(k, v) { try { localStorage.setItem(`orbital-usage.${k}`, v); } catch { /* this visit only */ } },
};

/* ---------- names ---------- */
const NAMES = {
  // pages
  activity: "Server activity", activity_log: "Activity log", security: "Trusted hosts", tls: "TLS checker", alerts: "Server alerts",
  secaudit: "Security audit", sshkeys: "SSH keys", sshd: "SSH server", whydown: "Why is it down", statuspage: "Status page",
  confighistory: "Config history", compare: "Compare servers", agent: "AI agent", ufw: "Firewall (ufw)", firewalld: "Firewall (firewalld)",
  postgresql: "PostgreSQL", mysql: "MySQL", mongodb: "MongoDB", haproxy: "HAProxy", nginx: "Nginx", rabbitmq: "RabbitMQ", nodejs: "Node.js",
  "php-fpm": "PHP-FPM", certbot: "Certificates", checkup: "Check-up", "node-exporter": "Node exporter", requests: "Web requests",
  // features
  connect: "Connect to a server", terminal: "Terminal", safe_save: "Safe save", save_file: "Save a file", copy_between_servers: "Copy between servers",
  search_text: "Search in files", website_test: "Test a website", diagnose_site: "Diagnose a site", certificate: "Get a certificate",
  service_action: "Start or stop a service", container_action: "Start or stop a container", ban_address: "Ban an address", harden_ssh: "Harden SSH",
  ai_explain: "Explain with AI", ai_program: "Open an AI program", ai_copy: "Copy for AI", safe_update: "Update an app safely", ai_agent: "Install the AI agent", sql_query: "SQL query", ssh_key: "Create an SSH key", user_change: "Add or change a user",
  add_server: "Add a server", import_servers: "Import servers", add_domain: "Add a domain", app_update: "Update Orbital", snippet: "Run a snippet",
  tunnel: "Open a tunnel", cron_change: "Change a cron job", firewall_rule: "Change a firewall rule", stack_action: "Run a stack action", compose_action: "Compose action",
  // settings
  auto_updates: "Check for updates", restore_session: "Reopen servers at launch", terminal_tmux: "Terminals in tmux", record_terminals: "Record terminals",
  health_alerts: "Health alerts", keep_running: "Keep running when closed", auto_lock: "Lock when idle", compact: "Compact layout",
  // parts
  server_header: "Server header", folder_panel: "Folder panel", new_website: "New website", server_settings: "Server settings", dialog: "A dialog",
  background: "In the background", messages: "Notifications", search: "Search",
  // systems and connections
  macos: "macOS", windows: "Windows", linux: "Linux", aarch64: "ARM", x86_64: "Intel or AMD",
  sftp: "SSH", ftp: "FTP", ftps: "FTPS", webdav: "WebDAV", webdavs: "WebDAV over HTTPS", s3: "S3 storage", jumphost: "Through a jump host",
  rhel: "Red Hat", almalinux: "AlmaLinux", centos: "CentOS", opensuse: "openSUSE", linuxmint: "Linux Mint", pop: "Pop!_OS", nixos: "NixOS", endeavouros: "EndeavourOS", arch: "Arch",
  en: "English", ru: "Russian", uz: "Uzbek", system: "Follows the system",
  under5m: "Under 5 min", "5to30m": "5 to 30 min", "30mto2h": "30 min to 2 h", "2to8h": "2 to 8 h", over8h: "Over 8 h",
  "2-5": "2 to 5", "6-10": "6 to 10", "11-25": "11 to 25", "26+": "26 or more",
  // errors
  Ssh: "SSH", Sftp: "SFTP", ConnectFailed: "Couldn't connect", AuthFailed: "Sign-in refused", UnknownHostKey: "New host key", HostKeyMismatch: "Host key changed",
  CodeRequired: "Code needed", Secret: "Secret store", Db: "Local database", InvalidInput: "Invalid input", NotFound: "Not found", Remote: "Remote command failed",
  PermissionDenied: "Permission denied", Conflict: "File changed meanwhile", ValidationFailed: "Validation failed", NotConnected: "Connection lost", Io: "Local file error", Other: "Other", Failed: "Failed",
};
const name = (id) => NAMES[id] || String(id).replace(/[_-]/g, " ").replace(/^./, (c) => c.toUpperCase());
// "system" is a page as well as a theme.
const pageName = (id) => (id === "system" ? "System" : name(id));

/* ---------- state ---------- */
const TABS = [["overview", "Overview"], ["usage", "Usage"], ["people", "People"], ["reliability", "Reliability"], ["feedback", "Feedback"]];
const PRESETS = [["1", "Today"], ["7", "7 days"], ["30", "30 days"], ["90", "90 days"], ["365", "Year"], ["custom", "Dates"]];
const METRICS = [
  { id: "people", label: "Active people", up: "good" },
  { id: "new", label: "New people", up: "good" },
  { id: "opens", label: "Times opened", up: "good" },
  { id: "hours", label: "Hours open", up: "good" },
  { id: "errors", label: "Errors", up: "bad" },
  { id: "crashes", label: "Crashes", up: "bad" },
];
const query = new URLSearchParams(location.search);
const today = () => Math.floor(Date.now() / 1000 / DAY) * DAY;
const state = {
  tab: TABS.some(([id]) => id === location.hash.slice(1)) ? location.hash.slice(1) : "overview",
  preset: PRESETS.some(([id]) => id === query.get("period")) ? query.get("period") : query.get("from") ? "custom" : "30",
  from: query.get("from") || iso(today() - 29 * DAY),
  to: query.get("to") || iso(today()),
  version: query.get("version") || "",
  os: query.get("os") || "",
  metric: "people",
  table: false,
  numbers: false,
  allViews: false,
  allFeatures: false,
  kind: "",
  search: "",
};
let data = null;
let feedback = [];
let failure = null;

function period() {
  if (state.preset === "custom") return [state.from, state.to];
  return [iso(today() - (Number(state.preset) - 1) * DAY), iso(today())];
}

function remember() {
  const q = new URLSearchParams();
  if (state.preset === "custom") { q.set("from", state.from); q.set("to", state.to); }
  else if (state.preset !== "30") q.set("period", state.preset);
  if (state.version) q.set("version", state.version);
  if (state.os) q.set("os", state.os);
  const text = q.toString();
  history.replaceState(null, "", `${location.pathname}${text ? `?${text}` : ""}#${state.tab}`);
}

/* ---------- loading ---------- */
let latest = 0;
async function load() {
  const mine = ++latest;
  $("main").classList.add("busy");
  $("main").setAttribute("aria-busy", "true");
  const [from, to] = period();
  const q = new URLSearchParams({ from, to });
  if (state.version) q.set("version", state.version);
  if (state.os) q.set("os", state.os);
  const read = async (url) => {
    const r = await fetch(url, { credentials: "same-origin" });
    if (!r.ok) throw Object.assign(new Error(`status ${r.status}`), { status: r.status });
    return r.json();
  };
  try {
    const [summary, messages] = await Promise.all([read(`v1/summary?${q}`), read("v1/feedback")]);
    if (mine !== latest) return;
    data = summary;
    feedback = messages;
    failure = null;
  } catch (e) {
    if (mine !== latest) return;
    failure = e;
  }
  $("main").classList.remove("busy");
  $("main").removeAttribute("aria-busy");
  drawFilters();
  drawTabs();
  draw();
}

function set(change, reload = false) {
  Object.assign(state, change);
  remember();
  if (reload) { drawFilters(); void load(); }
  else draw();
}

/* ---------- header ---------- */
function inRange(f) {
  const day = iso(f.at);
  return day >= data.from && day <= data.to && (!state.version || f.version === state.version) && (!state.os || f.os === state.os);
}

function drawTabs() {
  const count = data ? feedback.filter(inRange).length : 0;
  $("tabs").replaceChildren(...TABS.map(([id, label]) =>
    h("button", { type: "button", "aria-current": state.tab === id ? "page" : null, onclick: () => { set({ tab: id }); drawTabs(); $("tabs").querySelector("[aria-current]").focus({ preventScroll: true }); } },
      label, id === "feedback" && count > 0 && h("span", { class: "n" }, num(count)))));
  const row = $("tabs"), here = row.querySelector("[aria-current]");
  if (here && here.offsetLeft + here.offsetWidth > row.clientWidth) row.scrollLeft = here.offsetLeft;
}

function drawFilters() {
  const select = (key, label, all, values, show) =>
    h("select", { "aria-label": label, onchange: (e) => set({ [key]: e.target.value }, true) },
      h("option", { value: "" }, all),
      [...new Set([...values, ...(state[key] ? [state[key]] : [])])].map((v) => h("option", { value: v, selected: v === state[key] }, show(v))));
  const pick = (id) => {
    const [from, to] = period();
    set(id === "custom" ? { preset: id, from, to } : { preset: id }, id !== "custom");
    if (id === "custom") drawFilters();
  };
  const date = (key, label) => h("input", { type: "date", "aria-label": label, value: state[key], max: iso(today()), onchange: (e) => {
    if (!e.target.value) return;
    const next = { ...state, [key]: e.target.value };
    if (next.from > next.to) next[key === "from" ? "to" : "from"] = e.target.value;
    set({ from: next.from, to: next.to }, true);
  } });
  const focused = $("filters").contains(document.activeElement) ? [...$("filters").querySelectorAll("button, select, input")].indexOf(document.activeElement) : -1;
  $("filters").replaceChildren(
    h("div", { class: "segmented", role: "group", "aria-label": "Period" }, PRESETS.map(([id, label]) =>
      h("button", { type: "button", "aria-pressed": String(state.preset === id), onclick: () => pick(id) }, label))),
    state.preset === "custom" ? h("div", { class: "dates" }, date("from", "From"), "to", date("to", "To")) : "",
    select("version", "Version", "All versions", data ? data.allVersions : [], (v) => v),
    select("os", "System", "All systems", data ? data.allOs : [], name),
    data ? h("p", { class: "range" }, rangeText()) : "");
  if (focused >= 0) $("filters").querySelectorAll("button, select, input")[focused]?.focus();
}

const midnight = (day) => Date.parse(`${day}T00:00:00Z`) / 1000;
const yearOf = (secs) => iso(secs).slice(0, 4);
const span = (from, to) => (from === to ? at(dayYear, from) : `${at(yearOf(from) === yearOf(to) ? dayMonth : dayYear, from)} to ${at(dayYear, to)}`);
function rangeText() {
  const from = midnight(data.from), to = midnight(data.to);
  const length = to - from + DAY;
  return `${span(from, to)}, ${data.previous ? `compared with ${span(from - length, from - DAY)}` : "no earlier data to compare with"}`;
}

/* ---------- parts ---------- */
const sheet = (width, title, aside, ...body) =>
  h("section", { class: `sheet ${width}` }, h("div", { class: "head" }, h("h2", {}, title), aside && h("div", { class: "aside" }, aside)), body);
const sub = (text) => h("p", { class: "sub" }, text);
const empty = (text) => h("p", { class: "empty" }, text);
const link = (text, onclick, attrs) => h("button", { type: "button", class: "link", onclick, ...attrs }, text);

const NEWER = "Nobody in this period has a version of Orbital that sends this yet. It fills in as people update.";
/** For details only newer versions send: from how many people they come. */
const coverage = () => (data.detailed && data.detailed < data.activeInRange ? sub(`From ${whole.format(data.detailed)} of ${plural(data.activeInRange, "person", "people")}; the rest have an older version.`) : null);

function delta(metric, now, before) {
  if (now == null) return h("span", { class: "delta" }, "not sent yet");
  if (before == null) return h("span", { class: "delta" }, "no earlier data");
  if (now === before) return h("span", { class: "delta" }, "no change");
  const up = now > before;
  const good = up === (metric.up === "good");
  return h("span", { class: `delta ${good ? "good" : "bad"}` },
    s("svg", { viewBox: "0 0 10 10", "aria-hidden": "true" }, s("path", { d: up ? "M5 1 9.5 9h-9z" : "M5 9 .5 1h9z" })),
    before === 0 ? `from 0` : `${pct(Math.abs(now - before), before)}% ${up ? "more" : "less"}`);
}

/* tooltip */
function showTip(x, y, parts) {
  const tip = $("tip");
  tip.replaceChildren(...parts);
  const { offsetWidth: w, offsetHeight: hgt } = tip;
  const left = x + 14 + w > innerWidth - 8 ? Math.max(8, x - w - 14) : x + 14;
  const top = Math.max(8, Math.min(y - hgt - 10, innerHeight - hgt - 8));
  tip.style.transform = `translate(${Math.round(left)}px, ${Math.round(top)}px)`;
  tip.classList.add("on");
}
const hideTip = () => $("tip").classList.remove("on");
const tipRow = (value, label, color) => h("div", { class: "row" }, color && h("i", { "--c": color }), h("b", {}, value), label);
/** A tooltip for one mark, by pointer and by keyboard. */
const tipped = (parts) => ({
  onpointermove: (e) => showTip(e.clientX, e.clientY, parts()),
  onpointerleave: hideTip,
  onfocus: (e) => { const r = e.currentTarget.getBoundingClientRect(); showTip(r.left + r.width / 2, r.top, parts()); },
  onblur: hideTip,
});

/** Ranked or ordered bars: rows are [label, value, more for the tooltip]. */
function bars(rows, { unit = ["person", "people"], none = "Nothing in this period.", total } = {}) {
  if (!rows.some((r) => r[1] > 0)) return empty(none);
  const top = Math.max(...rows.map((r) => r[1]));
  return h("div", { class: "bars" }, rows.map(([label, value, more]) =>
    h("div", { class: "bar", tabindex: "0", "aria-label": `${label}: ${plural(value, ...unit)}`, ...tipped(() => [
      h("div", { class: "when" }, label),
      tipRow(whole.format(value), value === 1 ? unit[0] : unit[1]),
      ...(total ? [tipRow(`${pct(value, total)}%`, "of those who sent this")] : []),
      ...(more ? [h("div", {}, more)] : []),
    ]) },
      h("span", { class: "name" }, label),
      h("span", { class: "track" }, value > 0 && h("span", { class: "fill", "width%": (100 * value) / top, })),
      h("span", { class: `value ${value ? "" : "zero"}` }, num(value)))));
}

const table = (heads, rows, none = "Nothing in this period.") => rows.length
  ? h("div", { class: "scroll", tabindex: "0" }, h("table", {},
    h("thead", {}, h("tr", {}, heads.map((x) => h("th", { scope: "col", class: x.startsWith("#") ? "num" : null }, x.replace("#", ""))))),
    h("tbody", {}, rows.map((r) => h("tr", {}, r.map((c, i) => h("td", { class: heads[i].startsWith("#") ? "num" : null }, typeof c === "number" ? whole.format(c) : c)))))))
  : empty(none);

/* ---------- the line chart ---------- */
const bucketName = (p) => {
  const t = p.step < DAY ? `${at(hourOf, p.at)} UTC` : p.step === DAY ? at(dayFull, p.at) : `Week from ${at(dayMonth, p.at)}`;
  return p.at + p.step > data.now + 1 && p.at <= data.now ? `${t}, so far` : t;
};

function niceTop(max) {
  if (max <= 4) return 4;
  const unit = 10 ** Math.floor(Math.log10(max / 4));
  const step = [1, 2, 2.5, 5, 10].map((m) => m * unit).find((x) => x * 4 >= max && (x >= 1 && Number.isInteger(x)));
  return (step ?? Math.ceil(max / 4)) * 4;
}

/** lines: [{ label, color, values, area }], the first one on top; labels: names for each x. */
function lineChart(points, lines, height) {
  const box = h("div", { class: "plot", "--h": `${height}px`, tabindex: "0", role: "group", "aria-label": `${lines.map((l) => l.label).join(" and ")}, ${points.length} points. Use the arrow keys to read them.` });
  let selected = null;
  function render() {
    const W = box.clientWidth, H = box.clientHeight;
    if (!W || !H) return;
    const L = 44, R = 10, T = 10, B = 26;
    const top = niceTop(Math.max(0, ...lines.flatMap((l) => l.values)));
    const n = points.length;
    const x = (i) => (n === 1 ? (L + W - R) / 2 : L + ((W - L - R) * i) / (n - 1));
    const y = (v) => T + (H - T - B) * (1 - v / top);
    const svg = s("svg", { viewBox: `0 0 ${W} ${H}`, "aria-hidden": "true" });
    for (let i = 0; i <= 4; i++) {
      const v = (top * i) / 4;
      svg.append(s("line", { class: "gridline", x1: L, x2: W - R, y1: y(v), y2: y(v) }), s("text", { x: L - 10, y: y(v) + 4, "text-anchor": "end" }, num(v)));
    }
    const label = (p) => (p.step < DAY ? at(hourOf, p.at) : at(dayMonth, p.at));
    const every = Math.max(1, Math.ceil(n / Math.max(2, Math.floor((W - L) / 84))));
    for (let i = 0; i < n; i += every) {
      const anchor = i === 0 && n > 1 ? "start" : x(i) > W - 30 ? "end" : "middle";
      svg.append(s("text", { x: x(i), y: H - 4, "text-anchor": anchor }, label(points[i])));
    }
    const cross = s("line", { class: "cross", y1: T, y2: H - B });
    svg.append(cross);
    const dots = [];
    for (const l of [...lines].reverse()) {
      const at2 = l.values.map((v, i) => `${x(i).toFixed(1)},${y(v).toFixed(1)}`);
      if (l.values.length > 1) {
        if (l.area) svg.append(s("path", { class: "area", "--c": l.color, d: `M${x(0)},${y(0)}L${at2.join("L")}L${x(l.values.length - 1)},${y(0)}Z` }));
        // A day that isn't over yet is drawn faintly: it is no drop.
        const last = l.area && points[l.values.length - 1].at + points[0].step > data.now + 1;
        svg.append(s("path", { class: "line", "--c": l.color, d: `M${at2.slice(0, last ? -1 : undefined).join("L")}` }));
        if (last) svg.append(s("path", { class: "line unfinished", "--c": l.color, d: `M${at2.slice(-2).join("L")}` }));
      } else if (l.values.length) svg.append(s("circle", { class: "dot", "--c": l.color, r: 5, cx: x(0), cy: y(l.values[0]) }));
      const dot = s("circle", { class: "dot hover-dot", "--c": l.color, r: 4.5 });
      dots.push([dot, l]);
    }
    svg.append(...dots.map(([d]) => d));
    const show = (i, px, py) => {
      selected = i;
      cross.setAttribute("x1", x(i));
      cross.setAttribute("x2", x(i));
      for (const [d, l] of dots) {
        d.style.display = l.values[i] == null ? "none" : "";
        if (l.values[i] != null) { d.setAttribute("cx", x(i)); d.setAttribute("cy", y(l.values[i])); }
      }
      box.classList.add("hover");
      const r = box.getBoundingClientRect();
      showTip(px ?? r.left + x(i), py ?? r.top + 60, [
        h("div", { class: "when" }, bucketName(points[i])),
        ...lines.filter((l) => l.values[i] != null).map((l) => tipRow(num(l.values[i]), l.whenAt ? l.whenAt(i) : l.label, l.color))]);
    };
    box.onpointermove = (e) => {
      const r = box.getBoundingClientRect();
      show(n === 1 ? 0 : Math.max(0, Math.min(n - 1, Math.round(((e.clientX - r.left - L) / (W - L - R)) * (n - 1)))), e.clientX, e.clientY);
    };
    box.onpointerleave = box.onblur = () => { box.classList.remove("hover"); hideTip(); };
    box.onkeydown = (e) => {
      const go = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
      if (!go) return;
      e.preventDefault();
      show(Math.max(0, Math.min(n - 1, (selected ?? (go > 0 ? -1 : n)) + go)));
    };
    const old = box.querySelector("svg");
    if (old) { svg.style.animation = "none"; old.replaceWith(svg); } else box.append(svg);
  }
  watch(box, render);
  return box;
}
const sizes = new ResizeObserver((all) => { for (const { target } of all) target.redraw?.(); });
function watch(el, render) { el.redraw = render; sizes.observe(el); }

/* ---------- the views ---------- */
function metricPanel() {
  const m = METRICS.find((x) => x.id === state.metric);
  const before = data.previous;
  const values = data.series.map((p) => p[m.id]);
  const old = before && before[m.id] != null ? before.series.slice(0, values.length).map((p) => p[m.id]) : null;
  const when = { 3600: "hour", 86400: "day" }[data.series[0].step] || "week";
  const lines = [{ label: m.label, color: "var(--mark)", values, area: true }];
  if (old) lines.push({ label: "Period before", color: "var(--before)", values: old, whenAt: (i) => `on ${bucketName(before.series[i])}` });
  return h("section", { class: "sheet metrics" },
    h("div", { class: "strip", role: "group", "aria-label": "Choose what the chart shows" }, METRICS.map((x) =>
      h("button", { type: "button", class: "metric", "aria-pressed": String(x.id === m.id), "data-metric": x.id, onclick: () => { set({ metric: x.id }); document.querySelector(`[data-metric="${x.id}"]`)?.focus({ preventScroll: true }); } },
        h("span", { class: "label" }, x.label), h("b", {}, data.totals[x.id] == null ? "–" : num(data.totals[x.id])), delta(x, data.totals[x.id], before && before[x.id])))),
    h("div", { class: "plot-pad" },
      h("div", { class: "head" },
        h("div", { class: "legend" }, lines.map((l) => h("span", {}, h("i", { "--c": l.color }), l === lines[0] ? `${m.label} per ${when}` : l.label))),
        h("div", { class: "aside" }, link(state.table ? "Show the chart" : "Show as a table", () => set({ table: !state.table }), { "aria-pressed": String(state.table) }))),
      state.table
        ? h("div", { class: "plot", "--h": "250px" }, h("div", { class: "scroll", tabindex: "0", style: "max-height:100%" }, table(
          [when === "hour" ? "Hour" : when === "week" ? "Week" : "Day", `#${m.label}`, ...(old ? ["#Period before"] : [])],
          data.series.map((p, i) => [bucketName(p), values[i], ...(old ? [old[i] ?? "–"] : [])]).reverse()).firstChild))
        : lineChart(data.series, lines, 250)));
}

const WEEKDAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
function heatmap() {
  // The server counts in UTC; shown in the reader's own time.
  const shift = -Math.round(new Date().getTimezoneOffset() / 60);
  const grid = WEEKDAYS.map(() => Array(24).fill(0));
  data.hourly.forEach((row, d) => row.forEach((n, hr) => { const t = (d * 24 + hr + shift + 168) % 168; grid[Math.floor(t / 24)][t % 24] += n; }));
  const top = Math.max(...grid.flat());
  const clock = (hr) => `${String(hr).padStart(2, "0")}:00`;
  const body = top === 0 ? empty("Nobody opened Orbital in this period.") : h("div", { class: `heat ${state.numbers ? "numbers" : ""}`, role: "img", "aria-label": "Times opened by weekday and hour. Show numbers prints each value." },
    grid.map((row, d) => [h("span", { class: "day" }, WEEKDAYS[d]), row.map((n, hr) =>
      h("span", { class: `cell ${n / top > .45 ? "strong" : ""}`, "--o": n ? .14 + .86 * (n / top) : 0, ...tipped(() => [h("div", { class: "when" }, `${WEEKDAYS[d]}, ${clock(hr)} to ${clock((hr + 1) % 24)}`), tipRow(whole.format(n), n === 1 ? "time opened" : "times opened")]) }, h("span", {}, n ? num(n) : "")))]),
    h("span", { class: "hour", style: "grid-column:span 1" }), [0, 3, 6, 9, 12, 15, 18, 21].map((x) => h("span", { class: "hour" }, String(x).padStart(2, "0"))));
  const toggle = (e) => { state.numbers = !state.numbers; body.classList.toggle("numbers", state.numbers); e.currentTarget.textContent = state.numbers ? "Hide numbers" : "Show numbers"; };
  return sheet("w8", "When Orbital is opened", top > 0 && link(state.numbers ? "Hide numbers" : "Show numbers", toggle), sub("By weekday and hour, in your time zone. Stronger colour means more often."), body);
}

const facts = (rows) => h("div", { class: "facts" }, rows.map(([label, value]) => h("div", { class: "fact" }, h("span", {}, label), h("b", {}, value))));

function overview() {
  const t = data.totals;
  const weeks = data.retention;
  const columns = Math.max(1, ...weeks.map((w) => w.back.length));
  return [
    metricPanel(),
    heatmap(),
    sheet("w4", "At a glance", null, facts([
      ["Last 24 hours", num(data.activeToday)],
      ["Last 7 days", num(data.active7)],
      ["People, all time", num(data.people)],
      ["Came back", t.people ? `${pct(t.returning, t.people)}%` : "–"],
      ["Hours per person", whole.format(t.hoursPerPerson)],
      ["Saved servers per person", whole.format(data.avgSaved)],
      ["People without a crash", t.crashFree == null ? "–" : `${whole.format(t.crashFree)}%`],
    ])),
    sheet("w6", "Do people stay?", null, sub("Of the people who started in each week, how many used Orbital again in the weeks after. All versions and systems."),
      weeks.some((w) => w.people) ? h("div", { class: "scroll", tabindex: "0" }, h("table", { class: "keep" },
        h("thead", {}, h("tr", {}, h("th", { scope: "col" }, "Started"), h("th", { scope: "col" }, "People"), Array.from({ length: columns }, (_, i) => h("th", { scope: "col" }, i ? `${i + 1}` : "Week 1")))),
        h("tbody", {}, weeks.map((w) => h("tr", {}, h("td", {}, at(dayMonth, midnight(w.week))), h("td", { class: "people" }, w.people || "–"),
          Array.from({ length: columns }, (_, i) => h("td", {}, w.back[i] == null ? "" : h("div", { class: `cell ${w.back[i] > 45 ? "strong" : ""}`, "--o": w.back[i] ? .1 + .9 * (w.back[i] / 100) : 0 }, h("span", {}, `${w.back[i]}%`)))))))))
        : empty("No new people in these weeks.")),
    sheet("w6", "Most used features", link("All usage", () => { set({ tab: "usage" }); drawTabs(); scrollTo(0, 0); }), coverage(),
      bars(data.features.slice(0, 8).map((u) => [name(u.id), u.people, `${whole.format(u.count)} times`]), { none: data.detailed ? "No features used in this period." : NEWER })),
  ];
}

function usesList(key, label, rename, none) {
  const flag = key === "views" ? "allViews" : "allFeatures";
  const rows = data[key];
  const shown = state[flag] ? rows : rows.slice(0, 12);
  return bars(shown.map((u) => [rename(u.id), u.people, `${whole.format(u.count)} ${label}`]), { none, total: data.detailed });
}
const more = (key, flag) => data[key].length > 12 && link(state[flag] ? "Show fewer" : `Show all ${data[key].length}`, () => set({ [flag]: !state[flag] }), { "aria-expanded": String(state[flag]) });

function usage() {
  return [
    sheet("w6", "Pages opened", more("views", "allViews"), coverage(), usesList("views", "times opened", pageName, data.detailed ? "No pages opened in this period." : NEWER)),
    sheet("w6", "Features used", more("features", "allFeatures"), coverage(), usesList("features", "times used", name, data.detailed ? "No features used in this period." : NEWER)),
    sheet("w6 half", "How long a session lasts", null, bars(data.sessions.map(([k, n]) => [name(k), n]), { unit: ["session", "sessions"], none: data.detailed ? "No finished sessions in this period." : NEWER })),
    sheet("w6 half", "Saved servers per person", null, bars(data.servers.map(([k, n]) => [name(k), n]))),
    sheet("w6 half", "Connection types", null, bars(data.types.map((t) => [name(t.type), t.connections, `saved by ${plural(t.people, "person", "people")}`]), { unit: ["saved connection", "saved connections"] })),
    sheet("w6 half", "Settings people keep on", null, bars(data.settings.map(([k, n]) => [name(k), n]), { total: data.settingsKnown, none: data.settingsKnown ? "None of the counted settings are on." : NEWER })),
  ];
}

function people() {
  const systems = data.systems.map((x) => [`${x.distro ? name(x.distro) : name(x.os)}${x.version ? ` ${x.version}` : ""}`, x.people]);
  const newest = data.allVersions[0];
  const onNewest = (data.versions.find(([v]) => v === newest) || [0, 0])[1];
  return [
    sheet("w6", "Versions in use", null, data.versions.length > 0 && !state.version && sub(`${pct(onNewest, data.activeInRange)}% of people have ${newest}, the newest.`), bars(data.versions.slice(0, 12).map(([v, n]) => [v, n]))),
    sheet("w6", "Updates", null, sub("From which version people moved to which."), table(["From", "To", "#People"], data.updates.map((u) => [u.from, u.to, u.people]), data.detailed ? "Nobody updated in this period." : NEWER)),
    sheet("w4 half", "Systems", null, bars(data.os.map(([k, n]) => [name(k), n]))),
    sheet("w4 half", "System versions", null, bars(systems.slice(0, 10), { none: NEWER })),
    sheet("w4 half", "Processors", null, bars(data.arch.map(([k, n]) => [name(k), n]))),
    sheet("w4 half", "Language", null, bars(data.languages.map(([k, n]) => [name(k), n]), { none: NEWER })),
    sheet("w4 half", "Theme", null, bars(data.themes.map(([k, n]) => [name(k), n]), { none: NEWER })),
    sheet("w4", "Shared their name", null, table(["Name or contact", "Version", "Last seen"], data.named.map((n) => [n.name, n.version, at(dayMonth, n.last)]), "Nobody in this period turned on Share details.")),
  ];
}

function reliability() {
  const lines = (id, label, color) => [{ label, color, values: data.series.map((p) => p[id]), area: true }];
  const kinds = {};
  for (const e of data.errors) kinds[e.kind] = (kinds[e.kind] || 0) + e.count;
  const chart = (id, label, color, note) => sheet("w6", label, h("span", { class: "sub" }, note),
    data.totals[id] ? lineChart(data.series, lines(id, label, color), 180) : empty(`No ${label.toLowerCase()} in this period.`));
  const t = data.totals;
  return [
    chart("errors", "Errors", "var(--mark)", t.people ? `${whole.format(Math.round((10 * t.errors) / t.people) / 10)} per person` : ""),
    chart("crashes", "Crashes", "var(--mark-2)", t.crashFree == null ? "" : `${whole.format(t.crashFree)}% of people had none`),
    sheet("w5", "Kinds of error", null, bars(Object.entries(kinds).sort((a, b) => b[1] - a[1]).slice(0, 10).map(([k, n]) => [name(k), n]), { unit: ["error", "errors"], none: "No errors in this period." })),
    sheet("w7", "Where errors happen", null, table(["Action", "Kind", "Version", "#Times", "#People"], data.errors.map((e) => [e.action.replace(/_/g, " "), name(e.kind), e.version, e.count, e.people]), "No errors in this period.")),
    sheet("", "Parts that crashed", null, coverage(), table(["Part of the app", "#Times", "#People"], data.crashes.map((c) => [pageName(c.id), c.count, c.people]), data.detailed ? "Nothing crashed in this period." : NEWER)),
  ];
}

const KINDS = [["", "All"], ["problem", "Problems"], ["idea", "Ideas"], ["praise", "Praise"], ["other", "Other"]];
const ICONS = {
  problem: "M12 4 3 20h18zM12 10v4M12 17v.1", idea: "M9 18h6M10 21h4M8.5 15a6 6 0 1 1 7 0c-.6.5-.9 1.2-1 2h-5c-.1-.8-.4-1.5-1-2z",
  praise: "M12 20S4 15 4 9.5A4.3 4.3 0 0 1 12 7a4.3 4.3 0 0 1 8 2.500C20 15 12 20 12 20z", other: "M4 5h16v11H9l-5 4z",
};
function feedbackView() {
  const all = feedback.filter(inRange);
  const list = h("div", {});
  const fillList = () => {
    const words = state.search.trim().toLowerCase();
    const found = all.filter((f) => (!state.kind || f.kind === state.kind) && (!words || `${f.message} ${f.about} ${f.contact}`.toLowerCase().includes(words)));
    list.replaceChildren(...(found.length ? found.map((f) => h("article", { class: "fb" },
      h("div", {}, h("div", { class: `kind ${f.kind}` }, s("svg", { viewBox: "0 0 24 24", "aria-hidden": "true" }, s("path", { d: ICONS[f.kind] || ICONS.other })), name(f.kind)),
        h("div", { class: "meta" }, local.format(new Date(f.at * 1000)))),
      h("div", {}, h("div", { class: "msg" }, f.message),
        f.contact && h("div", { class: "reply" }, `Reply to ${f.contact}`),
        h("div", { class: "meta" }, `${f.about ? `About ${f.about}. ` : ""}Orbital ${f.version} on ${name(f.os)}`))))
      : [empty(all.length ? "No message matches. Try another kind or fewer words." : "No feedback in this period. It arrives here when someone clicks Send on Orbital's Feedback page.")]));
  };
  fillList();
  const kinds = h("div", { class: "segmented", role: "group", "aria-label": "Kind" }, KINDS.map(([id, label]) =>
    h("button", { type: "button", "aria-pressed": String(state.kind === id), onclick: (e) => {
      state.kind = id;
      for (const b of kinds.children) b.setAttribute("aria-pressed", String(b === e.currentTarget));
      fillList();
    } }, label)));
  return [h("section", { class: "sheet" },
    h("div", { class: "fb-tools" }, kinds, h("input", { class: "search", type: "search", placeholder: "Search messages", "aria-label": "Search messages", value: state.search, oninput: (e) => { state.search = e.target.value; fillList(); } })),
    list)];
}

/* ---------- drawing ---------- */
const VIEWS = { overview, usage, people, reliability, feedback: feedbackView };

const retry = () => h("button", { type: "button", class: "primary", onclick: () => load() }, "Try again");
const why = () => (failure.status === 401 ? "You are signed out. Reload the page to sign in again." : failure.status ? `The statistics server answered with an error (${failure.status}). Its log is in journalctl -u orbital-stats.` : "The statistics server didn't answer. Check your connection and that orbital-stats is running.");

let drawn = "";
function draw() {
  hideTip();
  const main = $("main");
  sizes.disconnect();
  if (!data) {
    main.replaceChildren(failure
      ? h("div", { class: "view" }, h("div", { class: "state", role: "alert" }, h("h2", {}, "The numbers didn't load"), h("p", {}, why()), retry()))
      : h("div", { class: "view", "aria-label": "Loading" }, ["380px;grid-column:span 12", "250px;grid-column:span 8", "250px;grid-column:span 4"].map((x) => h("div", { class: "bone", style: `height:${x}` }))));
    return;
  }
  const bar = failure && h("div", { class: "error-bar", role: "alert" }, h("span", {}, `These are the last numbers that loaded. ${why()}`), h("button", { type: "button", class: "link", onclick: () => load() }, "Try again"));
  let content;
  if (!data.people && state.tab !== "feedback") {
    content = [h("div", { class: "state" }, h("h2", {}, "Nothing has arrived yet"), h("p", {}, "The first numbers appear when someone opens a release of Orbital built with this server's address (the ORBITAL_STATS_URL variable on GitHub)."))];
  } else if (!data.activeInRange && state.tab !== "feedback") {
    content = [h("div", { class: "state" }, h("h2", {}, "Nobody used Orbital here"), h("p", {}, "No reports match these dates, version and system."), h("button", { type: "button", class: "primary", onclick: () => set({ preset: "30", version: "", os: "" }, true) }, "Show the last 30 days"))];
  } else content = VIEWS[state.tab]();
  const view = h("div", { class: "view" }, content);
  // Only a change of section enters; new numbers and choices settle in place.
  if (drawn === state.tab) view.style.animation = "none";
  drawn = state.tab;
  main.replaceChildren(...[bar, view].filter(Boolean));
  // Charts need their size: drawn now, so they never show up a moment late.
  for (const plot of main.querySelectorAll(".plot")) plot.redraw?.();
}

/* ---------- theme ---------- */
const prefersLight = matchMedia("(prefers-color-scheme: light)");
const applyTheme = () => { document.documentElement.dataset.theme = saved.get("theme") || (prefersLight.matches ? "light" : "dark"); };
prefersLight.addEventListener("change", applyTheme);
$("theme").addEventListener("click", () => { saved.set("theme", document.documentElement.dataset.theme === "light" ? "dark" : "light"); applyTheme(); });
$("refresh").addEventListener("click", () => load());
addEventListener("hashchange", () => { const id = location.hash.slice(1); if (VIEWS[id] && id !== state.tab) { state.tab = id; drawTabs(); draw(); } });
addEventListener("scroll", hideTip, { passive: true });

applyTheme();
drawTabs();
drawFilters();
draw();
void load();
