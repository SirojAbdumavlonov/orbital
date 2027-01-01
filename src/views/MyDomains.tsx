import { Cloud, ExternalLink, List, Pencil, Plus, RefreshCw, Trash2 } from "lucide-react";
import { useState } from "react";
import { confirm, Modal, Rows } from "../components/ui";
import { api, asApiError, CloudflareAccount, DnsZone, Domain, DomainInput } from "../lib/api";
import { daysLeft, DomainRow, expiryLevel, expiryText } from "../lib/domains";
import { useStore } from "../store";

const BADGE = { expired: "badge bad", urgent: "badge bad", soon: "badge warn", fine: "badge ok" } as const;

/** Every domain in one list: where it is registered, when it expires, who serves its DNS. */
export function MyDomains({ rows, connected, onChanged, onConnect, onOpenZone }: {
  rows: DomainRow[];
  /** A Cloudflare account is connected. */
  connected: boolean;
  onChanged: () => void;
  onConnect: () => void;
  onOpenZone: (account: CloudflareAccount, zone: DnsZone) => void;
}) {
  const toast = useStore((x) => x.toast);
  const [editing, setEditing] = useState<{ name: string; saved: Domain | null } | "new" | null>(null);
  const [busy, setBusy] = useState<string | null>(null);

  const fail = (title: string) => (e: unknown) => toast({ kind: "error", title, body: asApiError(e).message });

  async function refresh(d: Domain) {
    setBusy(d.id);
    try {
      const fresh = await api.refreshDomain(d.id);
      if (fresh.found.error) toast({ kind: "info", title: `Couldn't look up ${d.name}`, body: fresh.found.error });
      onChanged();
    } catch (e) {
      fail("Couldn't look up the domain")(e);
    } finally {
      setBusy(null);
    }
  }

  /** A domain known only from Cloudflare: saving it looks up its registrar and expiry, and turns reminders on. */
  async function lookUp(name: string) {
    setBusy(name);
    try {
      const d = await api.addDomain({ name, registrar: null, loginUrl: null, expires: null, notes: null });
      if (d.found.error) toast({ kind: "info", title: `Couldn't look up ${name}`, body: d.found.error });
      onChanged();
    } catch (e) {
      fail("Couldn't look up the domain")(e);
    } finally {
      setBusy(null);
    }
  }

  async function remove(d: Domain) {
    const ok = await confirm({ title: `Remove ${d.name} from the list?`, body: "Only Orbital's note of it goes. The domain and its records stay as they are.", confirmLabel: "Remove", danger: true });
    if (!ok) return;
    await api.removeDomain(d.id).then(onChanged).catch(fail("Couldn't remove the domain"));
  }

  return (
    <div className="domains-main">
      <div className="toolbar">
        <b>My domains</b>
        <span className="faint">{rows.length || ""}</span>
        <span className="spacer" />
        <button className="btn primary" onClick={() => setEditing("new")}><Plus size={13} /> Add domain</button>
      </div>
      {rows.length === 0 ? (
        <div className="empty"><div>
          <h3>Keep every domain in one place</h3>
          <p>Type a domain's name and Orbital looks up where it is registered, when it expires and who serves its DNS, and reminds you before it expires. Domains at Cloudflare appear by themselves once you connect it.</p>
          <button className="btn primary" onClick={() => setEditing("new")}><Plus size={13} /> Add domain</button>{" "}
          {!connected && <button className="btn" onClick={onConnect}><Cloud size={13} /> Connect Cloudflare</button>}
        </div></div>
      ) : (
        <div className="scroll">
          <table className="table">
            <thead><tr><th>Domain</th><th>Registered at</th><th>Expires</th><th>DNS at</th><th /></tr></thead>
            <Rows>
              {rows.map((r) => {
                const days = r.expires ? daysLeft(r.expires) : null;
                const d = r.saved;
                return (
                  <tr key={r.name}>
                    <td>
                      <div className="mono">{r.name}</div>
                      {d?.notes && <small className="faint cell-clip" style={{ maxWidth: 260, display: "block" }} title={d.notes}>{d.notes}</small>}
                      {d?.found.error && !r.expires && <small className="faint cell-clip" style={{ maxWidth: 260, display: "block" }} title={d.found.error}>{d.found.error}</small>}
                    </td>
                    <td><div className="cell-clip" style={{ maxWidth: 220 }} title={r.registrar ?? undefined}>{r.registrar ?? <span className="faint">unknown</span>}</div></td>
                    <td className="nowrap">
                      {r.expires && days != null
                        ? <><span className="mono">{r.expires}</span> <span className={BADGE[expiryLevel(days)]}>{expiryText(days)}</span></>
                        : <span className="faint">unknown</span>}
                    </td>
                    <td title={d?.found.nameservers.join("\n") || undefined}>{r.dnsAt ?? <span className="faint">unknown</span>}</td>
                    <td className="nowrap domains-actions">
                      {r.zone && <button className="btn" onClick={() => onOpenZone(r.zone!.account, r.zone!.zone)}><List size={13} /> Records</button>}
                      {d?.loginUrl && <button className="icon-btn" aria-label={`Sign in to manage ${r.name}`} title={`Open ${d.loginUrl}`} onClick={() => api.openDomainLogin(d.id).catch(fail("Couldn't open the page"))}><ExternalLink size={14} /></button>}
                      <button className="icon-btn" aria-label={`Edit ${r.name}`} title="Edit details" onClick={() => setEditing({ name: r.name, saved: d })}><Pencil size={14} /></button>
                      {!d && <button className="icon-btn" aria-label={`Look up ${r.name}`} title="Find out where it's registered and when it expires, and be reminded" disabled={busy === r.name} onClick={() => lookUp(r.name)}><RefreshCw size={14} className={busy === r.name ? "spin" : ""} /></button>}
                      {d && <button className="icon-btn" aria-label={`Look up ${r.name} again`} title="Look up again" onClick={() => refresh(d)}><RefreshCw size={14} className={busy === d.id ? "spin" : ""} /></button>}
                      {d && <button className="icon-btn" aria-label={`Remove ${r.name}`} title="Remove from the list" onClick={() => remove(d)}><Trash2 size={14} /></button>}
                    </td>
                  </tr>
                );
              })}
            </Rows>
          </table>
          {rows.some((r) => !r.zone) && (
            <p className="footnote domains-foot">
              {connected
                ? "Domains without a Records button aren't in your Cloudflare account. To change their records here, add them at Cloudflare (free) and set the nameservers it gives you where you bought the domain."
                : "To change DNS records here, connect Cloudflare. It works for domains bought anywhere, once they are added there (free)."}
            </p>
          )}
        </div>
      )}
      {editing && (
        <DomainDialog target={editing === "new" ? null : editing} onClose={() => setEditing(null)} onSaved={() => { setEditing(null); onChanged(); }} />
      )}
    </div>
  );
}

function DomainDialog({ target, onClose, onSaved }: { target: { name: string; saved: Domain | null } | null; onClose: () => void; onSaved: () => void }) {
  const saved = target?.saved ?? null;
  const [f, setF] = useState({
    name: target?.name ?? "",
    registrar: saved?.registrar ?? "",
    loginUrl: saved?.loginUrl ?? "",
    expires: saved?.expires ?? "",
    notes: saved?.notes ?? "",
  });
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const set = (k: keyof typeof f, v: string) => setF((x) => ({ ...x, [k]: v }));

  async function save() {
    setBusy(true);
    setError(null);
    const input: DomainInput = { name: f.name, registrar: f.registrar || null, loginUrl: f.loginUrl || null, expires: f.expires || null, notes: f.notes || null };
    try {
      await (saved ? api.updateDomain(saved.id, input) : api.addDomain(input));
      onSaved();
    } catch (e) {
      setError(asApiError(e).message);
    } finally {
      setBusy(false);
    }
  }
  return (
    <Modal title={saved ? "Edit domain" : "Add domain"} subtitle={target ? <span className="mono">{target.name}</span> : "Only the name is needed. The rest is looked up, and what you type here wins."} onClose={onClose}
      footer={<><button className="btn" onClick={onClose}>Cancel</button><button className="btn primary" disabled={busy || !f.name.trim()} onClick={save}>{busy ? "Looking it up…" : saved ? "Save" : "Add domain"}</button></>}>
      <div className="form">
        {!target && (
          <label className="field"><span>Domain</span>
            <input className="input mono" autoFocus placeholder="example.uz" value={f.name} onChange={(e) => set("name", e.target.value)} onKeyDown={(e) => e.key === "Enter" && f.name.trim() && save()} />
          </label>
        )}
        <label className="field"><span>Registered at (optional)</span>
          <input className="input" placeholder={saved?.found.registrar ?? "Looked up if the registry says"} value={f.registrar} onChange={(e) => set("registrar", e.target.value)} />
        </label>
        <label className="field"><span>Sign-in page (optional)</span>
          <input className="input mono" placeholder="https://registrar.example.com/login" value={f.loginUrl} onChange={(e) => set("loginUrl", e.target.value)} />
          <small className="hint">One click opens it from the list. Don't put passwords here.</small>
        </label>
        <label className="field"><span>Paid until (optional)</span>
          <input className="input" type="date" value={f.expires} onChange={(e) => set("expires", e.target.value)} />
          <small className="hint">Orbital warns you 30 days before.</small>
        </label>
        <label className="field"><span>Notes (optional)</span>
          <textarea className="input" rows={3} placeholder="Which card pays for it, who it belongs to…" value={f.notes} onChange={(e) => set("notes", e.target.value)} />
        </label>
        {error && <div className="notice bad-text" style={{ margin: 0 }}>{error}</div>}
      </div>
    </Modal>
  );
}
