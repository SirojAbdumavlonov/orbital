import { Cloud, Globe, Plus, RefreshCw, Search, Trash2 } from "lucide-react";
import { useEffect, useState } from "react";
import { CheckPanel, useServerAddresses } from "../components/DnsCheckPanel";
import { confirm } from "../components/ui";
import { api, asApiError, CloudflareAccount, DnsType, DnsZone, Domain } from "../lib/api";
import { domainRows, Zones } from "../lib/domains";
import { useKept } from "../lib/kept";
import { useStoreKeys } from "../store";
import { ConnectCloudflare, NoZones, ZonePage } from "./CloudflareDomains";
import { MyDomains } from "./MyDomains";

const TYPES: DnsType[] = ["A", "AAAA", "CNAME", "TXT", "MX"];

type Sel = { kind: "list" } | { kind: "check" } | { kind: "empty"; account: CloudflareAccount } | { kind: "zone"; account: CloudflareAccount; zone: DnsZone };

/** Domains: the ones you own and when they expire, the DNS records of those at Cloudflare, and whether public DNS shows a record yet. */
export function DomainsView() {
  const { toast } = useStoreKeys("toast");
  const [sel, setSel] = useKept<Sel>("domains:sel", { kind: "list" });
  const [saved, setSaved] = useKept<Domain[]>("domains:saved", []);
  const [accounts, setAccounts] = useKept<CloudflareAccount[]>("domains:accounts", []);
  const [zones, setZones] = useKept<Zones>("domains:zones", {});
  const [connecting, setConnecting] = useState(false);

  const loadSaved = () => api.domains().then(setSaved).catch(() => {});
  const loadZones = (a: CloudflareAccount) =>
    api.cloudflareZones(a.id).then(
      (z) => setZones((m) => ({ ...m, [a.id]: z })),
      (e) => setZones((m) => ({ ...m, [a.id]: { error: asApiError(e).message } })),
    );
  const load = () => api.cloudflareAccounts().then((list) => { setAccounts(list); list.forEach(loadZones); }).catch(() => {});
  useEffect(() => { void load(); void loadSaved(); }, []);

  async function remove(a: CloudflareAccount) {
    const ok = await confirm({ title: `Disconnect ${a.name}?`, body: "Orbital forgets the account and deletes its saved token. Your domains and their records at Cloudflare stay as they are.", confirmLabel: "Disconnect", danger: true });
    if (!ok) return;
    try {
      await api.removeCloudflareAccount(a.id);
      if ("account" in sel && sel.account.id === a.id) setSel({ kind: "list" });
      void load();
    } catch (e) {
      toast({ kind: "error", title: "Couldn't disconnect the account", body: asApiError(e).message });
    }
  }

  const connect = () => setConnecting(true);
  return (
    <div className="view">
      <div className="domains">
        <nav className="domains-nav">
          <button className={`nav-item ${sel.kind === "list" ? "on" : ""}`} onClick={() => setSel({ kind: "list" })}><Globe size={14} /> My domains</button>
          <button className={`nav-item ${sel.kind === "check" ? "on" : ""}`} onClick={() => setSel({ kind: "check" })}><Search size={14} /> Check a domain</button>
          {accounts.map((a) => {
            const z = zones[a.id];
            return (
              <div key={a.id} className="domains-account">
                <div className="domains-account-head">
                  <Cloud size={13} /> <span className="grow" title={`Cloudflare: ${a.name}`}>{a.name}</span>
                  <button className="icon-btn" aria-label={`Reload ${a.name}`} title="Reload" onClick={() => loadZones(a)}><RefreshCw size={12} /></button>
                  <button className="icon-btn" aria-label={`Disconnect ${a.name}`} title="Disconnect" onClick={() => remove(a)}><Trash2 size={12} /></button>
                </div>
                {!z && <div className="faint domains-note">Loading domains…</div>}
                {z && "error" in z && <div className="domains-note bad-text" title={z.error}>{z.error}</div>}
                {Array.isArray(z) && z.length === 0 && (
                  <button className={`nav-item ${sel.kind === "empty" && sel.account.id === a.id ? "on" : ""}`} onClick={() => setSel({ kind: "empty", account: a })}>No domains yet: why?</button>
                )}
                {Array.isArray(z) && z.map((zone) => (
                  <button key={zone.id} className={`nav-item mono ${sel.kind === "zone" && sel.zone.id === zone.id ? "on" : ""}`} onClick={() => setSel({ kind: "zone", account: a, zone })}>
                    <Globe size={13} /> <span className="grow">{zone.name}</span>
                    {zone.status !== "active" && <span className="badge warn">{zone.status}</span>}
                  </button>
                ))}
              </div>
            );
          })}
          <button className="btn domains-add" onClick={connect}><Plus size={13} /> Connect Cloudflare</button>
        </nav>
        {sel.kind === "list"
          ? <MyDomains rows={domainRows(saved, accounts, zones)} connected={accounts.length > 0} onChanged={loadSaved} onConnect={connect} onOpenZone={(account, zone) => setSel({ kind: "zone", account, zone })} />
          : sel.kind === "check" ? <CheckPage />
          : sel.kind === "empty" ? <NoZones account={sel.account} onReload={() => loadZones(sel.account)} onReconnect={connect} />
          : <ZonePage key={`${sel.account.id}:${sel.zone.id}`} account={sel.account} zone={sel.zone} />}
      </div>
      {connecting && (
        <ConnectCloudflare onClose={() => setConnecting(false)} onAdded={async (a) => {
          setConnecting(false);
          toast({ kind: "success", title: `Connected ${a.name}` });
          await load();
          // An account without domains explains itself at once.
          const z = await api.cloudflareZones(a.id).catch(() => null);
          if (z && z.length === 0) setSel({ kind: "empty", account: a });
        }} />
      )}
    </div>
  );
}

/** Check any name with the public resolvers: for domains at any provider. */
function CheckPage() {
  const [name, setName] = useState("");
  const [type, setType] = useState<DnsType>("A");
  const [expected, setExpected] = useState("");
  const [target, setTarget] = useState<{ name: string; type: DnsType; expected: string[] } | null>(null);
  const suggestions = useServerAddresses();
  const run = () => name.trim() && setTarget({ name: name.trim(), type, expected: expected.trim() ? [expected.trim()] : [] });
  return (
    <div className="domains-main scroll">
      <div className="settings">
        <h3 className="settings-title">Check a domain</h3>
        <p className="muted" style={{ margin: "0 0 12px" }}>
          Asks public DNS resolvers what they answer for a name, the same answer browsers and Let's Encrypt get. Works for any domain: add the record at your registrar or DNS provider, then check it here until it shows up.
        </p>
        <div className="setting check-form">
          <label className="field grow"><span>Name</span><input className="input mono" placeholder="www.example.com" value={name} onChange={(e) => setName(e.target.value)} onKeyDown={(e) => e.key === "Enter" && run()} /></label>
          <label className="field"><span>Type</span>
            <select className="input" value={type} onChange={(e) => setType(e.target.value as DnsType)}>{TYPES.map((t) => <option key={t}>{t}</option>)}</select>
          </label>
          <label className="field grow"><span>Should answer (optional)</span><input className="input mono" placeholder={type === "A" ? "203.0.113.10" : type === "MX" ? "10 mail.example.com" : ""} value={expected} onChange={(e) => setExpected(e.target.value)} onKeyDown={(e) => e.key === "Enter" && run()} /></label>
          <button className="btn primary" disabled={!name.trim()} onClick={run}>Check</button>
        </div>
        {(type === "A" || type === "AAAA") && suggestions.length > 0 && (
          <div className="chips" style={{ margin: "4px 0 8px" }}>
            <span className="faint">Your servers:</span>
            {suggestions.filter((s) => (type === "A") !== s.address.includes(":")).map((s) => (
              <button key={s.label + s.address} className={`chip ${expected === s.address ? "on" : ""}`} onClick={() => setExpected(s.address)}>{s.label} · {s.address}</button>
            ))}
          </div>
        )}
        {target && <CheckPanel key={`${target.name}|${target.type}|${target.expected.join()}`} {...target} keepChecking={target.expected.length > 0} />}
      </div>
    </div>
  );
}
