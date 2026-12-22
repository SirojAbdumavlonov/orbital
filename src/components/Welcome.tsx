import { ServerAvatar } from "./ServerAvatar";
import { Bell, BellOff, FileInput, FolderPlus, Loader2, NotebookPen, Plus, FileText, Trash2, UserPlus, Wallet } from "lucide-react";
import { useEffect, useState } from "react";
import { isSsh, SessionState, useStore } from "../store";
import { Profile } from "../lib/api";
import { useHealthMute, useSessionHealth } from "../lib/health";
import { diskForecast, useRangeHistory } from "../lib/metricHistory";
import { label, useRange } from "../lib/range";
import { RangePicker } from "./RangePicker";
import { CompareServers } from "./CompareChart";
import { FleetReportDialog } from "./FleetReport";
import { CostsDialog } from "./Costs";
import { certText, updatesText, useFleet } from "../lib/fleet";
import { noteName, useNotes } from "../lib/notes";
import { Animated, Sparkline } from "./ui";
import { groupTree, type GroupNode } from "../lib/groups";
import { deleteGroup, moveServer, useGroupFolders } from "../lib/groupFolders";
import { HomeGroupDialog } from "./HomeGroupDialog";
import { applyOrder, useServerOrder } from "../lib/serverOrder";
import { TearOff, useTearOff } from "../lib/tearOff";
import { TearGhost } from "./ContextMenu";
import { useTags, withTags } from "../lib/tags";
import { TagFilter } from "./TagFilter";
import { useSettings } from "../lib/settings";
import { duration, relativeTime } from "../lib/format";
// Bundled with the code (not fetched from /logo.svg), so it shows however the page is served.
import logo from "../assets/logo.svg";
import { useOfferSshImport } from "../lib/sshImportable";
import logoLight from "../assets/logo-light.svg";
import { WhatsNewCard } from "./WhatsNew";
import { HomeSummary } from "./HomeSummary";
import { AutoConnectHint } from "./AutoConnectHint";
import { GettingStarted } from "./GettingStarted";

export function Welcome() {
  const offerImport = useOfferSshImport();
  const { profiles, setEditing, setImportingSsh } = useStore();
  const [newGroup, setNewGroup] = useState(false);
  const folders = useGroupFolders((x) => x.folders);
  return (
    <div className="welcome drag" data-tauri-drag-region>
      <div className={`welcome-inner ${profiles.length ? "with-overview" : ""}`} style={{ WebkitAppRegion: "no-drag" } as any}>
        <div className="welcome-head">
          <img className="welcome-logo logo-dark" src={logo} width={56} height={56} alt="Orbital" />
          <img className="welcome-logo logo-light" src={logoLight} width={56} height={56} alt="Orbital" />
          <h1>{profiles.length ? "Pick a server to open" : "Add your first server"}</h1>
          {/* What Orbital does is for a first visit; later the servers come first. */}
          {!profiles.length && (
            <p>
              Browse and edit files, restart services, manage containers and open a shell — over one SSH connection,
              with every change written to a tamper-evident activity log.
            </p>
          )}
          <div className="welcome-actions">
            <button className="btn primary" onClick={() => setEditing("new")}><Plus size={14} /> Add server</button>
            {profiles.length > 0 && <button className="btn" onClick={() => setNewGroup(true)}><FolderPlus size={14} /> New group</button>}
            {offerImport && <button className="btn" onClick={() => setImportingSsh(true)}><FileInput size={14} /> Import from ~/.ssh/config</button>}
          </div>
        </div>
        <GettingStarted />
        <AutoConnectHint />
        {profiles.length > 0 && <Overview />}
        <WhatsNewCard />
        {newGroup && <HomeGroupDialog paths={groupPaths(groupTree(profiles, folders))} onClose={() => { setNewGroup(false); useSettings.getState().set({ homeByGroup: true }); }} />}
      </div>
    </div>
  );
}

const WEEK = { preset: "7d" } as const;

/** Every saved server at a glance: connected ones first with their numbers and anything that needs attention. */
function Overview() {
  const { profiles, sessions } = useStore();
  const [report, setReport] = useState(false);
  const [costs, setCosts] = useState(false);
  const live: Record<string, SessionState> = {};
  for (const x of Object.values(sessions)) if (!x.lost) live[x.profile.id] = x;
  const byGroup = useSettings((x) => x.homeByGroup);
  const setPref = useSettings((x) => x.set);
  const tagsBy = useTags((x) => x.byProfile);
  const chosenTags = useTags((x) => x.chosen);
  const order = useServerOrder((x) => x.order);
  const list = withTags([...profiles], tagsBy, chosenTags).sort((a, b) => Number(!!live[b.id]) - Number(!!live[a.id]) || when(b) - when(a) || a.name.localeCompare(b.name));
  const folders = useGroupFolders((x) => x.folders);
  const tree = groupTree(applyOrder(list, order), folders);
  const sections = flatten(tree);
  /** The group being filled or added inside: its path, and which of the two. */
  const [asked, setAsked] = useState<{ path: string; inside: boolean } | null>(null);
  // Drag a tile onto another one in its group to put it there, or onto another group to move it.
  const reorder = useTearOff(".overview", null, "y", (id, over, after) => {
    if (over.startsWith("group:")) return void moveServer(id, over.slice(6));
    const g = sections.find(({ node }) => node.servers.some((p) => p.id === id));
    if (g) useServerOrder.getState().move(g.node.servers.map((p) => p.id), id, over, after);
  });
  return (
    <div className="overview">
      <div className="overview-head">
        <span className="faint overview-title">Your servers · {Object.keys(live).length} of {profiles.length} connected</span>
        {(folders.length > 0 || profiles.some((p) => p.groupName?.trim())) && (
          <div className="segmented" role="group" aria-label="How servers are listed">
            <button className={!byGroup ? "on" : ""} title="One list, connected servers first" onClick={() => setPref({ homeByGroup: false })}>All</button>
            <button className={byGroup ? "on" : ""} title="Servers under their group names, as in the sidebar" onClick={() => setPref({ homeByGroup: true })}>Groups</button>
          </div>
        )}
        <button className="btn ghost" title="What each server costs a month, and which ones you hardly use" onClick={() => setCosts(true)}><Wallet size={13} /> Costs…</button>
        <button className="btn ghost" title="All servers in one table, to save as CSV or Markdown" onClick={() => setReport(true)}><FileText size={13} /> Report…</button>
        <RangePicker />
      </div>
      <TagFilter />
      <HomeSummary list={list} live={live} />
      {byGroup ? (
        sections.map(({ node, depth }) => (
          <section
            key={node.path || "none"}
            className={`overview-group ${reorder.ghost?.over?.id === `group:${node.path}` ? "drop-into" : ""}`}
            style={{ marginLeft: depth * 18 }}
            data-drop-group={node.path}
          >
            <h4 className="overview-group-name">
              {node.name} <span className="faint">{node.servers.filter((p) => live[p.id]).length}/{node.servers.length}</span>
              {node.path && (
                <span className="group-tools">
                  <button className="icon-btn" aria-label={`Choose servers in ${node.name}`} title="Choose its servers" onClick={() => setAsked({ path: node.path, inside: false })}><UserPlus size={13} /></button>
                  <button className="icon-btn" aria-label={`New group inside ${node.name}`} title="New group inside this one" onClick={() => setAsked({ path: node.path, inside: true })}><FolderPlus size={13} /></button>
                  <button className="icon-btn" aria-label={`Delete group ${node.name}`} title="Delete the group; its servers are kept" onClick={() => void deleteGroup(node.path)}><Trash2 size={13} /></button>
                </span>
              )}
            </h4>
            <Animated className="overview-grid tiles">
              {node.servers.map((p) => <ServerTile key={p.id} p={p} s={live[p.id]} group={`in:${node.path}`} drag={reorder} />)}
            </Animated>
            {node.path && node.servers.length === 0 && node.children.length === 0 && <p className="faint group-empty">Drag a server here.</p>}
          </section>
        ))
      ) : (
        <Animated className="overview-grid">
          {list.map((p) => <ServerCard key={p.id} p={p} s={live[p.id]} />)}
        </Animated>
      )}
      <TearGhost ghost={reorder.ghost} label={reorder.ghost ? profiles.find((x) => x.id === reorder.ghost!.id)?.name ?? "" : ""} />
      <CompareServers profiles={list} />
      {report && <FleetReportDialog onClose={() => setReport(false)} />}
      {costs && <CostsDialog onClose={() => setCosts(false)} />}
      {asked && <HomeGroupDialog group={asked.inside ? undefined : asked.path} inside={asked.inside ? asked.path : ""} paths={groupPaths(tree)} onClose={() => setAsked(null)} />}
    </div>
  );
}

/** Every group in reading order, with how deep it sits. */
function flatten(nodes: GroupNode[], depth = 0): { node: GroupNode; depth: number }[] {
  return nodes.flatMap((node) => [{ node, depth }, ...flatten(node.children, depth + 1)]);
}

const groupPaths = (tree: GroupNode[]) => flatten(tree).map((x) => x.node.path).filter(Boolean);

/** A server as a small tile, for the Groups view: name, address and whether it is connected. */
function ServerTile({ p, s, group, drag }: { p: Profile; s?: SessionState; group: string; drag: TearOff }) {
  const { connect, connecting } = useStore();
  const h = useSessionHealth(s?.info.id);
  const level = s ? h.level : "off";
  const over = drag.ghost?.over?.id === p.id ? (drag.ghost.over.after ? "drop-after" : "drop-before") : "";
  return (
    <button
      className={`server-tile ${level} ${drag.ghost?.id === p.id ? "dragging" : ""} ${over}`}
      data-tear-id={p.id}
      data-order-group={group}
      data-order-dir="x"
      {...drag.handlers}
      onClick={() => connect(p.id)}
      title={`${s ? "Open" : "Connect to"} ${p.name}. Drag onto another server to change the order.`}
    >
      <ServerAvatar name={p.name} colour={p.color}>{s && <span className={`dot live health-${h.level}`} />}</ServerAvatar>
      <span className="server-card-name">
        <b>{p.name}</b>
        <span className="mono faint server-card-addr">{p.protocol === "s3" ? p.host : `${p.username}@${p.host}`}</span>
      </span>
      {connecting[p.id] && <Loader2 size={13} className="spin faint" />}
    </button>
  );
}

function ServerCard({ p, s }: { p: Profile; s?: SessionState }) {
  const { connect, connecting } = useStore();
  const h = useSessionHealth(s?.info.id);
  const muted = useHealthMute((x) => x.muted.includes(p.id));
  const kept = useNotes((x) => x.byProfile[p.id]);
  useEffect(() => { void useNotes.getState().load(p.id).catch(() => {}); }, [p.id]);
  const notes = (kept ?? []).filter((n) => n.title.trim() || n.text.trim());
  const m = s?.metrics[s.metrics.length - 1];
  const th = useSettings((x) => x.thresholds);
  const disk = m?.disks.filter((d) => d.totalBytes > 64 * 1024 * 1024 && !/^(tmpfs|devtmpfs|overlay|squashfs)$/.test(d.fsType)).sort((a, b) => b.usedPercent - a.usedPercent)[0];
  const mem = m && m.memTotal ? Math.round(((m.memTotal - m.memAvailable) / m.memTotal) * 100) : null;
  const level = s ? h.level : "off";
  const fleet = useFleet((f) => f.updates[p.id]);
  const upd = updatesText(fleet);
  const cert = certText(useFleet((f) => f.certs[p.id]));
  // CPU over the shared date range, and where the fullest disk is heading over the last week.
  const range = useRange((x) => x.range);
  const trend = (useRangeHistory(p.id, 80)?.points ?? []).map((x) => x.cpu ?? 0);
  const week = useRangeHistory(p.id, 200, WEEK);
  const full = week ? diskForecast(week.points) : null;
  return (
    <button className={`server-card ${level}`} onClick={() => connect(p.id)} title={s ? `Open ${p.name}` : `Connect to ${p.name}`}>
      <div className="server-card-head">
        <ServerAvatar name={p.name} colour={p.color}>{s && <span className={`dot live health-${h.level}`} />}</ServerAvatar>
        <span className="server-card-name">
          <b>{p.name}</b>
          <span className="mono faint server-card-addr">{p.protocol === "s3" ? p.host : `${p.username}@${p.host}`}</span>
        </span>
        {connecting[p.id] && <Loader2 size={13} className="spin faint" />}
        {notes.length > 0 && <span className="card-note" title={`Notes: ${notes.slice(0, 3).map(noteName).join(", ")}`}><NotebookPen size={12} /></span>}
        <span
          role="button"
          tabIndex={0}
          className={`card-mute ${muted ? "on" : ""}`}
          aria-label={muted ? `Turn ${p.name}'s health alerts back on` : `Mute ${p.name}'s health alerts`}
          title={muted ? "Health alerts are muted for this server; click to turn them back on" : "Mute health alerts for this server"}
          onClick={(e) => { e.stopPropagation(); useHealthMute.getState().toggle(p.id); }}
          onKeyDown={(e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); e.stopPropagation(); useHealthMute.getState().toggle(p.id); } }}
        >
          {muted ? <BellOff size={13} /> : <Bell size={13} />}
        </span>
      </div>
      {s && isSsh(s) && m ? (
        <div className="server-card-stats">
          <span><small>CPU</small>{m.cpuPercent === null ? "…" : `${Math.round(m.cpuPercent)}%`}<Meter value={m.cpuPercent} /></span>
          <span><small>Memory</small>{mem === null ? "…" : `${mem}%`}<Meter value={mem} warn={th.memWarn} bad={th.memBad} /></span>
          <span><small>Disk{disk ? ` ${disk.mount}` : ""}</small>{disk ? `${Math.round(disk.usedPercent)}%` : "…"}<Meter value={disk?.usedPercent ?? null} warn={th.diskWarn} bad={th.diskBad} /></span>
          <span><small>Up</small>{duration(m.uptimeSecs)}</span>
        </div>
      ) : (
        <span className="faint server-card-note">
          {s ? (isSsh(s) ? "Connected · reading…" : "Connected (file storage)") : p.lastConnectedAt ? `Not connected · last opened ${relativeTime(when(p) / 1000)}` : "Not connected yet"}
        </span>
      )}
      {trend.length > 1 && (
        <div className="server-card-trend" title={`CPU, ${label(range).toLowerCase()}`}><Sparkline values={trend} width={200} height={22} fluid /></div>
      )}
      {full !== null && full < 30 && (
        <span className={`server-card-forecast ${full < 7 ? "warn" : ""}`} title="At last week's pace (a straight line through the fullest disk's use)">
          Disk full in ~{full < 2 ? `${Math.max(1, Math.round(full * 24))} h` : `${Math.round(full)} days`}
        </span>
      )}
      {s && upd && (
        <span
          role="button"
          tabIndex={0}
          className={`server-card-updates ${fleet?.security || fleet?.reboot ? "warn" : ""}`}
          title="Open the Updates tab"
          onClick={(e) => { e.stopPropagation(); useStore.getState().setActive(s.info.id); useStore.getState().openTool(s.info.id, "updates"); }}
          onKeyDown={(e) => { if (e.key === "Enter") { e.stopPropagation(); useStore.getState().setActive(s.info.id); useStore.getState().openTool(s.info.id, "updates"); } }}
        >{upd}</span>
      )}
      {s && cert && (
        <span
          role="button"
          tabIndex={0}
          className="server-card-updates warn"
          title="Open HTTPS certificates"
          onClick={(e) => { e.stopPropagation(); useStore.getState().setActive(s.info.id); useStore.getState().openTool(s.info.id, "certbot"); }}
          onKeyDown={(e) => { if (e.key === "Enter") { e.stopPropagation(); useStore.getState().setActive(s.info.id); useStore.getState().openTool(s.info.id, "certbot"); } }}
        >{cert}</span>
      )}
      {s && (h.level === "warn" || h.level === "bad") && (
        <div className={`server-card-reasons ${h.level}`}>{h.reasons.slice(0, 3).map((r) => <span key={r}>{r}</span>)}</div>
      )}
    </button>
  );
}

/** A thin bar under a number, in the health colours once it passes your thresholds. */
function Meter({ value, warn, bad }: { value: number | null; warn?: number; bad?: number }) {
  const v = Math.min(100, Math.max(0, value ?? 0));
  const tone = bad !== undefined && v >= bad ? "bad" : warn !== undefined && v >= warn ? "warn" : "";
  return <i className={`meter ${tone}`} aria-hidden="true"><i style={{ transform: `scaleX(${v / 100})` }} /></i>;
}

const when = (p: Profile) => (p.lastConnectedAt ? Date.parse(p.lastConnectedAt) : 0);
