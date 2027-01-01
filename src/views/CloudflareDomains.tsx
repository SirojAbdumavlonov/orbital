import { Cloud, ExternalLink, Pencil, Plus, RefreshCw, Search, Trash2 } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { CheckPanel, useServerAddresses } from "../components/DnsCheckPanel";
import { PaneClose } from "../components/PaneClose";
import { confirm, DrawerClose, Modal, Rows, Skeleton } from "../components/ui";
import { api, asApiError, CloudflareAccount, DnsRecord, DnsRecordInput, DnsType, DnsZone } from "../lib/api";
import { useKept } from "../lib/kept";
import { useStoreKeys } from "../store";

const TYPES: DnsType[] = ["A", "AAAA", "CNAME", "TXT", "MX"];
const TYPE_HINT: Record<DnsType, string> = {
  A: "Points the name at a server's IPv4 address.",
  AAAA: "Points the name at a server's IPv6 address.",
  CNAME: "Makes the name an alias of another name (for example a hosting provider's).",
  TXT: "Text, used to prove you own the domain (Google, mail SPF/DKIM/DMARC, …).",
  MX: "Where e-mail for the domain is delivered.",
};
const TTLS: [number, string][] = [[1, "Automatic"], [60, "1 minute"], [300, "5 minutes"], [3600, "1 hour"], [86400, "1 day"]];
const ttlLabel = (t: number) => TTLS.find(([v]) => v === t)?.[1] ?? `${t} s`;

/** The answer a record should produce, in the form the check compares. Empty: any answer. */
function expectedFor(r: { type: string; content: string; proxied: boolean; priority: number | null }): string[] {
  if (r.proxied) return []; // Cloudflare answers with its own addresses.
  return r.type === "MX" ? [`${r.priority ?? 10} ${r.content}`] : [r.content];
}
const checkable = (t: string): t is DnsType => (TYPES as string[]).includes(t);
/** "www.example.com" in zone "example.com" → "www"; the zone itself → "@". */
const short = (name: string, zone: string) => (name === zone ? "@" : name.endsWith(`.${zone}`) ? name.slice(0, -zone.length - 1) : name);

/** Connect an account: Orbital opens Cloudflare's page with the right permissions chosen, the token is pasted back. */
export function ConnectCloudflare({ onClose, onAdded }: { onClose: () => void; onAdded: (a: CloudflareAccount) => void }) {
  const [name, setName] = useState("");
  const [token, setToken] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const ready = !!token.trim() && !busy;
  const fail = (e: unknown) => setError(asApiError(e).message);
  async function save() {
    setBusy(true);
    setError(null);
    try {
      onAdded(await api.addCloudflareAccount(name.trim() || "Cloudflare", token));
    } catch (e) {
      fail(e);
    } finally {
      setBusy(false);
    }
  }
  return (
    <Modal title="Connect Cloudflare" subtitle="See your domains there and change their DNS records from Orbital. A free account is enough." onClose={onClose} keepOnOutsideClick
      footer={<><button className="btn" onClick={onClose}>Cancel</button><button className="btn primary" disabled={!ready} onClick={save}>{busy ? "Checking…" : "Connect"}</button></>}>
      <div className="form">
        <ol className="steps">
          <li>Open Cloudflare's token page. The two permissions Orbital needs are already chosen: <b>DNS: Edit</b> and <b>Zone: Read</b>.</li>
          <li>To limit Orbital to some domains, choose them under <b>Zone Resources</b>. Then press <b>Continue to summary</b> and <b>Create Token</b>.</li>
          <li>Copy the token and paste it below. Cloudflare shows it only once.</li>
        </ol>
        <div><button className="btn" onClick={() => api.openCloudflareTokens().catch(fail)}><ExternalLink size={13} /> Open Cloudflare's token page</button></div>
        <label className="field"><span>API token</span>
          <input className="input mono" type="password" autoComplete="off" value={token} onChange={(e) => setToken(e.target.value)} onKeyDown={(e) => e.key === "Enter" && ready && save()} />
          <small className="hint">Kept in Orbital's encrypted vault on this computer, never in the activity log. Orbital lists your domains to check it before saving.</small>
        </label>
        <label className="field"><span>Name in Orbital (optional)</span><input className="input" placeholder="Cloudflare" value={name} onChange={(e) => setName(e.target.value)} /></label>
        {error && <div className="notice bad-text" style={{ margin: 0 }}>{error}</div>}
      </div>
    </Modal>
  );
}

/** An account that lists nothing: usually the domains were never added to Cloudflare. */
export function NoZones({ account, onReload, onReconnect }: { account: CloudflareAccount; onReload: () => void; onReconnect: () => void }) {
  return (
    <div className="domains-main scroll">
      <div className="settings">
        <h3 className="settings-title">{account.name} is connected, but shows no domains</h3>
        <p className="muted" style={{ margin: "0 0 12px" }}>Cloudflare lists only the domains you have added to it. Buying a domain somewhere else doesn't put it there.</p>
        <b>To add one (free)</b>
        <ol className="steps" style={{ margin: "6px 0 16px" }}>
          <li>In Cloudflare, choose <b>Add a domain</b> and type its name.</li>
          <li>Check that Cloudflare found all its records, above all the MX ones if you get e-mail on it. A missing record can take the site or the mail down.</li>
          <li>Where you bought the domain, replace its nameservers with the two Cloudflare gives you.</li>
          <li>Wait until Cloudflare says the domain is active: minutes, sometimes a day. You still renew the domain where you bought it.</li>
        </ol>
        <b>Your domains are there already?</b>
        <p className="muted" style={{ margin: "6px 0 14px" }}>Then the token isn't allowed to see them. Disconnect this account and connect it again with a new token that has <b>Zone: Read</b> for those domains.</p>
        <div className="chips">
          <button className="btn" onClick={onReload}><RefreshCw size={13} /> Look again</button>
          <button className="btn" onClick={onReconnect}><Cloud size={13} /> Connect Cloudflare</button>
        </div>
      </div>
    </div>
  );
}

/** One domain at Cloudflare: its DNS records, and whether the world sees each yet. */
export function ZonePage({ account, zone }: { account: CloudflareAccount; zone: DnsZone }) {
  const { toast } = useStoreKeys("toast");
  const [records, setRecords] = useKept<DnsRecord[] | null>(`domains:records:${account.id}:${zone.id}`, null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [q, setQ] = useKept("domains:q", "");
  const [selId, setSelId] = useState<string | null>(null);
  const [editing, setEditing] = useState<DnsRecord | "new" | null>(null);
  /** Records saved in this visit: their drawer keeps checking until they are live. */
  const [watch, setWatch] = useState<Set<string>>(new Set());

  const load = async () => {
    setLoading(true);
    try {
      setRecords(await api.cloudflareRecords(account.id, zone.id));
      setError(null);
    } catch (e) {
      setError(asApiError(e).message);
    } finally {
      setLoading(false);
    }
  };
  useEffect(() => { load(); }, [zone.id]);

  const shown = useMemo(() => {
    const t = q.trim().toLowerCase();
    return (records ?? []).filter((r) => !t || `${r.type} ${r.name} ${r.content}`.toLowerCase().includes(t));
  }, [records, q]);
  const cur = records?.find((r) => r.id === selId) ?? null;

  async function remove(r: DnsRecord) {
    const ok = await confirm({ title: `Delete ${r.type} ${r.name}?`, body: `It points at ${r.content}. Anything that uses this name stops reaching it once resolvers forget it.`, confirmLabel: "Delete record", danger: true });
    if (!ok) return;
    try {
      await api.deleteDnsRecord(account.id, zone.id, r.id, `${r.type} ${r.name} ${r.content}`);
      setSelId(null);
      load();
    } catch (e) {
      toast({ kind: "error", title: "Couldn't delete the record", body: asApiError(e).message });
    }
  }

  return (
    <div className="domains-main">
      <div className="toolbar">
        <b className="mono">{zone.name}</b>
        {zone.status === "active" ? <span className="badge ok">active</span> : <span className="badge warn">{zone.status}</span>}
        <span className="spacer" />
        <div className="search"><Search size={14} /><input className="input" placeholder="Filter records" value={q} onChange={(e) => setQ(e.target.value)} /></div>
        <button className="btn primary" onClick={() => setEditing("new")}><Plus size={13} /> Add record</button>
        <button className="icon-btn" aria-label="Refresh" onClick={load}><RefreshCw size={14} className={loading ? "spin" : ""} /></button>
      </div>
      {zone.status !== "active" && (
        <div className="notice">
          Cloudflare isn't answering for this domain yet. At the registrar where you bought it, set its nameservers to{" "}
          <span className="mono">{zone.nameServers.join(", ") || "the ones Cloudflare shows"}</span>. Records you add here work once that change has gone through (usually within a few hours).
        </div>
      )}
      {!records && !error && <Skeleton />}
      {error && <div className="empty"><div><h3>Couldn't read the records</h3><p>{error}</p><button className="btn" onClick={load}>Try again</button></div></div>}
      {records && !error && (
        <div className={`split ${cur ? "" : "no-drawer"}`}>
          <div className="scroll">
            <table className="table">
              <thead><tr><th>Type</th><th>Name</th><th>Content</th><th>TTL</th><th>Proxy</th></tr></thead>
              <Rows>
                {shown.map((r) => (
                  <tr key={r.id} className={`click ${selId === r.id ? "sel" : ""}`} onClick={() => setSelId(r.id)}>
                    <td><span className="badge">{r.type}</span></td>
                    <td className="mono"><div className="cell-clip" style={{ maxWidth: 260 }} title={r.name}>{short(r.name, zone.name)}</div></td>
                    <td className="mono"><div className="cell-clip" style={{ maxWidth: 320 }} title={r.content}>{r.priority != null && r.type === "MX" ? `${r.priority} ` : ""}{r.content}</div></td>
                    <td className="faint nowrap">{ttlLabel(r.ttl)}</td>
                    <td>{r.proxiable ? (r.proxied ? <span className="badge amber" title="Traffic goes through Cloudflare">Proxied</span> : <span className="faint">DNS only</span>) : null}</td>
                  </tr>
                ))}
              </Rows>
            </table>
            {records.length === 0 && <div className="empty"><div><h3>No records yet</h3><p>Add an A record to point this domain at one of your servers.</p><button className="btn primary" onClick={() => setEditing("new")}><Plus size={13} /> Add record</button></div></div>}
          </div>
          {cur && (
            <aside className="drawer">
              <PaneClose />
                <div className="drawer-head">
                  <h3 className="mono" style={{ wordBreak: "break-all" }}>{cur.name}</h3>
                  <div className="muted">{cur.type} record</div>
                  <DrawerClose onClose={() => setSelId(null)} />
                </div>
                <div className="actions">
                  {checkable(cur.type) && <button className="btn" onClick={() => setEditing(cur)}><Pencil size={13} /> Edit</button>}
                  <button className="btn danger" onClick={() => remove(cur)}><Trash2 size={13} /> Delete</button>
                </div>
                <dl className="kv">
                  <dt>Content</dt><dd className="mono">{cur.content}</dd>
                  {cur.priority != null && <><dt>Priority</dt><dd>{cur.priority}</dd></>}
                  <dt>TTL</dt><dd>{ttlLabel(cur.ttl)}</dd>
                  {cur.proxiable && <><dt>Proxy</dt><dd>{cur.proxied ? "Through Cloudflare (hides the server's address)" : "DNS only"}</dd></>}
                  {cur.comment && <><dt>Comment</dt><dd>{cur.comment}</dd></>}
                </dl>
                <div className="drawer-section">
                  {checkable(cur.type)
                    ? <CheckPanel key={`${cur.id}|${cur.content}|${cur.proxied}`} name={cur.name.replace(/^\*\./, "wildcard-check.")} type={cur.type} expected={expectedFor(cur)} keepChecking={watch.has(cur.id)}
                        note={cur.proxied ? "Proxied: resolvers answer with Cloudflare's addresses, not your server's, so any answer counts." : cur.name.startsWith("*.") ? "A wildcard: checked with a made-up name under it." : undefined} />
                    : <p className="footnote">Orbital checks A, AAAA, CNAME, TXT and MX records.</p>}
                </div>
            </aside>
          )}
        </div>
      )}
      {editing && (
        <RecordDialog account={account} zone={zone} record={editing === "new" ? null : editing} onClose={() => setEditing(null)}
          onSaved={(r) => {
            setEditing(null);
            setWatch((w) => new Set(w).add(r.id));
            setRecords((list) => list ? [...list.filter((x) => x.id !== r.id), r] : [r]);
            setSelId(r.id);
            toast({ kind: "success", title: `${r.type} ${r.name} saved`, body: "Checking until the world sees it." });
          }} />
      )}
    </div>
  );
}

function RecordDialog({ account, zone, record, onClose, onSaved }: { account: CloudflareAccount; zone: DnsZone; record: DnsRecord | null; onClose: () => void; onSaved: (r: DnsRecord) => void }) {
  const [f, setF] = useState<DnsRecordInput>(() => record && checkable(record.type)
    ? { type: record.type, name: short(record.name, zone.name), content: record.content, ttl: record.ttl, proxied: record.proxied, priority: record.priority }
    : { type: "A", name: "", content: "", ttl: 1, proxied: false, priority: 10 });
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const servers = useServerAddresses();
  const set = <K extends keyof DnsRecordInput>(k: K, v: DnsRecordInput[K]) => setF((x) => ({ ...x, [k]: v }));
  const proxiable = f.type === "A" || f.type === "AAAA" || f.type === "CNAME";
  const full = !f.name.trim() || f.name.trim() === "@" ? zone.name : f.name.trim().endsWith(`.${zone.name}`) || f.name.trim() === zone.name ? f.name.trim() : `${f.name.trim()}.${zone.name}`;
  const ips = servers.filter((s) => (f.type === "A") !== s.address.includes(":"));

  async function save() {
    setBusy(true);
    setError(null);
    try {
      const input = { ...f, proxied: proxiable && f.proxied, priority: f.type === "MX" ? f.priority ?? 10 : null };
      onSaved(record ? await api.updateDnsRecord(account.id, zone.id, zone.name, record.id, input) : await api.createDnsRecord(account.id, zone.id, zone.name, input));
    } catch (e) {
      setError(asApiError(e).message);
    } finally {
      setBusy(false);
    }
  }
  return (
    <Modal title={record ? `Edit ${record.type} record` : "Add DNS record"} subtitle={<span className="mono">{zone.name}</span>} onClose={onClose}
      footer={<><button className="btn" onClick={onClose}>Cancel</button><button className="btn primary" disabled={busy || !f.content.trim()} onClick={save}>{busy ? "Saving…" : record ? "Save" : "Add record"}</button></>}>
      <div className="form">
        <div className="field"><span>Type</span>
          <div className="segmented">{TYPES.map((t) => <button key={t} className={f.type === t ? "on" : ""} disabled={!!record && record.type !== t} onClick={() => set("type", t)}>{t}</button>)}</div>
          <small className="hint">{TYPE_HINT[f.type]}</small>
        </div>
        <label className="field"><span>Name</span>
          <div className="input-suffix"><input className="input mono" autoFocus placeholder="@ for the domain itself, or www, api, …" value={f.name} onChange={(e) => set("name", e.target.value)} /><span className="mono faint">.{zone.name}</span></div>
          <small className="hint mono">{full}</small>
        </label>
        <label className="field"><span>{f.type === "A" ? "IPv4 address" : f.type === "AAAA" ? "IPv6 address" : f.type === "CNAME" ? "Target name" : f.type === "MX" ? "Mail server" : "Text"}</span>
          {f.type === "TXT"
            ? <textarea className="input mono" rows={3} value={f.content} onChange={(e) => set("content", e.target.value.replace(/\n/g, ""))} />
            : <input className="input mono" placeholder={f.type === "A" ? "203.0.113.10" : f.type === "AAAA" ? "2001:db8::10" : "host.example.net"} value={f.content} onChange={(e) => set("content", e.target.value)} />}
        </label>
        {(f.type === "A" || f.type === "AAAA") && ips.length > 0 && (
          <div className="chips">
            <span className="faint">Your servers:</span>
            {ips.map((s) => <button key={s.label + s.address} className={`chip ${f.content === s.address ? "on" : ""}`} onClick={() => set("content", s.address)}>{s.label} · {s.address}</button>)}
          </div>
        )}
        <div className="row-fields">
          {f.type === "MX" && (
            <label className="field"><span>Priority</span><input className="input" type="number" min={0} max={65535} value={f.priority ?? 10} onChange={(e) => set("priority", Number(e.target.value))} /></label>
          )}
          <label className="field"><span>TTL</span>
            <select className="input" value={proxiable && f.proxied ? 1 : f.ttl} disabled={proxiable && f.proxied} onChange={(e) => set("ttl", Number(e.target.value))}>{!TTLS.some(([v]) => v === f.ttl) && <option value={f.ttl}>{ttlLabel(f.ttl)}</option>}{TTLS.map(([v, l]) => <option key={v} value={v}>{l}</option>)}</select>
          </label>
        </div>
        {proxiable && (
          <label className="check"><input type="checkbox" checked={f.proxied} onChange={(e) => set("proxied", e.target.checked)} />
            <span>Proxy through Cloudflare<br /><span className="faint" style={{ fontSize: 12 }}>Hides the server's address and adds Cloudflare's cache and protection. Leave off for SSH, mail and anything that isn't a website.</span></span>
          </label>
        )}
        {error && <div className="notice bad-text" style={{ margin: 0 }}>{error}</div>}
      </div>
    </Modal>
  );
}
