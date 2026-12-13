import { ArrowDownLeft, ArrowUpRight, Copy, Globe, RefreshCw, Search } from "lucide-react";
import { useMemo, useState } from "react";
import { PaneClose } from "../components/PaneClose";
import { DrawerClose, Skeleton } from "../components/ui";
import { api, TrafficConnection, TrafficReport, TrafficRequest } from "../lib/api";
import { bytes } from "../lib/format";
import { useKept } from "../lib/kept";
import { useRemote } from "../lib/remote";
import { asCurl, ConnectionFilter, filterConnections, filterRequests, NO_FILTER, RequestFilter, statusClass, tally, UNKNOWN_HOST } from "../lib/requestFilter";
import { SessionState, useStore } from "../store";

// Requests: what asked this server for what (from its web servers' access logs:
// site, address, method, path, status, size, with the raw line), and the TCP
// connections open now, in and out, with the program and the remote name.

const SHOWN = 300;
const WITHIN: [number, string][] = [[0, "Everything read"], [3600, "Last hour"], [86400, "Last 24 hours"], [7 * 86400, "Last 7 days"]];
const CLASSES = ["2xx", "3xx", "4xx", "5xx"];

const when = (r: TrafficRequest) => (r.ts != null ? new Date(r.ts * 1000).toLocaleString([], { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit", second: "2-digit" }) : r.time);

export function RequestsView({ s }: { s: SessionState }) {
  const sid = s.info.id;
  const [mode, setMode] = useKept<"in" | "conns">(`${sid}:requests:mode`, "in");
  const { data, error, loading, reload } = useRemote<TrafficReport>(() => api.traffic(sid), [sid]);
  return (
    <div className="view">
      <div className="toolbar view-toolbar">
        <div className="segmented">
          <button className={mode === "in" ? "on" : ""} onClick={() => setMode("in")}>Web requests{data ? ` · ${data.requests.length}` : ""}</button>
          <button className={mode === "conns" ? "on" : ""} onClick={() => setMode("conns")}>Connections{data ? ` · ${data.connections.length}` : ""}</button>
        </div>
        <span className="faint" style={{ fontSize: 12.5 }}>What reaches {s.profile.name}, and what it reaches out to.</span>
        <span className="spacer" />
        <button className="icon-btn" aria-label="Refresh" onClick={() => void reload()}><RefreshCw size={14} className={loading ? "spin" : ""} /></button>
      </div>
      {error && <div className="alert" style={{ margin: 16 }}>{error.message}</div>}
      {!data && !error && <Skeleton />}
      {data && (mode === "in" ? <Incoming sid={sid} data={data} /> : <Connections data={data} />)}
    </div>
  );
}

function Incoming({ sid, data }: { sid: string; data: TrafficReport }) {
  const toast = useStore((x) => x.toast);
  const [f, setF] = useKept<RequestFilter>(`${sid}:requests:filter`, NO_FILTER);
  const [sel, setSel] = useState<TrafficRequest | null>(null);
  const [all, setAll] = useState(false);
  const set = (p: Partial<RequestFilter>) => { setF({ ...f, ...p }); setAll(false); };
  const shown = useMemo(() => filterRequests(data.requests, f), [data.requests, f]);
  const hosts = useMemo(() => tally(data.requests, (r) => r.host || UNKNOWN_HOST), [data.requests]);
  const ips = useMemo(() => tally(shown, (r) => r.ip).slice(0, 8), [shown]);
  const methods = useMemo(() => tally(data.requests, (r) => r.method).filter((m) => m.key), [data.requests]);
  const filtered = JSON.stringify(f) !== JSON.stringify(NO_FILTER);
  const copy = (text: string, what: string) => navigator.clipboard.writeText(text).then(() => toast({ kind: "success", title: `${what} copied` }), () => toast({ kind: "error", title: "Couldn't copy" }));

  if (data.sources.length === 0) {
    return (
      <div className="empty"><div>
        <h3>No web server access logs found</h3>
        <p>Orbital looks for nginx, Apache, Caddy and Traefik access logs in /var/log, and for containers running them. If yours writes elsewhere, open it in Logs, or follow it there.</p>
      </div></div>
    );
  }
  return (
    <>
      <div className="toolbar view-toolbar req-filters">
        <select className="input" aria-label="Site" value={f.host} onChange={(e) => set({ host: e.target.value })}>
          <option value="">All sites ({data.requests.length})</option>
          {hosts.map((h) => <option key={h.key} value={h.key}>{h.key} ({h.count})</option>)}
        </select>
        <div className="search"><Globe size={14} /><input className="input mono" placeholder="Address, e.g. 203.0.113." value={f.ip} onChange={(e) => set({ ip: e.target.value })} spellCheck={false} /></div>
        <div className="segmented" aria-label="Status">
          {CLASSES.map((c) => <button key={c} className={f.classes.includes(c) ? "on" : ""} onClick={() => set({ classes: f.classes.includes(c) ? f.classes.filter((x) => x !== c) : [...f.classes, c] })}>{c}</button>)}
        </div>
        <select className="input" aria-label="Method" value={f.method} onChange={(e) => set({ method: e.target.value })}>
          <option value="">Any method</option>
          {methods.map((m) => <option key={m.key} value={m.key}>{m.key}</option>)}
        </select>
        <select className="input" aria-label="Time" value={f.withinSecs} onChange={(e) => set({ withinSecs: Number(e.target.value) })}>
          {WITHIN.map(([v, l]) => <option key={v} value={v}>{l}</option>)}
        </select>
        <div className="search"><Search size={14} /><input className="input" placeholder="Path, referer or browser" value={f.text} onChange={(e) => set({ text: e.target.value })} /></div>
        {filtered && <button className="btn" onClick={() => setF(NO_FILTER)}>Clear filters</button>}
        <span className="spacer" />
        <span className="faint">{shown.length} of {data.requests.length}{data.truncated ? "+" : ""}</span>
      </div>
      <div className={`split ${sel ? "" : "no-drawer"}`}>
        <div className="scroll">
          <div className="req-top">
            <div><span className="faint">Busiest addresses here:</span> {ips.map((x) => <button key={x.key} className="chip mono" title="Show only this address" onClick={() => set({ ip: x.key })}>{x.key} · {x.count}</button>)}</div>
          </div>
          <table className="table req-table">
            <thead><tr><th>Time</th><th>Address</th><th>Site</th><th>Request</th><th className="num">Status</th><th className="num">Size</th></tr></thead>
            <tbody>
              {shown.length === 0 && <tr><td colSpan={6} className="faint">{filtered ? "Nothing matches these filters." : "Nothing in the logs yet."}</td></tr>}
              {(all ? shown : shown.slice(0, SHOWN)).map((r, i) => (
                <tr key={`${r.source}:${r.ts}:${i}`} className={`click ${sel === r ? "sel" : ""}`} onClick={() => setSel(r)}>
                  <td className="nowrap faint">{when(r)}</td>
                  <td className="mono">{r.ip}</td>
                  <td className="mono muted">{r.host || "—"}</td>
                  <td className="mono req-path" title={r.path}><b>{r.method || "?"}</b> {r.path}</td>
                  <td className="num"><span className={r.status >= 500 ? "bad-text" : r.status >= 400 ? "warn-text" : ""}>{r.status}</span></td>
                  <td className="num faint">{bytes(r.bytes)}</td>
                </tr>
              ))}
            </tbody>
          </table>
          {!all && shown.length > SHOWN && <div style={{ padding: 12 }}><button className="btn" onClick={() => setAll(true)}>Show all {shown.length}</button></div>}
          <p className="faint req-note">Read from {data.sources.map((x) => `${x.path.replace(/^\/var\/log\//, "")} (${x.lines})`).join(", ")}. Access logs record the request line and the answer's status and size; headers and bodies aren't logged, and HTTPS is encrypted on the wire. A site shows "—" when the log doesn't say which one it is.</p>
        </div>
        {sel && (
          <aside className="drawer">
            <PaneClose />
            <div className="drawer-head">
              <h3 className="mono" style={{ wordBreak: "break-all" }}>{sel.method || "?"} {sel.path}</h3>
              <div className="muted">{sel.status} · {when(sel)}</div>
              <DrawerClose onClose={() => setSel(null)} />
            </div>
            <div className="section-title">Request</div>
            <dl className="kv">
              <dt>From</dt><dd className="mono">{sel.ip}</dd>
              <dt>Site</dt><dd className="mono">{sel.host || "not in the log"}</dd>
              <dt>Method</dt><dd className="mono">{sel.method || "(not a valid request line)"}</dd>
              <dt>Path</dt><dd className="mono">{sel.path}</dd>
              {sel.protocol && <><dt>Protocol</dt><dd className="mono">{sel.protocol}</dd></>}
              {sel.user && <><dt>User</dt><dd className="mono">{sel.user}</dd></>}
              {sel.referer && <><dt>Referer</dt><dd className="mono">{sel.referer}</dd></>}
              {sel.agent && <><dt>Browser</dt><dd className="mono">{sel.agent}</dd></>}
            </dl>
            <div className="section-title">Response</div>
            <dl className="kv">
              <dt>Status</dt><dd className="mono">{sel.status} ({statusClass(sel.status)})</dd>
              <dt>Size</dt><dd>{bytes(sel.bytes)} ({sel.bytes} bytes)</dd>
              <dt>Time</dt><dd>{sel.time}</dd>
              <dt>Logged in</dt><dd className="mono">{sel.source}</dd>
            </dl>
            <div className="section-title">As logged</div>
            <pre className="mono req-raw">{sel.raw}</pre>
            <div className="actions">
              <button className="btn" onClick={() => void copy(sel.raw, "The log line")}><Copy size={13} /> Copy line</button>
              <button className="btn" onClick={() => void copy(asCurl(sel), "curl command")}><Copy size={13} /> Copy as curl</button>
              <button className="btn" onClick={() => set({ ip: sel.ip })}>Only this address</button>
              {sel.host && <button className="btn" onClick={() => set({ host: sel.host })}>Only this site</button>}
            </div>
          </aside>
        )}
      </div>
    </>
  );
}

function Connections({ data }: { data: TrafficReport }) {
  const [f, setF] = useKept<ConnectionFilter>("requests:conns", { direction: "", text: "", hideLocal: true });
  const shown = useMemo(() => filterConnections(data.connections, f), [data.connections, f]);
  const byRemote = useMemo(() => tally(shown, (c) => c.name || c.remote).slice(0, 8), [shown]);
  return (
    <>
      <div className="toolbar view-toolbar req-filters">
        <div className="segmented" aria-label="Direction">
          {([["", "All"], ["in", "Incoming"], ["out", "Outgoing"]] as const).map(([v, l]) => <button key={v} className={f.direction === v ? "on" : ""} onClick={() => setF({ ...f, direction: v })}>{l}</button>)}
        </div>
        <div className="search"><Search size={14} /><input className="input" placeholder="Address, name, program or port" value={f.text} onChange={(e) => setF({ ...f, text: e.target.value })} /></div>
        <label className="check" style={{ alignItems: "center" }}><input type="checkbox" checked={f.hideLocal} onChange={(e) => setF({ ...f, hideLocal: e.target.checked })} /><span>Hide this machine's own</span></label>
        <span className="spacer" />
        <span className="faint">{shown.length} of {data.connections.length}</span>
      </div>
      <div className="scroll">
        <div className="req-top">
          <div><span className="faint">Most connections:</span> {byRemote.map((x) => <button key={x.key} className="chip mono" title="Show only this" onClick={() => setF({ ...f, text: x.key })}>{x.key} · {x.count}</button>)}</div>
        </div>
        <table className="table req-table">
          <thead><tr><th></th><th>Remote</th><th>Name</th><th className="num">Port</th><th>Program</th><th className="num">Local port</th></tr></thead>
          <tbody>
            {shown.length === 0 && <tr><td colSpan={6} className="faint">No connections match.</td></tr>}
            {shown.map((c: TrafficConnection, i) => (
              <tr key={i}>
                <td title={c.direction === "in" ? "Incoming: connected to a port here" : "Outgoing: this server connected out"}>{c.direction === "in" ? <ArrowDownLeft size={14} /> : <ArrowUpRight size={14} />}</td>
                <td className="mono">{c.remote}</td>
                <td className="mono muted">{c.name || "—"}</td>
                <td className="num mono">{c.remotePort}</td>
                <td className="mono">{c.process || <span className="faint">—</span>}</td>
                <td className="num mono faint">{c.localPort}</td>
              </tr>
            ))}
          </tbody>
        </table>
        <p className="faint req-note">Open TCP connections now. Names come from the server's reverse DNS lookup (many addresses have none). Programs are shown only when Orbital can use sudo here.</p>
      </div>
    </>
  );
}
