import { Why } from "../components/Why";
import { PaneClose } from "../components/PaneClose";
import { CheckCircle2, CircleDashed, FlaskConical, Globe, Lock, PencilLine, Plus, RefreshCw, RotateCw, Trash2, XCircle } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { confirm, Modal } from "../components/ui";
import { api, asApiError, Certificate, CertbotStatus, CertMethod, DnsCheck, DnsProvider, ExecOutput, IssueRequest, NginxSite } from "../lib/api";
import { runJob, useRunningJob } from "../lib/jobs";
import { JobProgress } from "../components/JobProgress";
import { useRemote, withSafetyOverride } from "../lib/remote";
import { SessionState, useStore, useStoreKeys } from "../store";
import { useKept } from "../lib/kept";
import { readiness } from "../lib/dnsReady";
import { LiveCheck } from "../components/LiveCheck";
import { extended, renewalProblem, usesCert, waiting } from "../lib/certs";

function DaysLeft({ c }: { c: Certificate }) {
  if (c.daysLeft == null) return <span className="faint">—</span>;
  if (c.daysLeft < 0 || !c.valid) return <span className="badge bad">Expired</span>;
  const cls = c.daysLeft <= 7 ? "bad" : c.daysLeft <= 30 ? "warn" : "ok";
  return <span className={`badge ${cls}`}>{c.daysLeft} days left</span>;
}

const METHODS: { id: CertMethod | "dns"; label: string; hint: string }[] = [
  { id: "nginx", label: "nginx", hint: "certbot uses the running nginx to prove the domain, then adds the certificate to the matching server blocks." },
  { id: "apache", label: "Apache", hint: "The same, for Apache." },
  { id: "webroot", label: "Folder", hint: "Places a check file in the folder your site already serves. Your web server config isn't touched; point it at the certificate yourself." },
  { id: "standalone", label: "Standalone", hint: "certbot starts its own web server on port 80, so nothing else may be using port 80 while it runs." },
  { id: "dns", label: "DNS", hint: "certbot adds a record at your DNS provider and removes it again. The only way to get a wildcard, and it works for names that don't point at this server. Your web server config isn't touched; point it at the certificate yourself." },
];

const DNS_PROVIDERS: { id: DnsProvider; name: string; how: string }[] = [
  { id: "cloudflare", name: "Cloudflare", how: "In Cloudflare: My Profile → API Tokens → Create Token → Edit zone DNS, for this domain only." },
  { id: "digitalocean", name: "DigitalOcean", how: "In DigitalOcean: API → Tokens → Generate New Token, with access to domains only." },
  { id: "linode", name: "Linode", how: "In Linode: your profile → API Tokens → Create, with Read/Write for Domains only." },
];

/**
 * Does each name already point at this server? Let's Encrypt checks exactly
 * that, so a name that doesn't is the most common reason a request fails.
 */
export function DnsReadiness({ sid, names }: { sid: string; names: string[] }) {
  const [res, setRes] = useState<{ addresses: string[]; checks: DnsCheck[] } | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const key = names.filter((n) => n.includes(".") && !n.startsWith("*")).join(" ");
  const run = () => {
    if (!key) { setRes(null); return; }
    setBusy(true);
    api.dnsPointsHere(sid, key.split(" "))
      .then((r) => { setRes(r); setError(null); })
      .catch((e) => setError(asApiError(e).message))
      .finally(() => setBusy(false));
  };
  useEffect(() => {
    const t = setTimeout(run, 700);
    return () => clearTimeout(t);
  }, [sid, key]);
  if (!key) return null;
  const verdicts = res?.checks.map((c) => ({ c, r: readiness(c) })) ?? [];
  const bad = verdicts.filter((v) => v.r.state !== "here").map((v) => v.c);
  return (
    <div className={`notice dns-ready ${res && bad.length === 0 && verdicts.length > 0 ? "ok" : ""}`} style={{ margin: 0 }}>
      <div className="dns-ready-head">
        <b>Do the names point at this server?</b>
        <span className="spacer" />
        <button className="icon-btn" aria-label="Check DNS again" onClick={run}><RefreshCw size={13} className={busy ? "spin" : ""} /></button>
      </div>
      {error && <div className="bad-text">{error}</div>}
      {res && res.addresses.length === 0 && (
        <div className="faint">Orbital couldn't find a public address on this server (it may sit behind a NAT or load balancer), so it can't tell. Check the names on the Domains page.</div>
      )}
      {verdicts.map(({ c, r }) => (
        <div key={c.name} className="dns-ready-row">
          {r.state === "here" ? <CheckCircle2 size={13} className="ok-text" /> : r.state === "elsewhere" ? <XCircle size={13} className="bad-text" /> : <CircleDashed size={13} className="faint" />}
          <span className="mono">{c.name}</span>
          <span className="faint">
            {r.state === "here" && `→ ${c.expected.join(", ")}${r.lagging.length ? ` (not yet visible at ${r.lagging.join(", ")}; new records take a few minutes to spread)` : ""}`}
            {r.state === "elsewhere" && `points at ${r.others.join(", ")}, not this server (${res!.addresses.join(", ")})`}
            {r.state === "none" && `no ${c.type} record yet, or it hasn't spread yet`}
            {r.state === "unknown" && `couldn't check: ${r.error}`}
          </span>
        </div>
      ))}
      {res && bad.length > 0 && (
        <div className="dns-ready-foot">
          <span className="faint">Let's Encrypt will refuse these until they point at {bad[0].expected.join(" or ")}.</span>
          <button className="btn" onClick={() => useStore.getState().setGlobalView("domains")}><Globe size={13} /> Open Domains</button>
        </div>
      )}
    </div>
  );
}

function IssueDialog({ s, status, initialDomains, change, onClose, onDone }: { s: SessionState; status: CertbotStatus; initialDomains: string[]; /** Change this certificate's names instead of asking for a new one. */ change?: Certificate; onClose: () => void; onDone: (out: ExecOutput, title: string) => void }) {
  const sid = s.info.id;
  const has = (p: string) => status.plugins.includes(p);
  const [domains, setDomains] = useState(initialDomains.join(" "));
  const [chosen, setMethod] = useState<CertMethod | "dns">(change?.authenticator?.startsWith("dns-") ? "dns" : has("nginx") ? "nginx" : has("apache") ? "apache" : "webroot");
  const [webroot, setWebroot] = useState("/var/www/html");
  const [email, setEmail] = useState("");
  const [redirect, setRedirect] = useState(true);
  const [staging, setStaging] = useState(false);
  const [agree, setAgree] = useState(false);
  const [busy, setBusy] = useState(false);
  const [suggest, setSuggest] = useState<string[]>([]);

  // Domains nginx serves without HTTPS are the likely candidates.
  useEffect(() => {
    if (!s.tools?.some((t) => t.id === "nginx")) return;
    api.nginxConfig(sid).then((cfg) => {
      const covered = new Set(status.certificates.flatMap((c) => c.domains));
      const names = cfg.sites.filter((x) => !x.ssl).flatMap((x) => x.serverNames).filter((n) => n.includes(".") && !n.startsWith("*") && !n.startsWith("~") && !covered.has(n));
      setSuggest([...new Set(names)]);
    }).catch(() => {});
  }, [sid]);

  const list = domains.split(/[\s,]+/).map((d) => d.trim()).filter(Boolean);
  // A wildcard leaves only one way.
  const wildcard = list.some((d) => d.startsWith("*"));
  const method = wildcard ? "dns" : chosen;
  const [provider, setProvider] = useState<DnsProvider>(DNS_PROVIDERS.find((p) => change?.authenticator === `dns-${p.id}`)?.id ?? status.dnsTokens[0] ?? "cloudflare");
  const [token, setToken] = useState("");
  const savedToken = status.dnsTokens.includes(provider);
  // Asked for again with more names: certbot adds them to the certificate that is there.
  const grows = change ? null : extended(status.certificates, list);
  const dropped = change?.domains.filter((d) => !list.includes(d)) ?? [];
  const sameNames = !!change && change.authenticator !== "manual" && dropped.length === 0 && list.every((d) => change.domains.includes(d.toLowerCase()));
  const add = (d: string) => !list.includes(d) && setDomains([...list, d].join(" "));
  const job = useRunningJob(`certbot:${sid}`);
  async function issue() {
    setBusy(true);
    const common = { domains: list, email: email.trim() || null, staging, agreeTos: agree, certName: change?.name ?? null };
    try {
      const out = await runJob((p) => {
        if (method === "dns") return api.certbotIssueDns(sid, { ...common, provider }, token.trim() || null, p);
        const req: IssueRequest = { ...common, method, webroot: method === "webroot" ? webroot : null, redirect };
        return api.certbotIssue(sid, req, p);
      }, {
        key: `certbot:${sid}`,
        title: `Certificate for ${list[0]}`,
        sid,
        done: (o) => (o.exitCode === 0 ? certOnlyNote(o.stdout) ?? "Certificate issued" : { failed: "Let's Encrypt didn't issue it; open the certificates tab for its output" }),
      });
      onDone(out, out.exitCode === 0 ? certOnlyNote(out.stdout) ?? `Certificate issued for ${list[0]}` : "Let's Encrypt didn't issue the certificate");
      if (out.exitCode === 0) onClose();
    } catch (e) {
      // The job reports the error.
    } finally {
      setBusy(false);
    }
  }
  const m = METHODS.find((x) => x.id === method)!;
  return (
    <Modal title={change ? `Names of ${change.name}` : "New HTTPS certificate"} wide subtitle="Free certificates from Let's Encrypt, valid for 90 days and renewed automatically." onClose={onClose}
      footer={<><button className="btn" onClick={onClose}>Cancel</button><button className="btn primary" disabled={busy || !agree || list.length === 0 || sameNames || (method === "dns" && !savedToken && !token.trim())} onClick={issue}>{busy ? "Requesting…" : grows?.added.length ? "Add to the certificate" : change ? "Change names" : "Request certificate"}</button></>}>
      <div className="form">
        {job && <JobProgress job={job} />}
        {method !== "dns" && <div className="notice" style={{ margin: 0 }}>
          Before you start: each domain's DNS record (A or AAAA) must already point at this server, and port 80 must be reachable from the internet. Let's Encrypt connects to the domain to check it.
        </div>}
        <label className="field"><span>Domain names</span>
          <input className="input mono" autoFocus placeholder="example.com www.example.com" value={domains} onChange={(e) => setDomains(e.target.value)} />
          <small className="hint">One certificate can cover several names, separated by spaces. *.example.com covers every name one level below example.com, but not example.com itself: add both.</small>
        </label>
        {grows && grows.added.length > 0 && (
          <div className="notice" style={{ margin: 0 }}>{grows.added.join(", ")} will be added to the certificate you already have, {grows.cert.name}. It keeps covering {grows.cert.domains.join(", ")}.</div>
        )}
        {grows && grows.added.length === 0 && (
          <div className="notice" style={{ margin: 0 }}>The certificate {grows.cert.name} already covers exactly these names, so it is used again and not requested twice.</div>
        )}
        {dropped.length > 0 && (
          <div className="alert">{dropped.join(", ")} won't be covered any more. A site that still uses that name shows visitors a security warning.</div>
        )}
        {suggest.length > 0 && (
          <div className="chips">
            <span className="faint">nginx sites without HTTPS:</span>
            {suggest.map((d) => <button key={d} className={`chip ${list.includes(d) ? "on" : ""}`} onClick={() => add(d)}>{d}</button>)}
          </div>
        )}
        {method !== "dns" && <DnsReadiness sid={sid} names={list} />}
        <div className="field"><span>How to prove you own the domain</span>
          <div className="segmented">
            {METHODS.map((x) => (
              <button key={x.id} className={method === x.id ? "on" : ""} disabled={x.id !== "dns" && (wildcard || (x.id !== "webroot" && !has(x.id)))} title={x.id === "dns" ? "" : wildcard ? "A wildcard can only be proved through DNS" : x.id !== "webroot" && !has(x.id) ? `The certbot ${x.id} plugin isn't installed` : ""} onClick={() => setMethod(x.id)}>{x.label}</button>
            ))}
          </div>
          <small className="hint">{m.hint}</small>
        </div>
        {method === "dns" && (
          <>
            <div className="field"><span>Where the domain's DNS is</span>
              <div className="segmented">
                {DNS_PROVIDERS.map((p) => <button key={p.id} className={provider === p.id ? "on" : ""} onClick={() => setProvider(p.id)}>{p.name}</button>)}
              </div>
            </div>
            <label className="field"><span>API token</span>
              <input className="input mono" type="password" autoComplete="off" placeholder={savedToken ? "Leave empty to use the one on this server" : ""} value={token} onChange={(e) => setToken(e.target.value)} />
              <small className="hint">{DNS_PROVIDERS.find((p) => p.id === provider)!.how}</small>
              <small className="hint">It is kept on this server in a file only root can read, because certbot needs it for every renewal. Orbital doesn't save it. The certbot plugin is installed if it's missing.</small>
            </label>
          </>
        )}
        {method === "webroot" && (
          <label className="field"><span>Folder the site serves</span><input className="input mono" value={webroot} onChange={(e) => setWebroot(e.target.value)} /></label>
        )}
        <label className="field"><span>E-mail for expiry warnings (optional)</span><input className="input" placeholder="you@example.com" value={email} onChange={(e) => setEmail(e.target.value)} /></label>
        {(method === "nginx" || method === "apache") && (
          <label className="check"><input type="checkbox" checked={redirect} onChange={(e) => setRedirect(e.target.checked)} /><span>Send visitors from http:// to https:// automatically</span></label>
        )}
        <label className="check"><input type="checkbox" checked={staging} onChange={(e) => setStaging(e.target.checked)} /><span>Test run against Let's Encrypt's staging servers (the certificate won't be trusted by browsers, but there are no rate limits)</span></label>
        <label className="check"><input type="checkbox" checked={agree} onChange={(e) => setAgree(e.target.checked)} /><span>I accept the Let's Encrypt Subscriber Agreement (letsencrypt.org/repository)</span></label>
      </div>
    </Modal>
  );
}

/** Let's Encrypt certificates on this server: expiry, renewal, and new ones for your domains. */
export function CertbotView({ s }: { s: SessionState }) {
  const { patch } = useStoreKeys("patch");
  const sid = s.info.id;
  const { data: fresh, error, loading, reload } = useRemote(() => api.certbotStatus(sid), [sid]);
  // While another certbot holds its lock (a renewal test, the timer), keep
  // showing the last list and look again every 10 seconds.
  const lastGood = useRef<CertbotStatus | null>(null);
  if (fresh && !fresh.busy) lastGood.current = fresh;
  const st = fresh?.busy && lastGood.current ? { ...lastGood.current, error: fresh.error, busy: true } : fresh;
  useEffect(() => {
    if (!fresh?.busy) return;
    const t = setTimeout(reload, 10_000);
    return () => clearTimeout(t);
  }, [fresh]);
  const [sel, setSel] = useKept<string | null>(`${s.info.id}:certbot:sel`, null);
  const [issuing, setIssuing] = useState<string[] | null>(null);
  const [renaming, setRenaming] = useState<Certificate | null>(null);
  // Which sites use a certificate; null when nginx isn't there or can't be read.
  const [sites, setSites] = useState<NginxSite[] | null>(null);
  const hasNginx = !!s.tools?.some((t) => t.id === "nginx" && t.onHost);
  useEffect(() => {
    if (!hasNginx || !fresh || fresh.busy) return;
    let gone = false;
    api.nginxConfig(sid).then((cfg) => !gone && setSites(cfg.sites), () => {});
    return () => { gone = true; };
  }, [sid, fresh, hasNginx]);
  const [output, setOutput] = useState<{ title: string; out: ExecOutput } | null>(null);
  const [busy, setBusy] = useState(false);

  // "Get HTTPS certificate" from the nginx tab lands here with its domains.
  useEffect(() => {
    if (st && s.certDomains) {
      setIssuing(s.certDomains);
      patch(sid, { certDomains: null });
    }
  }, [st, s.certDomains]);

  const sorted = useMemo(() => [...(st?.certificates ?? [])].sort((a, b) => (a.daysLeft ?? 0) - (b.daysLeft ?? 0)), [st]);
  const cur = sorted.find((c) => c.name === sel) ?? sorted[0] ?? null;

  const show = (out: ExecOutput, title: string) => {
    setOutput({ title, out });
    reload();
  };

  async function renew(name: string | null, mode: "dryRun" | "force") {
    if (mode === "force") {
      const ok = await confirm({ title: `Renew ${name} now?`, body: "Let's Encrypt allows only 5 renewals of the same certificate per week. Certificates renew automatically 30 days before they expire, so this is rarely needed.", confirmLabel: "Renew now" });
      if (!ok) return;
    }
    setBusy(true);
    const dry = mode === "dryRun";
    try {
      const out = await runJob((p) => api.certbotRenew(sid, name, mode, p), {
        key: `certbot:${sid}`,
        title: dry ? `Renewal test of ${name ?? "all certificates"}` : `Renewing ${name}`,
        sid,
        done: (o) => (o.exitCode === 0 ? (dry ? "Renewal test passed" : `${name} renewed`) : { failed: dry ? "Renewal test failed" : "Renewal failed" }),
      });
      const ok = out.exitCode === 0;
      show(out, mode === "dryRun" ? (ok ? "Renewal test passed" : "Renewal test failed") : ok ? `${name} renewed` : "Renewal failed");
    } catch (e) {
      // The job reports the error.
    } finally {
      setBusy(false);
    }
  }

  async function connect(c: Certificate, names: string[]) {
    const ok = await confirm({ title: `Turn on HTTPS for ${names.join(", ")}?`, body: "certbot adds the certificate to these sites in nginx and sends visitors from http:// to https://. It tests nginx, and puts the files back if something is wrong.", confirmLabel: "Turn on HTTPS" });
    if (!ok) return;
    setBusy(true);
    try {
      const out = await runJob((p) => api.certbotInstall(sid, c.name, true, p), { key: `certbot:${sid}`, title: `HTTPS for ${names[0]}`, sid, done: (o) => (o.exitCode === 0 ? `https://${names[0]} is on` : { failed: "nginx wasn't changed" }) });
      if (out.exitCode === 0) useStore.setState((x) => ({ websiteRev: x.websiteRev + 1 }));
      show(out, out.exitCode === 0 ? `https://${names[0]} is on` : "nginx wasn't changed");
    } catch (e) {
      // The job reports the error.
    } finally {
      setBusy(false);
    }
  }

  async function fixRenewal() {
    setBusy(true);
    const { toast } = useStore.getState();
    try {
      const out = await api.certbotFixRenewal(sid);
      if (out.exitCode === 0) toast({ kind: "success", title: "Renewal repaired", body: "Test renewal tells you whether Let's Encrypt can reach the names." });
      else setOutput({ title: "Couldn't repair the renewal", out });
      reload();
    } catch (e) {
      toast({ kind: "error", title: "Couldn't repair the renewal", body: asApiError(e).message });
    } finally {
      setBusy(false);
    }
  }

  async function remove(c: Certificate) {
    const ok = await confirm({ title: `Delete the certificate for ${c.name}?`, body: "The certificate and its private key are removed from this server. Sites using it stop working over HTTPS.", confirmLabel: "Delete certificate", danger: true, requireText: c.name });
    if (!ok) return;
    setBusy(true);
    try {
      const out = await withSafetyOverride(
        (force) => runJob((p) => api.certbotDelete(sid, c.name, force, p), { key: `certbot:${sid}`, title: `Deleting ${c.name}`, sid, done: (o) => (o.exitCode === 0 ? `${c.name} deleted` : { failed: "Delete failed" }) }),
        "a site still uses it",
      );
      if (out) show(out, out.exitCode === 0 ? `${c.name} deleted` : "Delete failed");
    } catch (e) {
      // The job reports the error.
    } finally {
      setBusy(false);
    }
  }

  const ar = st?.autoRenew;
  const job = useRunningJob(`certbot:${sid}`);
  const working = busy || !!job;
  const waits = cur && sites && st?.plugins.includes("nginx") ? waiting(cur, sites) : [];
  const problem = cur && renewalProblem(cur, sites);
  return (
    <div className="view">
      <div className="toolbar">
        {st && (ar ? (ar.active
          ? <span className="badge ok" title={ar.via}>Renews automatically{ar.nextRun ? ` · next check ${ar.nextRun}` : ""}</span>
          : <><span className="badge bad" title={ar.via}>Automatic renewal is off ({ar.via})</span>
              {!ar.via.startsWith("/") && <button className="btn" disabled={working} onClick={() => void fixRenewal()}>Turn on</button>}</>)
          : <span className="badge bad">No automatic renewal set up</span>)}
        {st?.version && <span className="faint">certbot {st.version}</span>}
        <span className="spacer" />
        {st && <button className="btn" disabled={working || st.certificates.length === 0} title="A rehearsal: renews every certificate against Let's Encrypt's test servers, so you know the automatic renewal will work (for example after changing nginx, DNS or the firewall). Nothing changes on the server." onClick={() => renew(null, "dryRun")}><FlaskConical size={13} /> Test renewal</button>}
        {st && <button className="btn primary" disabled={working} onClick={() => setIssuing([])}><Plus size={13} /> New certificate</button>}
        <button className="icon-btn" aria-label="Refresh" onClick={reload}><RefreshCw size={14} className={loading ? "spin" : ""} /></button>
      </div>
      {job && !issuing && <div className="job-bar"><JobProgress job={job} /></div>}
      {error && <div className="empty"><div><h3>Couldn't read certificates</h3><p>{error.message}</p><Why service="certbot" text={error.message} /><button className="btn" onClick={reload}>Try again</button></div></div>}
      {st?.error && <div className="notice">{st.busy && <RefreshCw size={13} className="spin" style={{ marginRight: 6, verticalAlign: -2 }} />}{st.error}<Why service="certbot" text={st.error} /></div>}
      {st && !st.error && st.certificates.length === 0 && (
        <div className="empty"><div>
          <Lock size={28} className="faint" />
          <h3>No certificates yet</h3>
          <p>Get a free HTTPS certificate from Let's Encrypt for a domain that points at this server.</p>
          <button className="btn primary" onClick={() => setIssuing([])}><Plus size={13} /> New certificate</button>
        </div></div>
      )}
      {st && sorted.length > 0 && (
        <div className="split">
          <div className="scroll">
            <table className="table">
              <thead><tr><th>Domains</th><th className="wide-only">Expires</th><th>Status</th><th className="wide-only">Key</th></tr></thead>
              <tbody>
                {sorted.map((c) => (
                  <tr key={c.name} className={`click ${cur?.name === c.name ? "sel" : ""}`} onClick={() => setSel(c.name)}>
                    <td className="mono fills"><div className="cell-clip" style={{ maxWidth: 300 }} title={c.domains.join(" ")}>{c.domains.join(", ")}</div></td>
                    <td className="muted nowrap wide-only">{c.expires ? new Date(c.expires).toLocaleDateString() : "—"}</td>
                    <td className="nowrap"><DaysLeft c={c} />{sites && waiting(c, sites).length > 0 ? <> <span className="badge warn">Not connected</span></> : renewalProblem(c, sites) ? <> <span className="badge warn">Renewal needs care</span></> : null}</td>
                    <td className="faint wide-only">{c.keyType ?? "—"}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <aside className="drawer">
            <PaneClose />
            {cur && (
              <>
                <div className="drawer-head"><h3 className="mono" style={{ wordBreak: "break-all" }}>{cur.name}</h3><div className="muted">{cur.status || "—"}</div></div>
                <div className="actions">
                  <button className="btn" disabled={working} onClick={() => renew(cur.name, "dryRun")}><FlaskConical size={13} /> Test renewal</button>
                  <button className="btn" disabled={working} onClick={() => renew(cur.name, "force")}><RotateCw size={13} /> Renew now</button>
                  <button className="btn" disabled={working} onClick={() => setRenaming(cur)}><PencilLine size={13} /> Add or remove names</button>
                  <button className="btn danger" disabled={working} onClick={() => remove(cur)}><Trash2 size={13} /> Delete</button>
                </div>
                {waits.length > 0 && (
                  <div className="alert cert-note cert-gap">
                    <span>nginx serves {waits.join(", ")} without HTTPS, although this certificate covers it.</span>
                    <button className="btn primary" disabled={working} onClick={() => void connect(cur, waits)}>Connect to nginx</button>
                  </div>
                )}
                {problem === "noReload" && (
                  <div className="alert cert-note cert-gap">
                    <span>It renews, but nothing tells the web server. Visitors would keep getting the old certificate until it expires.</span>
                    <button className="btn primary" disabled={working} onClick={() => void fixRenewal()}>Reload after renewals</button>
                  </div>
                )}
                {problem === "manual" && (
                  <div className="alert cert-gap">It was requested by hand, so it can't renew by itself. Use "Add or remove names" to request it again with the same names in a way that can.</div>
                )}
                <LiveCheck key={cur.name} c={cur} className="cert-gap" />
                <dl className="kv">
                  <dt>Covers</dt><dd className="mono">{cur.domains.join("\n")}</dd>
                  <dt>Expires</dt><dd>{cur.expires ? new Date(cur.expires).toLocaleString() : "—"}</dd>
                  {sites && <><dt>Used by</dt><dd className="mono">{[...new Set(sites.filter((x) => usesCert(cur, x)).map((x) => x.file))].join("\n") || "—"}</dd></>}
                  <dt>Key type</dt><dd>{cur.keyType ?? "—"}</dd>
                  <dt>Certificate</dt><dd className="mono">{cur.certificatePath ?? "—"}</dd>
                  <dt>Private key</dt><dd className="mono">{cur.privateKeyPath ?? "—"}</dd>
                </dl>
                <p className="footnote">Point a web server at the certificate file (fullchain.pem) and the private key. The private key never leaves the server.</p>
              </>
            )}
          </aside>
        </div>
      )}
      {issuing && st && <IssueDialog s={s} status={st} initialDomains={issuing} onClose={() => setIssuing(null)} onDone={show} />}
      {renaming && st && <IssueDialog s={s} status={st} initialDomains={renaming.domains} change={renaming} onClose={() => setRenaming(null)} onDone={show} />}
      {output && (
        <Modal title={output.title} wide onClose={() => setOutput(null)} footer={<button className="btn primary" onClick={() => setOutput(null)}>Close</button>}>
          <pre className="output" style={{ maxHeight: 420 }}>{[output.out.stdout, output.out.stderr].filter((x) => x.trim()).join("\n") || "certbot printed nothing."}</pre>
        </Modal>
      )}
    </div>
  );
}

/** The engine's note when it got the certificate without letting certbot change nginx (no site of its own serves the name). */
export function certOnlyNote(stdout: string): string | null {
  const line = stdout.split("\n").find((l) => l.startsWith("Orbital got the certificate only"));
  return line ? line.trim() : null;
}
