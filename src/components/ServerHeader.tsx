import { useWindowSelected } from "../lib/onScreen";
import { pushMetrics, useLastMetrics, useMetricsOf } from "../lib/liveMetrics";
import { closing } from "../lib/closing";
import { okToCloseTab } from "../lib/closeGuard";
import { AppWindow, Archive, History, DatabaseZap, BellRing, X as CloseIcon, Unplug, Bot, Layers, LogIn, NotebookPen, HardDrive, PackageCheck, Stethoscope, ArrowLeftRight, Rocket, ScrollText, Users as UsersIcon, KeyRound, Radar, Download, ListTree, PackageSearch, Settings2, ShieldHalf, Waypoints, GitCompareArrows, CircleCheckBig, Sparkles } from "lucide-react";
import { AREAS, Area, areaOfCategory, suggestTools, TOOL_AREA } from "../lib/toolAreas";
import { moveInGrid } from "../lib/gridKeys";
import { useFailed, useSessionHealth } from "../lib/health";
import { rebootNow } from "../lib/reboot";
import { ServerAvatar } from "./ServerAvatar";
import { metricsDelay } from "../lib/polling";
import { Activity, Boxes, Cable, ChevronDown, ChevronLeft, ChevronRight, Clock, Cpu, Database, FolderTree, Gauge, Globe, ListChecks, LockKeyhole, Network, PanelRightClose, PanelRightOpen, Plus, Power, RefreshCw, ShieldCheck, SquareTerminal, Undo2, X } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { api, asApiError, DetectedTool, InstallOption } from "../lib/api";
import { runJob, useRunningJob } from "../lib/jobs";
import { withSafetyOverride } from "../lib/remote";
import { bytes, duration } from "../lib/format";
import { useSettings } from "../lib/settings";
import { paneHidden, usePanes } from "../lib/panes";
import { FavouriteAdd, FavouriteBar } from "./Favourites";
import { KEYS } from "../lib/platform";
import { openServerWindow } from "../lib/windows";
import { Point, useTearOff } from "../lib/tearOff";
import { openContextMenu, openMenuFrom, TearGhost, useMenuOpen } from "./ContextMenu";
import { orderTabs, tabsOver, useTabOrder } from "../lib/tabStrip";
import { ALWAYS_TOOLS, DEDICATED_TOOLS, isSsh, SessionState, Tab, useStore, useStoreKeys } from "../store";
import { PROTOCOL_NAMES } from "./ProfileDialog";
import { Animated, confirm, LiveNumber, Modal, Sparkline, StateDot } from "./ui";

const TABS: { id: Tab; label: string; icon: typeof Gauge }[] = [
  { id: "files", label: "Files", icon: FolderTree },
  { id: "monitor", label: "Monitor", icon: Gauge },
  { id: "terminal", label: "Terminal", icon: SquareTerminal },
  { id: "services", label: "Services", icon: ListChecks },
  { id: "activity", label: "Activity", icon: Activity },
];

const CATEGORY_ICON: Record<string, typeof Gauge> = {
  "Web server": Globe, "Load balancer": Network, Containers: Boxes, Database, Runtime: Cpu, Access: ShieldCheck, Scheduling: Clock, Certificates: LockKeyhole,
  "Process manager": ListChecks, System: Clock, Network: Cable, Monitoring: Activity,
};
export const toolIcon = (t?: DetectedTool) => (t && CATEGORY_ICON[t.category]) || Boxes;

/** Tabs that exist on every server, with no detected software behind them. */
export const builtinHint = (id: string) => BUILTIN[id]?.hint;
const BUILTIN: Record<string, { name: string; hint: string; icon: typeof Gauge }> = {
  setup: { name: "Set up server", hint: "A checklist for a new server: updates, keys, firewall, Fail2ban, hardening, alerts", icon: ShieldCheck },
  timeline: { name: "Timeline", hint: "What happened before something broke: changes, updates, failures, restarts and spikes", icon: History },
  checkup: { name: "Checkup", hint: "What needs attention on this server, and how to fix it", icon: Stethoscope },
  alerts: { name: "Server alerts", hint: "Telegram alerts sent by the server itself, even while Orbital is closed", icon: BellRing },
  agent: { name: "Telegram bot", hint: "Services, containers, logs and restart from Telegram buttons; optionally ask an AI", icon: Bot },
  cleanup: { name: "Disk cleanup", hint: "Free space: old journal, package cache, Docker leftovers", icon: HardDrive },
  updates: { name: "Updates", hint: "Install package and security updates; reboot", icon: PackageCheck },
  deploy: { name: "Deploy", hint: "Pull, build and restart your app; roll back", icon: Rocket },
  logs: { name: "Logs", hint: "Follow a log live, or find a word or error in the journal and /var/log", icon: ScrollText },
  tunnels: { name: "Port forwarding", hint: "Use a server port (or a container on 127.0.0.1) at localhost here", icon: ArrowLeftRight },
  ports: { name: "Open ports", hint: "What listens where, and who can reach it", icon: Cable },
  requests: { name: "Requests", hint: "Who is asking this server for what: web requests by site and address, and its open connections", icon: Waypoints },
  logins: { name: "Logins", hint: "Who is signed in, recent sign-ins and failed SSH attempts (ban attackers)", icon: LogIn },
  stacks: { name: "Compose stacks", hint: "Docker Compose projects: create, deploy, pull and redeploy, logs", icon: Layers },
  notes: { name: "Notes", hint: "Your notes about this server: what runs where, how to deploy, who to call", icon: NotebookPen },
  caches: { name: "Caches", hint: "Redis and Memcached in one place: memory, hit rate, settings, flush", icon: DatabaseZap },
  backups: { name: "Backups", hint: "Back up folders and databases on a schedule, keep the last few, restore", icon: Archive },
  network: { name: "Network check", hint: "Can the server reach a host, port or URL? Ping, DNS, port, HTTP, traceroute; interfaces and routes", icon: Radar },
  sudo: { name: "Sudo rules", hint: "Who may run what as root; add rules checked by visudo", icon: ShieldHalf },
  users: { name: "Users", hint: "Accounts, groups, sudo and SSH keys", icon: UsersIcon },
  sshkeys: { name: "SSH keys", hint: "Who can sign in with a key; make and install keys", icon: KeyRound },
  secaudit: { name: "Security audit", hint: "Scan for root accounts, setuid programs, open files, exposed databases", icon: ShieldCheck },
  processes: { name: "Processes", hint: "Every process as a tree; stop, kill, pause, change priority", icon: ListTree },
  disks: { name: "Disks", hint: "Devices, partitions, space and inodes, fstab, disk health (SMART)", icon: HardDrive },
  packages: { name: "Packages", hint: "What's installed; search, install and remove software (apt/dnf)", icon: PackageSearch },
  compare: { name: "Compare servers", hint: "What is different from another of your servers: versions, packages, ports, services, websites", icon: GitCompareArrows },
  whydown: { name: "Why is it down?", hint: "Type a website: Orbital checks DNS, the certificate, the firewall, nginx and the app, and says what is wrong", icon: Stethoscope },
  statuspage: { name: "Status page", hint: "A public page that shows whether your websites are working, with 90 days of history", icon: CircleCheckBig },
  aisessions: { name: "AI sessions", hint: "Claude Code, Codex and others working on this server; they go on when you disconnect", icon: Sparkles },
  confighistory: { name: "Config history", hint: "Every config file Orbital has kept earlier versions of: compare with now, put one back", icon: History },
  system: { name: "System", hint: "Server name, time zone and keeping the clock in sync", icon: Settings2 },
  kernel: { name: "Kernel tuning", hint: "sysctl settings with recommendations for servers; apply in one step", icon: Cpu },
};
export const tabName = (id: string, t?: DetectedTool) => t?.name ?? BUILTIN[id]?.name ?? (id === "docker" ? "Docker" : id);

/** The tools that can be chosen: not those still fading out (auto-animate takes them out of the flow). */
const liveCards = (root: Element | null) =>
  [...(root?.querySelectorAll<HTMLButtonElement>("button.picker-card:not(:disabled)") ?? [])].filter((c) => !c.closest('[style*="position: absolute"]'));

/**
 * The "+" at the end of the tab strip: a window listing everything that can
 * open as a tab here, the software found on this server and the tools every
 * server has, searchable and scrollable.
 */
function AddToolMenu({ s }: { s: SessionState }) {
  const { openTool, detectTools } = useStoreKeys("openTool", "detectTools");
  const [open, setOpen] = useState(false);
  const [refreshing, setRefreshing] = useState(false);
  const [q, setQ] = useState("");
  const [area, setArea] = useState<Area | "all">("all");
  const failed = useFailed((f) => f.bySession[s.info.id]?.length ?? 0);
  const [installable, setInstallable] = useState<InstallOption[]>([]);
  const [installing, setInstalling] = useState<string | null>(null);
  useEffect(() => { if (open && installable.length === 0) api.installOptions().then(setInstallable).catch(() => {}); }, [open]);
  const refresh = async () => {
    setRefreshing(true);
    await detectTools(s.info.id);
    setRefreshing(false);
  };
  // Only software Orbital has something to show for: its own view, or config and log files it found.
  const found = (s.tools ?? []).filter((t) => !s.toolTabs.includes(t.id) && t.id !== "redis" && t.id !== "memcached" && (DEDICATED_TOOLS.includes(t.id) || t.paths.length > 0));
  // Tools that need something on the server are offered only when it's there.
  const [compose, setCompose] = useState<boolean | null>(null);
  const hasDocker = !!s.info.dockerVersion || !!s.tools?.some((t) => t.id === "docker");
  useEffect(() => {
    if (open && hasDocker && isSsh(s)) api.dockerPlugins(s.info.id).then((p) => setCompose(p.compose), () => setCompose(null));
  }, [open, hasDocker]);
  // `docker` there is Podman's: Compose can't be added to it.
  const podman = !!s.tools?.some((t) => t.id === "docker" && t.name === "Podman");
  const missing = (id: string) =>
    (id === "stacks" && !(hasDocker && compose !== false)) || (id === "deploy" && s.tools !== null && !s.tools.some((t) => t.id === "git"));
  const builtin = ALWAYS_TOOLS.filter((id) => !s.toolTabs.includes(id) && !missing(id));
  const words = q.toLowerCase().split(/\s+/).filter(Boolean);
  const hit = (...texts: string[]) => words.every((w) => texts.some((t) => t.toLowerCase().includes(w)));
  const foundShown = found.filter((t) => hit(t.name, t.category, t.id));
  const builtinShown = builtin.filter((id) => hit(BUILTIN[id].name, BUILTIN[id].hint, id));
  const pick = (id: string) => {
    openTool(s.info.id, id);
    setOpen(false);
    setQ("");
  };
  // Supported software that isn't on this server (in a container counts as there).
  const tryShown = isSsh(s) && s.tools !== null
    ? installable.filter((o) => !(s.tools ?? []).some((t) => t.id === o.id || (t.id === "docker" && o.id === "podman")) && hit(o.name, o.category, o.hint, o.id))
    : [];
  async function install(o: InstallOption) {
    const ok = await confirm({
      title: `Install ${o.name} on ${s.profile.name}?`,
      body: `From the server's own package repositories (apt: ${o.apt.join(" ")}; dnf: ${o.dnf.join(" ")}), then started${o.id === "ufw" || o.id === "firewalld" ? " (it stays off until you turn it on in its tab)" : ""}. It takes a minute or two; you can keep working.`,
      confirmLabel: "Install",
    });
    if (!ok) return;
    setInstalling(o.id);
    try {
      const done = await withSafetyOverride(
        (force) => runJob((p) => api.installSoftware(s.info.id, o.id, force, p), { key: `install:${s.info.id}:${o.id}`, title: `Installing ${o.name}`, sid: s.info.id, done: () => `${o.name} is installed on ${s.profile.name}` }),
        `${o.name} needs port 80`,
      );
      if (done) {
        await detectTools(s.info.id);
        pick(o.id === "podman" ? "docker" : o.id);
      }
    } catch {
      // The job reports the error.
    } finally {
      setInstalling(null);
    }
  }
  async function addCompose() {
    setInstalling("compose");
    try {
      const p = await runJob((on) => api.installDockerPlugins(s.info.id, on), { key: `install:${s.info.id}:compose`, title: "Installing Docker Compose", sid: s.info.id, done: () => `Docker Compose is installed on ${s.profile.name}` });
      setCompose(p.compose);
    } catch {
      // The job reports the error.
    } finally {
      setInstalling(null);
    }
  }
  const last = useLastMetrics(s.info.id);
  const realDisks = (last?.disks ?? []).filter((d) => d.totalBytes > 0 && !/^(tmpfs|devtmpfs|overlay|squashfs)$/.test(d.fsType));
  const suggestions = q || area !== "all" ? [] : suggestTools({
    open: s.toolTabs,
    found: (s.tools ?? []).map((t) => t.id),
    diskPct: realDisks.length ? Math.max(...realDisks.map((d) => d.usedPercent)) : null,
    memPct: last && last.memTotal ? (last.memUsed / last.memTotal) * 100 : null,
    load: last && last.cores ? last.load[0] / last.cores : null,
    failedServices: failed,
  }).filter((x) => BUILTIN[x.id] || (s.tools ?? []).some((t) => t.id === x.id));
  const inArea = (a: Area) => area === "all" || area === a;
  const foundInArea = foundShown.filter((t) => inArea(areaOfCategory(t.category)) && !suggestions.some((x) => x.id === t.id));
  const builtinByArea = AREAS.map((a) => ({ ...a, ids: builtinShown.filter((id) => (TOOL_AREA[id] ?? "more") === a.id && inArea(a.id) && !suggestions.some((x) => x.id === id)) })).filter((a) => a.ids.length);
  const first = suggestions[0]?.id ?? foundInArea[0]?.id ?? builtinByArea[0]?.ids[0];
  /** Arrow keys move between the tools; up from the first row goes back to the search. */
  const moveFocus = (e: React.KeyboardEvent<HTMLDivElement>) => {
    if (!e.key.startsWith("Arrow")) return;
    const cards = liveCards(e.currentTarget);
    const at = cards.indexOf(document.activeElement as HTMLButtonElement);
    if (at < 0) return;
    e.preventDefault();
    const to = moveInGrid(cards.map((c) => c.getBoundingClientRect()), at, e.key);
    if (to !== null) cards[to].focus();
    else if (e.key === "ArrowUp") e.currentTarget.closest(".modal")?.querySelector<HTMLInputElement>(".picker-search input")?.focus();
  };
  const card = (id: string, why?: string) => {
    const t = (s.tools ?? []).find((x) => x.id === id);
    const b = BUILTIN[id];
    const Icon = t ? toolIcon(t) : b.icon;
    return (
      <button key={id} className={`picker-card ${why ? "suggested" : ""} ${q && id === first ? "first" : ""}`} data-area={t ? areaOfCategory(t.category) : TOOL_AREA[id] ?? "more"} onClick={() => pick(id)}>
        <span className="picker-icon"><Icon size={16} /></span>
        <span className="picker-text"><b>{t?.name ?? b.name}</b><small>{why ?? t?.category ?? b.hint}</small></span>
        {t && <StateDot state={t.running ? "running" : "inactive"} label={t.running ? "running" : "stopped"} />}
      </button>
    );
  };
  return (
    <>
      <button className="tab tab-add" aria-label="Add a tab for software on this server" aria-haspopup="dialog" title="Add a tab" onClick={() => { setOpen(true); refresh(); }}>
        <Plus size={15} />
      </button>
      {open && (
        <Modal title="Add a tab" subtitle={<>Tools for <b>{s.profile.name}</b>: what Orbital found on it, and what every server has.</>} wide onClose={() => { setOpen(false); setQ(""); }}>
          <div className="picker-search">
            <input
              className="input" autoFocus placeholder="Search: docker, logs, firewall, database…" value={q} onChange={(e) => setQ(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && first) return pick(first);
                if (e.key !== "ArrowDown") return;
                e.preventDefault();
                liveCards(e.currentTarget.closest(".modal"))[0]?.focus();
              }}
            />
            <button className="icon-btn" aria-label="Look again" title="Look for software again" onClick={refresh}><RefreshCw size={14} className={refreshing ? "spin" : ""} /></button>
          </div>
          <div className="segmented picker-areas" aria-label="Show tools for">
            <button className={area === "all" ? "on" : ""} onClick={() => setArea("all")}>All</button>
            {AREAS.map((x) => <button key={x.id} className={area === x.id ? "on" : ""} onClick={() => setArea(x.id)}><i className="area-dot" data-area={x.id} />{x.label}</button>)}
          </div>
          <div className="picker-keys" onKeyDown={moveFocus}>
          <Animated className="picker">
            {suggestions.length > 0 && <div key="suggested-title" className="picker-title">Suggested for {s.profile.name}</div>}
            {suggestions.length > 0 && <Animated key="suggested" className="picker-grid">{suggestions.map((x) => card(x.id, x.why))}</Animated>}
            <div key="found-title" className="picker-title">Found on this server{s.tools === null ? " · looking…" : ""}</div>
            {s.tools !== null && foundInArea.length === 0 && (
              <div key="found-none" className="faint picker-empty">{q || area !== "all" ? "Nothing found on this server matches." : s.tools.length === 0 ? "Nothing Orbital recognises yet." : "Everything found is already open."}</div>
            )}
            <Animated key="found" className="picker-grid">{foundInArea.map((t) => card(t.id))}</Animated>
            {tryShown.length > 0 && area === "all" && <div key="try-title" className="picker-title">You may try <span className="faint">· not on this server yet; Orbital installs and starts it</span></div>}
            {tryShown.length > 0 && area === "all" && (
              <Animated key="try" className="picker-grid">
                {tryShown.map((o) => (
                  <InstallCard key={o.id} sid={s.info.id} o={o} busy={!!installing} onInstall={() => install(o)} />
                ))}
              </Animated>
            )}
            {hasDocker && !podman && compose === false && area === "all" && !q && (
              <div key="compose" className="notice">Compose stacks and Apps need Docker Compose. <button className="btn" disabled={!!installing} onClick={() => void addCompose()}>Install Docker Compose</button></div>
            )}
            {builtinByArea.map((a) => (
              <div key={a.id}>
                <div className="picker-title">{a.label}</div>
                <Animated className="picker-grid">{a.ids.map((id) => card(id))}</Animated>
              </div>
            ))}
            {builtinByArea.length === 0 && foundInArea.length === 0 && suggestions.length === 0 && <div key="none" className="faint picker-empty">{q ? `Nothing matches "${q}".` : "All of these are open."}</div>}
          </Animated>
          </div>
          <p className="picker-hint faint"><kbd>↓</kbd> <kbd>↑</kbd> <kbd>←</kbd> <kbd>→</kbd> <span>to choose</span> <kbd>Enter</kbd> <span>to open</span></p>
        </Modal>
      )}
    </>
  );
}

/** Polls metrics for every open session (faster for the one in view). */
export function useMetricsPoller(s: SessionState, visible: boolean) {
  const patch = useStore((x) => x.patch);
  const ssh = isSsh(s);
  useEffect(() => {
    // File-storage connections have no server to measure.
    if (!ssh) return;
    let stop = false;
    let timer: number;
    const tick = async () => {
      try {
        pushMetrics(s.info.id, await api.metrics(s.info.id));
      } catch (e) {
        const err = asApiError(e);
        if (err.kind === "NotConnected") {
          // The header says so, and it reconnects while you look at it (store.ts, `watchLost`).
          patch(s.info.id, { lost: true });
          return;
        }
      }
      if (!stop) timer = window.setTimeout(tick, metricsDelay(visible, document.visibilityState === "hidden", useSettings.getState().refreshSecs, Object.keys(useStore.getState().sessions).length));
    };
    tick();
    // Back from a hidden window: fresh numbers now, not after the slow wait.
    const onShow = () => {
      if (document.visibilityState === "visible" && !stop) {
        clearTimeout(timer);
        void tick();
      }
    };
    document.addEventListener("visibilitychange", onShow);
    return () => {
      stop = true;
      clearTimeout(timer);
      document.removeEventListener("visibilitychange", onShow);
    };
  }, [s.info.id, visible]);
}

/** The parts of the header that follow the measurements, on their own: a new sample redraws these few numbers and nothing else. */
function SystemLine({ sid }: { sid: string }) {
  const last = useLastMetrics(sid);
  return <>{last ? `  ·  ${last.osName}  ·  up ${duration(last.uptimeSecs)}` : ""}</>;
}

function LiveLoad({ sid }: { sid: string }) {
  const samples = useMetricsOf(sid).slice(-40);
  const last = samples[samples.length - 1];
  const cpuHist = samples.map((m) => m.cpuPercent ?? 0);
  const memHist = samples.map((m) => (m.memTotal ? (m.memUsed / m.memTotal) * 100 : 0));
  return (
    <div className="signal" aria-label="Live server load">
      <div className="signal-item" title={last?.cpuModel}>
        <b><LiveNumber value={last?.cpuPercent} suffix="%" /></b>
        <Sparkline values={cpuHist} />
        <span>CPU · {last?.cores ?? "–"} cores</span>
      </div>
      <div className="signal-item">
        <b><LiveNumber value={last?.memTotal ? (last.memUsed / last.memTotal) * 100 : null} suffix="%" /></b>
        <Sparkline values={memHist} />
        <span title="Used by programs, of the memory Linux can use">Memory · {last ? `${bytes(last.memUsed)} of ${bytes(last.memTotal, 0)}` : "–"}</span>
      </div>
      <div className="signal-item">
        <b><LiveNumber value={last?.load[0]} decimals={2} /></b>
        <span style={{ gridRow: "span 2" }}>Load 1m</span>
      </div>
    </div>
  );
}

/** What the "more" button takes from the row (`.tab-more` and its gap). */
const MORE_WIDTH = 52;

/** The tabs that don't fit in the row now, measured: by the width of the window, the language and what else is in the row. */
function useTabsOver(strip: React.RefObject<HTMLDivElement | null>, tabs: string[], selected: string): string[] {
  const [over, setOver] = useState<string[]>([]);
  const key = tabs.join(" ");
  useLayoutEffect(() => {
    const el = strip.current;
    const row = el?.parentElement;
    if (!el || !row) return;
    const measure = () => {
      const buttons = [...el.querySelectorAll<HTMLElement>(":scope > .tab")];
      // Not on screen (another server is), so there is nothing to measure.
      if (!row.clientWidth) return;
      const css = getComputedStyle(row);
      const own = getComputedStyle(el);
      const beside = [...row.children].filter((c) => c !== el && !c.classList.contains("tab-more")) as HTMLElement[];
      const gap = parseFloat(css.columnGap) || 0;
      const room = row.clientWidth - parseFloat(css.paddingLeft) - parseFloat(css.paddingRight)
        - beside.reduce((n, c) => n + c.offsetWidth + gap, 0)
        - (el.offsetWidth - el.clientWidth) - parseFloat(own.paddingLeft) - parseFloat(own.paddingRight);
      const at = tabsOver(buttons.map((b) => b.offsetWidth), Math.floor(room), MORE_WIDTH, parseFloat(own.columnGap) || 0, tabs.indexOf(selected));
      setOver((was) => (was.length === at.length && at.every((i, n) => tabs[i] === was[n]) ? was : at.map((i) => tabs[i])));
    };
    measure();
    const watch = new ResizeObserver(measure);
    watch.observe(row);
    [...el.children, ...row.children].forEach((c) => c !== el && watch.observe(c));
    return () => watch.disconnect();
  }, [key, selected]);
  // Tabs closed since the last measure aren't waiting anywhere.
  return over.filter((t) => tabs.includes(t) && t !== selected);
}

export function ServerHeader({ s, hasPane }: { s: SessionState; hasPane?: boolean }) {
  const { setTab, order, sessions, active, setActive, disconnect, closeTool, reconnect } = useStoreKeys("setTab", "order", "sessions", "active", "setActive", "disconnect", "closeTool", "reconnect");
  const selected = useWindowSelected();
  const strip = useRef<HTMLDivElement>(null);
  const moreRef = useRef<HTMLButtonElement>(null);
  const moreOpen = useMenuOpen(moreRef);
  const tabOrder = useTabOrder((x) => x.order);
  const tabs = orderTabs([
    ...TABS.map((t) => t.id).filter((id) => (!isSsh(s) ? id === "files" || id === "activity" : id !== "services" || s.info.hasSystemd)),
    ...s.toolTabs.map((id) => `tool:${id}`),
  ], tabOrder);
  const over = useTabsOver(strip, tabs, s.tab);

  // A tab opens in its own window (same connection) when dragged away from the
  // row, like a browser tab, or from its right-click menu. A torn-off tool tab
  // moves there; the fixed tabs stay here too.
  const inWindow = (sid: string, tab: string, at?: Point, move = false) => {
    const target = sessions[sid];
    if (!target) return;
    void openServerWindow(sid, tab, target.profile.name, at)
      .then(() => { if (move && tab.startsWith("tool:")) closeTool(sid, tab.slice(5)); })
      .catch((e) => useStore.getState().toast({ kind: "error", title: "Couldn't open a window", body: asApiError(e).message }));
  };
  // Dropped on another tab, it moves there.
  const tabTear = useTearOff(".tabs", (tab, at) => inWindow(s.info.id, tab, at, true), "y", (tab, to, after) => useTabOrder.getState().move(tabs, tab, to, after));
  const chipTear = useTearOff(".session-strip", (sid, at) => inWindow(sid, sessions[sid]?.tab ?? "files", at));
  const tabMenu = (e: React.MouseEvent, tab: string, toolId?: string) => openContextMenu(e, [
    { label: "Open in new window", icon: AppWindow, run: () => inWindow(s.info.id, tab) },
    ...(tabs[0] !== tab ? [{ label: "Move left", icon: ChevronLeft, run: () => useTabOrder.getState().move(tabs, tab, tabs[tabs.indexOf(tab) - 1], false) }] : []),
    ...(tabs[tabs.length - 1] !== tab ? [{ label: "Move right", icon: ChevronRight, run: () => useTabOrder.getState().move(tabs, tab, tabs[tabs.indexOf(tab) + 1], true) }] : []),
    ...(tabOrder.length ? [{ label: "Usual order of tabs", icon: Undo2, run: () => useTabOrder.getState().reset() }] : []),
    ...(toolId ? [{ label: "Close tab", icon: CloseIcon, run: () => void okToCloseTab("tool", tabLabel(`tool:${toolId}`)).then((ok) => ok && closing(() => closeTool(s.info.id, toolId))) }] : []),
  ]);
  const tabLabel = (tab: string) => {
    if (!tab.startsWith("tool:")) return TABS.find((t) => t.id === tab)?.label ?? tab;
    const id = tab.slice(5);
    return tabName(id, s.tools?.find((t) => t.id === id));
  };
  const tabIcon = (tab: string) => {
    const id = tab.slice(5);
    return TABS.find((t) => t.id === tab)?.icon ?? BUILTIN[id]?.icon ?? toolIcon(s.tools?.find((t) => t.id === id));
  };

  return (
    <header className="header">
      {order.length > 1 && (
        <div className="session-strip drag" data-tauri-drag-region>
          {/* Its own scroll area, so many servers scroll here instead of sliding under the window buttons. */}
          <div className="session-chips" data-tauri-drag-region>
          {order.map((id) => (
            <div key={id} className={`session-chip ${id === active ? "on" : ""}`} onClick={() => setActive(id)} data-tear-id={id} {...chipTear.handlers}
              onContextMenu={(e) => openContextMenu(e, [
                { label: "Open in new window", icon: AppWindow, run: () => inWindow(id, sessions[id].tab ?? "files") },
                { label: "Disconnect", icon: Unplug, danger: true, run: () => disconnect(id) },
              ])}>
              {sessions[id].profile.name}
              <button className="icon-btn" style={{ width: 20, height: 20 }} aria-label="Disconnect" onClick={(e) => { e.stopPropagation(); disconnect(id); }}>
                <X size={12} />
              </button>
            </div>
          ))}
          </div>
        </div>
      )}
      <div className="header-top drag" data-tauri-drag-region>
        <ServerAvatar name={s.profile.name} colour={s.profile.color} />
        <div className="header-title" data-tauri-drag-region>
          <span className="header-name" data-tauri-drag-region>
            <strong>{s.profile.name}</strong>
            {isSsh(s) && !s.lost && <HealthPill sid={s.info.id} />}
          </span>
          <small className="selectable">
            {s.info.label}
            {s.info.via.length > 0 ? `  ·  via ${s.info.via.map((v) => v.replace(/:22$/, "")).join(" → ")}` : ""}
            <SystemLine sid={s.info.id} />
          </small>
        </div>
        {s.lost ? (
          <div className="signal">
            {selected && !s.needsUser
              ? <span className="badge warn" role="status">Reconnecting…</span>
              : <span className="badge bad">Disconnected</span>}
            <button className="btn primary" onClick={() => void reconnect(s.info.id)}>Reconnect</button>
          </div>
        ) : !isSsh(s) ? (
          <div className="signal">
            <span className="badge">{PROTOCOL_NAMES[s.info.protocol]}</span>
          </div>
        ) : (
          s.tab !== "monitor" && <LiveLoad sid={s.info.id} />
        )}
        {isSsh(s) && !s.lost && (
          <div className="header-actions">
            <button className="btn" title="Restart the server (asks first)" onClick={() => void rebootNow(s)}><Power size={14} />Restart</button>
            <button className="btn primary" onClick={() => setTab(s.info.id, "terminal")}><SquareTerminal size={14} />Open terminal</button>
          </div>
        )}
      </div>
      {s.stale && !s.lost && (
        <div className="stale-bar" role="status">
          <span>Server settings changed. Reconnect to use them.</span>
          <span className="spacer" />
          <button className="btn primary" onClick={() => reconnect(s.info.id)}>Reconnect</button>
        </div>
      )}
      <FavouriteBar s={s} />
      <nav className="tabs" role="tablist">
        <div className="tab-scroll" ref={strip}>
        {tabs.map((tab) => {
          const id = tab.startsWith("tool:") ? tab.slice(5) : null;
          const Icon = tabIcon(tab);
          const drop = tabTear.ghost?.over?.id === tab ? (tabTear.ghost.over.after ? "drop-after" : "drop-before") : "";
          return (
            <button key={tab} role="tab" aria-selected={s.tab === tab} aria-hidden={over.includes(tab) || undefined}
              className={`tab ${s.tab === tab ? "on" : ""} ${over.includes(tab) ? "over" : ""} ${tabTear.ghost?.id === tab ? "dragging" : ""} ${drop}`}
              onClick={() => setTab(s.info.id, tab as Tab)}
              data-tear-id={tab} data-order-group="tabs" data-order-dir="x" {...tabTear.handlers} onContextMenu={(e) => tabMenu(e, tab, id ?? undefined)}>
              <Icon size={15} />
              {tabLabel(tab)}
              {tab === "terminal" && s.terminals.length > 0 && <span className="count">{s.terminals.length}</span>}
              {tab === "files" && s.files.some((f) => f.content !== f.original) && <span className="count">●</span>}
              {id && (
                <span className="tab-close" role="button" aria-label={`Close ${tabLabel(tab)} tab`} title="Close tab" onClick={(e) => { e.stopPropagation(); void okToCloseTab("tool", tabLabel(tab)).then((ok) => ok && closing(() => closeTool(s.info.id, id))); }}>
                  <X size={11} />
                </span>
              )}
            </button>
          );
        })}
        </div>
        {over.length > 0 && (
          <button ref={moreRef} className="tab-more" title="Tabs that don't fit in the row" aria-label={`${over.length} more tabs`} aria-haspopup="menu" aria-expanded={moreOpen}
            onClick={(e) => openMenuFrom(e.currentTarget, over.map((tab) => ({ label: tabLabel(tab), icon: tabIcon(tab), run: () => setTab(s.info.id, tab as Tab) })))}>
            {over.length}<ChevronDown size={13} />
          </button>
        )}
        {isSsh(s) && <AddToolMenu s={s} />}
        <span className="tabs-end">
          <FavouriteAdd s={s} />
          {hasPane && <PaneToggle tab={s.tab} />}
        </span>
      </nav>
      <TearGhost ghost={tabTear.ghost} label={tabTear.ghost ? tabLabel(tabTear.ghost.id) : ""} />
      <TearGhost ghost={chipTear.ghost} label={chipTear.ghost ? sessions[chipTear.ghost.id]?.profile.name ?? "" : ""} />
    </header>
  );
}

/** One word for how the server is doing, beside its name (the reasons are its tooltip). */
function HealthPill({ sid }: { sid: string }) {
  const h = useSessionHealth(sid);
  if (h.level === "unknown") return null;
  return (
    <span className={`pill ${h.level}`} title={h.reasons.join("\n") || undefined}>
      {h.level === "ok" ? "Healthy" : h.level === "bad" ? "Needs attention" : "Worth a look"}
    </span>
  );
}

/** Hides or shows the tab's right-hand pane (Files' editor, a list's details panel); remembered per tab. */
function PaneToggle({ tab }: { tab: string }) {
  const hidden = usePanes((p) => paneHidden(p, tab));
  const what = tab === "files" ? "editor" : "details panel";
  return (
    <button
      className={`icon-btn pane-toggle ${hidden ? "on" : ""}`}
      aria-label={hidden ? `Show the ${what}` : `Hide the ${what}`}
      aria-pressed={hidden}
      title={`${hidden ? "Show" : "Hide"} the ${what} (${KEYS.pane})`}
      onClick={() => usePanes.getState().toggle(tab)}
    >
      {hidden ? <PanelRightOpen size={15} /> : <PanelRightClose size={15} />}
    </button>
  );
}

/** A "You may try" card; while it installs, a ring fills with the install's progress. */
function InstallCard({ sid, o, busy, onInstall }: { sid: string; o: InstallOption; busy: boolean; onInstall: () => void }) {
  const job = useRunningJob(`install:${sid}:${o.id}`);
  const pct = job?.percent ?? 0;
  return (
    <button className="picker-card try" disabled={busy || !!job} onClick={onInstall} title={job ? job.last ?? `Installing ${o.name}…` : `Install ${o.name} (${o.apt.join(" ")})`}>
      {job ? <ProgressRing percent={pct} label={`Installing ${o.name}`} /> : <Download size={17} />}
      <span className="picker-text"><b>{o.name}</b><small>{o.hint}</small></span>
      <span className="badge">{job ? `${pct}%` : "Install"}</span>
    </button>
  );
}

/** A small ring that fills clockwise from the top as `percent` grows. */
export function ProgressRing({ percent, size = 18, label }: { percent: number; size?: number; label: string }) {
  const r = (size - 3) / 2;
  const c = 2 * Math.PI * r;
  const p = Math.max(0, Math.min(100, percent));
  return (
    <svg className="progress-ring" width={size} height={size} viewBox={`0 0 ${size} ${size}`} role="progressbar" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(p)}>
      <circle className="progress-ring-track" cx={size / 2} cy={size / 2} r={r} />
      <circle className="progress-ring-fill" cx={size / 2} cy={size / 2} r={r} strokeDasharray={c} strokeDashoffset={c * (1 - p / 100)} transform={`rotate(-90 ${size / 2} ${size / 2})`} />
    </svg>
  );
}
