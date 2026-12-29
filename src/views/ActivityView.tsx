import { save } from "@tauri-apps/plugin-dialog";
import { ChevronDown, Download, RefreshCw, RotateCcw, Search, ShieldAlert, ShieldCheck, Video } from "lucide-react";
import { Fragment, useEffect, useRef, useState } from "react";
import { api, asApiError, AuditCategory, AuditEvent } from "../lib/api";
import { confirm } from "../components/ui";
import { undoFor } from "../lib/undo";
import { useStore } from "../store";
import { useKept } from "../lib/kept";
import { HostActivity } from "../components/HostActivity";
import { activityBounds, ActivityWhen, WHEN_LABEL } from "../lib/activityRange";

const CATS: (AuditCategory | "all")[] = ["all", "config", "file", "service", "docker", "command", "terminal", "connection", "security", "dns", "uptime", "notify", "agent"];
const CAT_LABEL: Record<string, string> = {
  all: "All", config: "Config", file: "Files", service: "Services", docker: "Docker", command: "Commands",
  terminal: "Terminal", connection: "Sessions", security: "Security", dns: "DNS", uptime: "Uptime", notify: "Alerts sent",
};

const FORMATS = [
  { format: "csv", name: "CSV", hint: "For spreadsheets" },
  { format: "json", name: "JSON", hint: "For scripts; keeps every field" },
] as const;

function ExportMenu({ onPick }: { onPick: (format: "csv" | "json") => void }) {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const away = (e: MouseEvent) => !box.current?.contains(e.target as Node) && setOpen(false);
    const esc = (e: KeyboardEvent) => e.key === "Escape" && setOpen(false);
    window.addEventListener("mousedown", away);
    window.addEventListener("keydown", esc);
    return () => { window.removeEventListener("mousedown", away); window.removeEventListener("keydown", esc); };
  }, [open]);
  return (
    <div className="menu-anchor" ref={box}>
      <button className="btn" aria-haspopup="menu" aria-expanded={open} onClick={() => setOpen(!open)}><Download size={13} /> Export <ChevronDown size={12} /></button>
      {open && (
        <div className="menu flip export-menu" role="menu">
          {FORMATS.map((f) => (
            <button key={f.format} role="menuitem" className="menu-item" onClick={() => { setOpen(false); onPick(f.format); }}>
              <span className="menu-name">{f.name}<small>{f.hint}</small></span>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

/** On a server's Activity tab: Orbital's own log, or what the server itself recorded. */
export function ActivityView({ profileId }: { profileId?: string }) {
  const [source, setSource] = useKept<"orbital" | "server">(`${profileId ?? "all"}:activity:source`, "orbital");
  if (!profileId) return <OrbitalActivity />;
  return (
    <div className="activity-split">
      <div className="activity-source">
        <div className="segmented" aria-label="Show activity from">
          <button className={source === "orbital" ? "on" : ""} onClick={() => setSource("orbital")} title="What was done through Orbital">Orbital</button>
          <button className={source === "server" ? "on" : ""} onClick={() => setSource("server")} title="Sign-ins, sudo and account changes from the server's own records, whoever made them">This server</button>
        </div>
      </div>
      {source === "orbital" ? <OrbitalActivity profileId={profileId} /> : <HostActivity profileId={profileId} />}
    </div>
  );
}

function OrbitalActivity({ profileId }: { profileId?: string }) {
  const toast = useStore((x) => x.toast);
  const sessions = useStore((x) => x.sessions);
  const [events, setEvents] = useState<AuditEvent[]>([]);
  const [cat, setCat] = useKept<AuditCategory | "all">(`${profileId ?? "all"}:activity:cat`, "all");
  const [q, setQ] = useKept(`${profileId ?? "all"}:activity:q`, "");
  const [when, setWhen] = useState<ActivityWhen>("any");
  const [from, setFrom] = useState("");
  const [to, setTo] = useState("");
  const [open, setOpen] = useState<number | null>(null);
  /** Put a change back, after saying in plain words what that will do. */
  async function undo(e: AuditEvent) {
    const u = undoFor(e);
    const sess = Object.values(sessions).find((x) => x.profile.id === e.profileId && !x.lost);
    if (!u || !sess) return;
    const warn = await u.warn?.(sess.info.id) ?? null;
    const ok = await confirm({ title: u.title, body: `${u.body} (on ${sess.profile.name})${warn ? `\n\n${warn}` : ""}`, confirmLabel: u.label, danger: !!warn });
    if (!ok) return;
    try {
      await u.run(sess.info.id);
      toast({ kind: "success", title: "Done", body: `${u.label}: ${e.target}` });
      load();
    } catch (err) {
      toast({ kind: "error", title: "It wasn't undone", body: asApiError(err).message });
    }
  }
  const [verify, setVerify] = useState<{ ok: boolean; checked: number; firstBrokenSeq: number | null } | null>(null);

  const [all, setAll] = useKept("activity:all", false);
  // Only the newest question's answer is shown, however fast the typing.
  const asked = useRef(0);
  const load = () => {
    const n = ++asked.current;
    api
      .auditQuery({ profileId, category: cat === "all" ? undefined : cat, search: q.trim() || undefined, limit: 500, hideRoutine: !all, ...activityBounds(when, from, to) })
      .then((r) => { if (n === asked.current) setEvents(r); })
      .catch(() => {});
  };
  useEffect(() => { load(); }, [cat, q, profileId, when, from, to, all]);
  useEffect(() => { api.auditVerify().then(setVerify).catch(() => {}); }, []);

  async function exportLog(format: "csv" | "json") {
    const path = await save({ defaultPath: `orbital-activity-${new Date().toISOString().slice(0, 10)}.${format}`, title: "Export activity log" });
    if (!path) return;
    try {
      await api.auditExport(format, path);
      toast({ kind: "success", title: "Activity log exported", body: path });
    } catch (e) {
      toast({ kind: "error", title: "Export failed", body: asApiError(e).message });
    }
  }

  return (
    <div className="view">
      <div className="toolbar activity-bar">
        <select className="input" value={cat} onChange={(e) => setCat(e.target.value as any)} aria-label="Category">
          {CATS.map((c) => <option key={c} value={c}>{CAT_LABEL[c]}</option>)}
        </select>
        <select className="input" value={when} onChange={(e) => setWhen(e.target.value as ActivityWhen)} aria-label="When">
          {(Object.keys(WHEN_LABEL) as ActivityWhen[]).map((w) => <option key={w} value={w}>{WHEN_LABEL[w]}</option>)}
        </select>
        {when === "custom" && (
          <>
            <input className="input" type="datetime-local" value={from} max={to || undefined} onChange={(e) => setFrom(e.target.value)} aria-label="From" title="From (this computer's time)" />
            <span className="faint">to</span>
            <input className="input" type="datetime-local" value={to} min={from || undefined} onChange={(e) => setTo(e.target.value)} aria-label="To" title="To (this computer's time); leave empty for now" />
          </>
        )}
        <div className="search"><Search size={14} /><input className="input" placeholder="Search the log" title="Search servers, users, actions, files" autoCapitalize="off" autoCorrect="off" spellCheck={false} value={q} onChange={(e) => setQ(e.target.value)} /></div>
        <span className="spacer" />
        <label className="check" title="Also list server alert and package update entries"><input type="checkbox" checked={all} onChange={(e) => setAll(e.target.checked)} /> Show every activity</label>
        {verify && (verify.ok
          ? <span className="badge ok" title="Every entry's SHA-256 chain was re-computed and matches"><ShieldCheck size={12} /> {verify.checked} entries verified</span>
          : <span className="badge bad"><ShieldAlert size={12} /> Log altered at entry #{verify.firstBrokenSeq}</span>)}
        <button className="icon-btn" aria-label="Terminal recordings" title="Terminal recordings" onClick={() => useStore.getState().setGlobalView("recordings")}><Video size={15} /></button>
        <button className="btn" onClick={() => api.auditVerify().then(setVerify)}>Verify</button>
        <ExportMenu onPick={exportLog} />
        <button className="icon-btn" aria-label="Refresh" onClick={load}><RefreshCw size={14} /></button>
      </div>
      <div className="scroll">
        <table className="table">
          <thead><tr><th>When</th>{!profileId && <th>Server</th>}<th>Action</th><th>Target</th><th>Result</th><th className="num">Time</th></tr></thead>
          <tbody>
            {events.map((e) => (
              <Fragment key={e.seq}>
                <tr className={`click ${open === e.seq ? "sel" : ""}`} onClick={() => setOpen(open === e.seq ? null : e.seq)}>
                  <td className="faint" style={{ whiteSpace: "nowrap" }}>{new Date(e.ts).toLocaleString()}</td>
                  {!profileId && <td className="mono muted" style={{ fontSize: 12 }}>{e.server ?? "—"}</td>}
                  <td className="mono">{e.action}{undoFor(e) && <RotateCcw size={11} className="faint" style={{ marginLeft: 6 }} aria-label="Can be undone" />}</td>
                  <td className="mono muted" style={{ maxWidth: 380, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap", fontSize: 12 }}>{e.target ?? ""}</td>
                  <td>
                    <span className={`badge ${e.outcome === "success" ? "ok" : e.outcome === "denied" ? "amber" : "bad"}`}>
                      {e.outcome === "success" ? "Done" : e.outcome === "denied" ? "Blocked" : "Failed"}{e.exitCode != null && e.exitCode !== 0 ? ` (${e.exitCode})` : ""}
                    </span>
                  </td>
                  <td className="num faint">{e.durationMs != null ? `${e.durationMs} ms` : ""}</td>
                </tr>
                {open === e.seq && (
                  <tr>
                    <td colSpan={profileId ? 5 : 6} style={{ background: "var(--slate-2)" }}>
                      {undoFor(e) && (() => {
                        const u = undoFor(e)!;
                        const connected = Object.values(sessions).some((x) => x.profile.id === e.profileId && !x.lost);
                        return (
                          <div className="undo-row">
                            <button className="btn" disabled={!connected} onClick={() => void undo(e)} title={connected ? u.body : "Connect to this server to undo it"}><RotateCcw size={13} /> {u.label}</button>
                            <span className="faint">{connected ? u.body : "Connect to this server to undo this."}</span>
                          </div>
                        );
                      })()}
                      <dl className="kv" style={{ padding: "4px 0" }}>
                        <dt>Actor</dt><dd>{e.actor} (this computer) as {e.server?.split("@")[0] ?? "—"}</dd>
                        {e.command && <><dt>Command sent</dt><dd className="mono">{e.command}</dd></>}
                        {e.details && <><dt>Details</dt><dd className="mono">{JSON.stringify(e.details, null, 1)}</dd></>}
                        <dt>Entry hash</dt><dd className="mono faint">{e.hash}</dd>
                        <dt>Previous hash</dt><dd className="mono faint">{e.prevHash}</dd>
                      </dl>
                    </td>
                  </tr>
                )}
              </Fragment>
            ))}
          </tbody>
        </table>
        {events.length === 0 && <div className="empty"><p>Nothing recorded{q || cat !== "all" ? " for this filter" : " yet"}. Every change you make on a server will appear here.</p></div>}
      </div>
    </div>
  );
}
