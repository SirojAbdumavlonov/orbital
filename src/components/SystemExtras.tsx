import { Network, Timer, Trash2 } from "lucide-react";
import { useState } from "react";
import { api, asApiError, HostEntry } from "../lib/api";
import { useRemote } from "../lib/remote";
import { SessionState, useStore } from "../store";
import { confirm } from "./ui";

/** Names the server resolves by itself, from /etc/hosts. */
export function HostsCard({ s }: { s: SessionState }) {
  const sid = s.info.id;
  const toast = useStore((x) => x.toast);
  const { data, setData, error } = useRemote(() => api.hostEntries(sid), [sid]);
  const [address, setAddress] = useState("");
  const [names, setNames] = useState("");
  const [busy, setBusy] = useState(false);

  async function change(call: () => Promise<HostEntry[]>, done: string) {
    setBusy(true);
    try {
      setData(await call());
      toast({ kind: "success", title: done });
      return true;
    } catch (e) {
      toast({ kind: "error", title: "Nothing was changed", body: asApiError(e).message.replace(/^Invalid input: /, "") });
      return false;
    } finally {
      setBusy(false);
    }
  }
  async function add() {
    if (await change(() => api.addHostEntry(sid, address, names), "Added to /etc/hosts")) {
      setAddress("");
      setNames("");
    }
  }
  async function remove(h: HostEntry) {
    if (await confirm({ title: `Remove ${h.names[0]} from /etc/hosts?`, body: "The server then asks DNS for this name again.", confirmLabel: "Remove", danger: true })) void change(() => api.removeHostEntry(sid, h.line), "Removed from /etc/hosts");
  }

  return (
    <section className="system-card">
      <h4><Network size={14} /> Hosts file</h4>
      {error && <p className="bad-text">{error.message}</p>}
      <div className="hosts-list">
        {data?.map((h) => (
          <div key={h.line} className="hosts-row">
            <span className="mono">{h.address}</span>
            <span className="mono faint">{h.names.join(" ")}</span>
            {h.fixed ? <span /> : <button className="icon-btn" aria-label={`Remove ${h.names[0]}`} disabled={busy} onClick={() => void remove(h)}><Trash2 size={13} /></button>}
          </div>
        ))}
      </div>
      <div className="row">
        <input className="input mono" aria-label="IP address" placeholder="203.0.113.7" value={address} onChange={(e) => setAddress(e.target.value)} />
        <input className="input mono" aria-label="Names" placeholder="db db.internal" value={names} onChange={(e) => setNames(e.target.value)} onKeyDown={(e) => e.key === "Enter" && address.trim() && names.trim() && void add()} />
        <button className="btn" disabled={busy || !address.trim() || !names.trim()} onClick={() => void add()}>Add</button>
      </div>
      <p>The server uses these before DNS. The lines for localhost and its own name can't be removed here.</p>
    </section>
  );
}

/** How long the last start took, and what took longest. */
export function BootCard({ s }: { s: SessionState }) {
  const { data } = useRemote(() => api.bootTime(s.info.id), [s.info.id]);
  if (!data || (!data.summary && data.slowest.length === 0)) return null;
  return (
    <section className="system-card">
      <h4><Timer size={14} /> Boot time</h4>
      {data.summary && <div className="mono">{data.summary}</div>}
      <div className="hosts-list">
        {data.slowest.map((u) => (
          <div key={u.unit} className="boot-row"><span className="mono faint">{u.unit}</span><span className="mono">{u.time}</span></div>
        ))}
      </div>
      <p>The slowest units of the last start. They can run side by side, so the times don't add up.</p>
    </section>
  );
}
