import { Plus, Power, RefreshCw, ShieldAlert, ShieldCheck, Trash2 } from "lucide-react";
import { useState } from "react";
import { confirm, Modal, Rows, Skeleton } from "../components/ui";
import { Why } from "../components/Why";
import { api, asApiError, type FirewalldRule, type FirewalldStatus } from "../lib/api";
import { type FirewalldRow, shownZones, zoneDefault, zoneRows } from "../lib/firewall";
import { useRemote, withSafetyOverride } from "../lib/remote";
import { SessionState, useStoreKeys } from "../store";

const PRESETS = ["ssh", "http", "https", "postgresql", "mysql"];

const HINT: Record<FirewalldRule["action"], string> = {
  allow: "Let the traffic through.",
  drop: "Drop it silently.",
  reject: "Refuse it, so the other side knows at once.",
};

function RuleDialog({ st, onClose, onSave }: { st: FirewalldStatus; onClose: () => void; onSave: (r: FirewalldRule) => Promise<boolean> }) {
  const [r, setR] = useState<FirewalldRule>({ zone: st.outsideZone, action: "allow", service: null, port: "", protocol: "tcp", address: null });
  const [target, setTarget] = useState<"port" | "service">("port");
  const [anywhere, setAnywhere] = useState(true);
  const [busy, setBusy] = useState(false);
  const set = (p: Partial<FirewalldRule>) => setR((x) => ({ ...x, ...p }));
  const save = async () => {
    setBusy(true);
    const ok = await onSave({
      ...r,
      port: target === "port" ? r.port : null,
      service: target === "service" ? r.service : null,
      address: anywhere ? null : (r.address ?? "").trim() || null,
    });
    setBusy(false);
    if (ok) onClose();
  };
  const zones = shownZones(st);
  return (
    <Modal title="Add a rule" subtitle="Rules that refuse traffic go before the ones that allow it." onClose={onClose}
      footer={<><button className="btn" onClick={onClose}>Cancel</button><button className="btn primary" disabled={busy || (target === "port" ? !r.port?.trim() : !r.service) || (!anywhere && !r.address?.trim())} onClick={save}>{busy ? "Saving…" : "Save rule"}</button></>}>
      <div className="form">
        <div className="chips">
          {PRESETS.filter((p) => st.services.includes(p)).map((p) => (
            <button key={p} className="chip" onClick={() => { setTarget("service"); set({ service: p }); }}>{p}</button>
          ))}
        </div>
        <div className="field"><span>What to do</span>
          <div className="segmented">
            {(["allow", "drop", "reject"] as const).map((a) => <button key={a} className={r.action === a ? "on" : ""} onClick={() => set({ action: a })}>{a[0].toUpperCase() + a.slice(1)}</button>)}
          </div>
          <small className="hint">{HINT[r.action]}</small>
        </div>
        <div className="field"><span>Applies to</span>
          <div className="segmented">
            <button className={target === "port" ? "on" : ""} onClick={() => setTarget("port")}>Port</button>
            <button className={target === "service" ? "on" : ""} disabled={!st.services.length} onClick={() => { setTarget("service"); set({ service: r.service ?? "ssh" }); }}>Service</button>
          </div>
        </div>
        {target === "port" ? (
          <div className="row2">
            <label className="field"><span>Port</span>
              <input className="input mono" placeholder="22, 80,443 or 6000-6007" value={r.port ?? ""} onChange={(e) => set({ port: e.target.value })} autoFocus />
            </label>
            <div className="field"><span>Protocol</span>
              <div className="segmented">
                {(["tcp", "udp", "both"] as const).map((p) => <button key={p} className={r.protocol === p ? "on" : ""} onClick={() => set({ protocol: p })}>{p === "both" ? "Both" : p.toUpperCase()}</button>)}
              </div>
            </div>
          </div>
        ) : (
          <label className="field"><span>Service</span>
            <select className="input" value={r.service ?? ""} onChange={(e) => set({ service: e.target.value })}>
              {st.services.map((x) => <option key={x}>{x}</option>)}
            </select>
          </label>
        )}
        <div className="field"><span>From</span>
          <div className="segmented">
            <button className={anywhere ? "on" : ""} onClick={() => setAnywhere(true)}>Anywhere</button>
            <button className={!anywhere ? "on" : ""} onClick={() => setAnywhere(false)}>A specific address or network</button>
          </div>
          {!anywhere && <input className="input mono" placeholder="203.0.113.7 or 10.0.0.0/8" value={r.address ?? ""} onChange={(e) => set({ address: e.target.value })} />}
        </div>
        {zones.length > 1 && (
          <label className="field"><span>Zone</span>
            <select className="input" value={r.zone} onChange={(e) => set({ zone: e.target.value })}>
              {zones.map((z) => <option key={z.name}>{z.name}</option>)}
            </select>
            <small className="hint">A zone holds the rules for the network cards and addresses that belong to it.</small>
          </label>
        )}
      </div>
    </Modal>
  );
}

/** firewalld: each zone's rules, and the firewall's switch, without locking yourself out. */
export function FirewalldView({ s }: { s: SessionState }) {
  const { toast } = useStoreKeys("toast");
  const sid = s.info.id;
  const { data: st, setData, error, loading, reload } = useRemote(() => api.firewalldStatus(sid), [sid]);
  const [adding, setAdding] = useState(false);
  const [busy, setBusy] = useState(false);

  async function change(what: string, run: (force: boolean) => Promise<FirewalldStatus>, done: string): Promise<boolean> {
    setBusy(true);
    try {
      const next = await withSafetyOverride(run, what);
      if (!next) return false;
      setData(next);
      toast({ kind: "success", title: done });
      return true;
    } catch (e) {
      toast({ kind: "error", title: `Couldn't ${what}`, body: asApiError(e).message });
      reload();
      return false;
    } finally {
      setBusy(false);
    }
  }

  async function remove(zone: string, r: FirewalldRow) {
    const ok = await confirm({ title: "Delete this rule?", body: <div className="mono" style={{ margin: "4px 0 8px" }}>{zone}: {r.item.value}</div>, confirmLabel: "Delete rule", danger: true });
    if (ok) await change("delete the rule", (force) => api.firewalldRemove(sid, zone, r.item, force), "Rule deleted");
  }

  async function toggle() {
    if (!st) return;
    if (st.active && !(await confirm({ title: "Turn the firewall off?", body: "Every port with a listening program becomes reachable from the internet until you turn it on again.", confirmLabel: "Turn off", danger: true }))) return;
    await change(st.active ? "turn the firewall off" : "turn the firewall on", (force) => api.firewalldSetEnabled(sid, !st.active, force), st.active ? "Firewall is off" : "Firewall is on");
  }

  return (
    <div className="view">
      <div className="toolbar">
        {st && (st.active
          ? <span className="badge ok"><ShieldCheck size={12} /> Firewall is on</span>
          : <span className="badge bad"><ShieldAlert size={12} /> Firewall is off</span>)}
        <span className="spacer" />
        {st && <button className="btn" disabled={busy} onClick={toggle}><Power size={13} /> {st.active ? "Turn off" : "Turn on"}</button>}
        {st && <button className="btn primary" disabled={busy} onClick={() => setAdding(true)}><Plus size={13} /> Add rule</button>}
        <button className="icon-btn" aria-label="Refresh" onClick={reload}><RefreshCw size={14} className={loading ? "spin" : ""} /></button>
      </div>
      {error && <div className="empty"><div><h3>Couldn't read the firewall</h3><p>{error.message}</p><Why service="firewall" text={error.message} /><button className="btn" onClick={reload}>Try again</button></div></div>}
      {!st && !error && <Skeleton rows={6} />}
      {st && (
        <div className="scroll">
          {!st.active && <div className="notice">The firewall is off, so every listening port is reachable. The rules below take effect when you turn it on. Orbital checks first that they still let SSH in on port {s.profile.port}.</div>}
          {shownZones(st).map((z) => {
            const rows = zoneRows(z, st.servicePorts);
            return (
              <div key={z.name}>
                <div className="section-title">
                  Zone <span className="mono">{z.name}</span>
                  {z.name === st.zone && <span className="badge amber" style={{ marginLeft: 6 }}>Your connection</span>}
                  <span className="faint" style={{ marginLeft: 8 }}>{[...z.interfaces, ...z.sources].join(", ")}</span>
                </div>
                {rows.length > 0 ? (
                  <table className="table">
                    <thead><tr><th>Port or service</th><th>Action</th><th>From</th><th style={{ width: 40 }} /></tr></thead>
                    <Rows>
                      {rows.map((r) => (
                        <tr key={r.item.kind + r.item.value}>
                          <td className="mono">{r.what}</td>
                          <td><span className={`badge ${r.action === "Allow" ? "ok" : r.action === "Rule" ? "" : "bad"}`}>{r.action}</span></td>
                          <td className="mono muted">{r.from}</td>
                          <td style={{ textAlign: "right" }}><button className="icon-btn" aria-label={`Delete rule ${r.item.value}`} title="Delete" disabled={busy} onClick={() => remove(z.name, r)}><Trash2 size={13} /></button></td>
                        </tr>
                      ))}
                    </Rows>
                  </table>
                ) : <p className="faint" style={{ margin: "0 16px 12px" }}>No rules of its own.</p>}
                <p className="footnote">{{ allow: "Everything else is let in.", deny: "Everything else is dropped.", reject: "Everything else is refused." }[zoneDefault(z)]}</p>
              </div>
            );
          })}
          <p className="footnote">Changes hold at once and after a restart. Changes that would block SSH for this connection are stopped before they are sent.</p>
        </div>
      )}
      {adding && st && <RuleDialog st={st} onClose={() => setAdding(false)}
        onSave={(rule) => change("add the rule", (force) => api.firewalldAdd(sid, rule, force), st.active ? "Rule added" : "Rule saved; it applies when the firewall is on")} />}
    </div>
  );
}
