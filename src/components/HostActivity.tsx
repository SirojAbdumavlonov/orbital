import { RefreshCw, Search } from "lucide-react";
import { Fragment, useEffect, useRef, useState } from "react";
import { api, asApiError, HostLog, KeyAudit } from "../lib/api";
import { countBad, filterHost, HOST_HOURS, HOST_KINDS, HostKind, keyNames, keyText } from "../lib/hostLog";
import { useKept } from "../lib/kept";
import { useStore } from "../store";
import { Skeleton } from "./ui";

/**
 * Activity → This server: sign-ins, sudo, account and key-file changes from the
 * server's own records, including what nobody did through Orbital. Read-only.
 */
export function HostActivity({ profileId }: { profileId: string }) {
  const session = useStore((s) => Object.values(s.sessions).find((x) => x.profile.id === profileId && !x.lost));
  const sid = session?.info.id;
  const [kind, setKind] = useKept<HostKind>(`${profileId}:host:kind`, "all");
  const [hours, setHours] = useKept(`${profileId}:host:hours`, 168);
  const [onlyBad, setOnlyBad] = useKept(`${profileId}:host:bad`, false);
  const [q, setQ] = useKept(`${profileId}:host:q`, "");
  const [log, setLog] = useState<HostLog | null>(null);
  const [keys, setKeys] = useState<KeyAudit | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [open, setOpen] = useState<number | null>(null);
  const asked = useRef(0);

  const load = () => {
    if (!sid) return;
    const n = ++asked.current;
    setBusy(true);
    setError(null);
    // The key list only names the keys in the sign-ins; the log is what matters.
    api.keyAudit(sid).then((k) => n === asked.current && setKeys(k)).catch(() => n === asked.current && setKeys(null));
    api
      .hostLog(sid, hours)
      .then((r) => { if (n === asked.current) { setLog(r); setBusy(false); } })
      .catch((e) => { if (n === asked.current) { setError(asApiError(e).message); setBusy(false); } });
  };
  useEffect(() => { load(); }, [sid, hours]);

  if (!sid) {
    return <div className="empty"><p>Connect to this server to read its own sign-in and sudo records. This part of the log is read from the server, not from Orbital.</p></div>;
  }
  const names = keyNames(keys);
  const shown = log ? filterHost(log.events, kind, onlyBad, q) : [];
  const bad = log ? countBad(log.events) : 0;

  return (
    <div className="view">
      <div className="toolbar activity-bar">
        <select className="input" value={kind} onChange={(e) => setKind(e.target.value as HostKind)} aria-label="Kind">
          {HOST_KINDS.map((k) => <option key={k.id} value={k.id}>{k.label}</option>)}
        </select>
        <select className="input" value={hours} onChange={(e) => setHours(Number(e.target.value))} aria-label="How far back">
          {HOST_HOURS.map((h) => <option key={h.hours} value={h.hours}>{h.label}</option>)}
        </select>
        <div className="search"><Search size={14} /><input className="input" placeholder="Search users, addresses, commands" autoCapitalize="off" autoCorrect="off" spellCheck={false} value={q} onChange={(e) => setQ(e.target.value)} /></div>
        <span className="spacer" />
        <label className="check" title="Only what looks like trouble: a sign-in from an address that was guessing passwords, a root password login, a failed sudo, a new administrator"><input type="checkbox" checked={onlyBad} onChange={(e) => setOnlyBad(e.target.checked)} /> Only what needs a look{bad ? ` (${bad})` : ""}</label>
        <button className="icon-btn" aria-label="Refresh" onClick={load}><RefreshCw size={14} className={busy ? "spin" : ""} /></button>
      </div>
      {log?.partial && (
        <div className="notice">Orbital can't read this server's records with the account it signs in as, so most of this is missing. An account with sudo rights, or one in the <span className="mono">adm</span> or <span className="mono">systemd-journal</span> group, can read them.</div>
      )}
      {error && <div className="notice bad-text">{error}</div>}
      <div className="scroll">
        {!log && !error && <Skeleton />}
        {log && (
          <table className="table">
            <thead><tr><th>When</th><th>What</th><th>Who</th><th>Key</th></tr></thead>
            <tbody>
              {shown.map((e, i) => {
                const k = keyText(e.key, names, !!keys?.complete);
                return (
                  <Fragment key={`${e.t}:${i}`}>
                    <tr className={`click ${open === i ? "sel" : ""}`} onClick={() => setOpen(open === i ? null : i)}>
                      <td className="faint" style={{ whiteSpace: "nowrap" }}>{new Date(e.t * 1000).toLocaleString([], { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" })}</td>
                      <td style={{ maxWidth: 340 }}>
                        <div className="mono" style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap", fontSize: 12.5 }} title={e.title}>
                          {e.bad && <span className="badge amber" style={{ marginRight: 8 }}>Look</span>}{e.title}
                        </div>
                      </td>
                      <td className="mono muted" style={{ fontSize: 12 }}>{[e.user, e.address].filter(Boolean).join(" · ")}</td>
                      <td style={{ maxWidth: 220 }}>
                        {k.text && (
                          <div className="mono" style={{ fontSize: 12, display: "flex", gap: 6, alignItems: "center", minWidth: 0 }}>
                            {k.unknown && <span className="badge bad" style={{ flex: "none" }} title="No account allows this key now">not allowed now</span>}
                            <span className="muted" style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }} title={e.key ?? undefined}>{k.text}</span>
                          </div>
                        )}
                      </td>
                    </tr>
                    {open === i && (
                      <tr>
                        <td colSpan={4} style={{ background: "var(--slate-2)" }}>
                          <dl className="kv" style={{ padding: "4px 0" }}>
                            <dt>Title</dt><dd className="mono">{e.title}</dd>
                            {e.detail && <><dt>Details</dt><dd className="mono">{e.detail}</dd></>}
                            {e.address && <><dt>Address</dt><dd className="mono">{e.address}</dd></>}
                            {e.key && <><dt>Key</dt><dd className="mono">{e.key}</dd></>}
                          </dl>
                        </td>
                      </tr>
                    )}
                  </Fragment>
                );
              })}
            </tbody>
          </table>
        )}
        {log && shown.length === 0 && <div className="empty"><p>{log.events.length ? "Nothing matches this filter." : log.partial ? "Nothing could be read." : "Nothing in this time. Sign-ins, sudo and account changes on the server appear here."}</p></div>}
        {log && <p className="faint" style={{ padding: "8px 14px", fontSize: 12 }}>Read from the server's own {log.source === "auth.log" ? "auth log" : "journal"}, not from Orbital's log. Passwords and tokens in sudo commands are hidden.</p>}
      </div>
    </div>
  );
}
