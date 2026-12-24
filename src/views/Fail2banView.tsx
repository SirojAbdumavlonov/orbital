import { Why } from "../components/Why";
import { PaneClose } from "../components/PaneClose";
import { Ban, FileText, Lock, FolderOpen, Layers, Play, RefreshCw, ShieldCheck, ShieldOff } from "lucide-react";
import { useEffect, useState } from "react";
import { confirm, Modal, Rows, Skeleton } from "../components/ui";
import { api, asApiError, BlockList, Fail2banStatus, JailOption, JailSetting, SshProtection } from "../lib/api";
import { runJob } from "../lib/jobs";
import { seconds, useRemote, withSafetyOverride } from "../lib/remote";
import { SessionState, useStoreKeys } from "../store";
import { useKept } from "../lib/kept";

/** Fail2ban jails: who is banned, unban or ban an address, and where each jail looks. */
export function Fail2banView({ s }: { s: SessionState }) {
  const { toast, openFile, showFolder, detectTools } = useStoreKeys("toast", "openFile", "showFolder", "detectTools");
  const sid = s.info.id;
  const tool = s.tools?.find((t) => t.id === "fail2ban");
  const { data: st, setData, error, loading, reload } = useRemote(() => api.fail2banStatus(sid), [sid]);
  const [sel, setSel] = useKept<string | null>(`${s.info.id}:fail2ban:sel`, null);
  const [banIp, setBanIp] = useState("");
  const [unbanAll, setUnbanAll] = useState(false);
  const [anyIp, setAnyIp] = useState("");
  const [busy, setBusy] = useState(false);
  const [protecting, setProtecting] = useState(false);
  const [moreJails, setMoreJails] = useState<string | null>(null);
  // Blocks for good live in the firewall; a fail2ban ban ends after the jail's ban time.
  const [blocks, setBlocks] = useState<BlockList | null>(null);
  const loadBlocks = () => api.blockedAddresses(sid).then(setBlocks).catch(() => setBlocks(null));
  useEffect(() => { void loadBlocks(); }, [sid]);
  // Bans happen on their own: look again every 20 seconds while this tab is open, and when the window comes back.
  useEffect(() => {
    const t = setInterval(() => { if (document.visibilityState === "visible") { void reload(); void loadBlocks(); } }, 20_000);
    const on = () => { if (document.visibilityState === "visible") void reload(); };
    document.addEventListener("visibilitychange", on);
    return () => { clearInterval(t); document.removeEventListener("visibilitychange", on); };
  }, [sid]);

  const jail = st?.jails.find((j) => j.name === sel) ?? st?.jails[0] ?? null;
  const jailLocal = tool?.paths.find((p) => p.path === "/etc/fail2ban/jail.local");

  async function run(what: string, fn: () => Promise<Fail2banStatus>, done: string) {
    setBusy(true);
    try {
      setData(await fn());
      toast({ kind: "success", title: done });
      return true;
    } catch (e) {
      // Banning this connection's own address is refused outright; the message says why.
      const err = asApiError(e);
      toast({ kind: "error", title: `Couldn't ${what}`, body: err.data?.output ?? err.message });
      return false;
    } finally {
      setBusy(false);
    }
  }

  const unban = (ip: string, j: string | null) => run("unban", () => api.fail2banUnban(sid, j, ip), j ? `${ip} unbanned from ${j}` : `${ip} unbanned everywhere`);

  async function ban() {
    if (!jail) return;
    const ip = banIp.trim();
    const ok = await confirm({ title: `Ban ${ip}?`, body: `${ip} won't be able to reach the services ${jail.name} protects for ${seconds(jail.bantime)}.`, confirmLabel: "Ban", danger: true });
    if (ok && (await run("ban", () => api.fail2banBan(sid, jail.name, ip), `${ip} banned in ${jail.name}`))) setBanIp("");
  }

  /** Deny the address in the firewall until unblocked, not just for the jail's ban time. */
  async function block(raw: string) {
    const ip = raw.trim();
    if (!ip) return;
    const ok = await confirm({
      title: `Block ${ip} permanently?`,
      body: <>A firewall rule will drop everything from <span className="mono">{ip}</span>, on every port, until you unblock it here. Unlike a ban, it doesn't run out and survives restarts.</>,
      confirmLabel: "Block permanently",
      danger: true,
    });
    if (!ok) return;
    setBusy(true);
    try {
      setBlocks(await api.blockAddress(sid, ip));
      toast({ kind: "success", title: `${ip} blocked permanently` });
      if (ip === banIp.trim()) setBanIp("");
    } catch (e) {
      const err = asApiError(e);
      toast({ kind: "error", title: "Couldn't block it", body: err.data?.output ?? err.message });
    } finally {
      setBusy(false);
    }
  }

  async function unblock(ip: string) {
    setBusy(true);
    try {
      setBlocks(await api.unblockAddress(sid, ip));
      toast({ kind: "success", title: `${ip} unblocked` });
    } catch (e) {
      toast({ kind: "error", title: "Couldn't unblock it", body: asApiError(e).message });
    } finally {
      setBusy(false);
    }
  }
  const blockedNow = (ip: string) => !!blocks?.addresses.includes(ip);
  const blockBtn = (ip: string) => blockedNow(ip)
    ? <span className="badge" title="Blocked in the firewall until you unblock it" style={{ marginRight: 6 }}><Lock size={10} /> blocked</span>
    : <button className="btn" disabled={busy || ip === st?.clientIp} title="Block in the firewall until you unblock it" onClick={() => void block(ip)}><Lock size={13} /> Block permanently</button>;

  async function start() {
    if (!tool?.unit) return;
    setBusy(true);
    try {
      await api.serviceAction(sid, tool.unit, "start");
      toast({ kind: "success", title: "fail2ban started" });
    } catch (e) {
      toast({ kind: "error", title: "Couldn't start fail2ban", body: asApiError(e).message });
    } finally {
      setBusy(false);
      detectTools(sid);
      reload();
    }
  }

  const banned = st?.jails.reduce((n, j) => n + j.currentlyBanned, 0) ?? 0;
  return (
    <div className="view">
      <div className="toolbar">
        {st && (st.running ? <span className="badge ok">Running</span> : <span className="badge bad">Not running</span>)}
        {st?.version && <span className="faint">fail2ban {st.version}</span>}
        {st?.running && <span className="faint">{st.jails.length} jails · {banned} addresses banned now</span>}
        <span className="spacer" />
        {jailLocal
          ? <button className="btn" onClick={() => openFile(sid, jailLocal.path)}><FileText size={13} /> Edit jail.local</button>
          : <button className="btn" onClick={() => showFolder(sid, "/etc/fail2ban")}><FolderOpen size={13} /> Open /etc/fail2ban</button>}
        {st && <button className="btn primary" disabled={busy} onClick={() => setProtecting(true)}><ShieldCheck size={13} /> Protect SSH</button>}
        {st && <button className="btn" disabled={busy} onClick={() => setMoreJails("")}><Layers size={13} /> More jails</button>}
        {st?.running && <button className="btn" disabled={busy} onClick={() => setUnbanAll(true)}><ShieldOff size={13} /> Unban an address</button>}
        <button className="icon-btn" aria-label="Refresh" onClick={reload}><RefreshCw size={14} className={loading ? "spin" : ""} /></button>
      </div>
      {error && <div className="empty"><div><h3>Couldn't read fail2ban</h3><p>{error.message}</p><Why service="fail2ban" text={error.message} /><button className="btn" onClick={reload}>Try again</button></div></div>}
      {!st && !error && <Skeleton rows={6} />}
      {st && !st.running && (
        <div className="empty"><div>
          <h3>fail2ban isn't running</h3>
          <p>Nothing is being banned. {st.error}</p><Why service="fail2ban" text={st.error} />
          {tool?.unit && <button className="btn primary" disabled={busy} onClick={start}><Play size={13} /> Start fail2ban</button>}
        </div></div>
      )}
      {st?.running && (
        <div className="split">
          <div className="scroll">
            <table className="table">
              <thead><tr><th>Jail</th><th className="num">Banned now</th><th className="num">Bans in total</th><th className="num">Failures now</th><th className="wide-only">Watching</th></tr></thead>
              <Rows>
                {st.jails.map((j) => (
                  <tr key={j.name} className={`click ${jail?.name === j.name ? "sel" : ""}`} onClick={() => setSel(j.name)}>
                    <td className="mono"><b>{j.name}</b></td>
                    <td className="num">{j.currentlyBanned > 0 ? <span className="badge bad">{j.currentlyBanned}</span> : 0}</td>
                    <td className="num muted">{j.totalBanned}</td>
                    <td className="num muted">{j.currentlyFailed}</td>
                    <td className="mono faint wide-only"><div className="cell-clip" style={{ maxWidth: 260 }} title={j.watching.join(" ")}>{j.watching.join(" ") || "—"}</div></td>
                  </tr>
                ))}
              </Rows>
            </table>
            {st.jails.length === 0 && <div className="empty" style={{ flex: "none" }}><p>No jails are enabled. <button className="link-btn" onClick={() => setProtecting(true)}>Protect SSH</button> turns on the sshd jail with limits you choose.</p></div>}
            <div className="section-title">Banned now{banned ? ` · ${banned}` : ""}</div>
            {banned === 0 ? <p className="faint" style={{ margin: "0 16px", fontSize: 12.5 }}>Nobody is banned right now.</p> : (
              <table className="table">
                <thead><tr><th>Address</th><th className="wide-only">Jail</th><th /></tr></thead>
                <Rows>
                  {st.jails.flatMap((j) => j.banned.map((ip) => (
                    <tr key={`${j.name}:${ip}`}>
                      <td className="mono">{ip}{ip === st.clientIp && <span className="badge amber" style={{ marginLeft: 6 }}>you</span>}</td>
                      <td className="mono faint wide-only">{j.name}</td>
                      <td style={{ textAlign: "right" }}>{blockBtn(ip)} <button className="btn" disabled={busy} onClick={() => unban(ip, j.name)}>Unban</button></td>
                    </tr>
                  )))}
                </Rows>
              </table>
            )}
            <div className="section-title">Blocked permanently{blocks?.addresses.length ? ` · ${blocks.addresses.length}` : ""}</div>
            {!blocks ? <p className="faint" style={{ margin: "0 16px", fontSize: 12.5 }}>Couldn't read the firewall.</p>
              : !blocks.installed ? <p className="faint" style={{ margin: "0 16px", fontSize: 12.5 }}>Blocking for good uses a firewall (ufw or firewalld), and none is installed here. Bans above end after the jail's ban time.</p>
              : !blocks.active ? <p className="faint" style={{ margin: "0 16px", fontSize: 12.5 }}>The firewall is off, so permanent blocks can't be enforced. Turn it on in the Firewall tab first.</p>
              : blocks.addresses.length === 0 ? <p className="faint" style={{ margin: "0 16px", fontSize: 12.5 }}>Nothing is blocked permanently. Bans end after the jail's ban time; <i>Block permanently</i> keeps an address out until you unblock it.</p>
              : (
                <table className="table">
                  <thead><tr><th>Address</th><th>Until</th><th /></tr></thead>
                  <Rows>
                    {blocks.addresses.map((ip) => (
                      <tr key={ip}>
                        <td className="mono">{ip}</td>
                        <td className="faint">you unblock it</td>
                        <td style={{ textAlign: "right" }}><button className="btn" disabled={busy} onClick={() => void unblock(ip)}>Unblock</button></td>
                      </tr>
                    ))}
                  </Rows>
                </table>
              )}
            <p className="footnote">A jail watches a log for failed logins. After <i>max retry</i> failures within <i>find time</i>, the address is banned for <i>ban time</i>, then let in again.{st.clientIp && <> This connection comes from <span className="mono">{st.clientIp}</span>.</>}</p>
          </div>
          <aside className="drawer">
            <PaneClose />
            {!jail ? <div className="empty"><p>Select a jail.</p></div> : (
              <>
                <div className="drawer-head"><h3 className="mono">{jail.name}</h3><div className="muted">{jail.currentlyBanned} banned now, {jail.totalBanned} since fail2ban started</div></div>
                <dl className="kv">
                  <dt>Bans after</dt><dd>{jail.maxretry ?? "—"} failures within {seconds(jail.findtime)}</dd>
                  <dt>Ban lasts</dt><dd>{seconds(jail.bantime)}</dd>
                  <dt>Never bans</dt><dd className="mono">{jail.ignoreIp.join(", ") || "—"}</dd>
                </dl>
                <div className="actions" style={{ paddingTop: 0 }}>
                  {jail.name === "sshd"
                    ? <button className="btn" onClick={() => setProtecting(true)}><ShieldCheck size={13} /> Change SSH limits</button>
                    : <button className="btn" onClick={() => setMoreJails(jail.name)}><Layers size={13} /> Change limits</button>}
                </div>
                <div className="section-title">Banned addresses</div>
                <div className="scroll" style={{ flex: "none", maxHeight: 280 }}>
                  <table className="table"><Rows>
                    {jail.banned.map((ip) => (
                      <tr key={ip}>
                        <td className="mono">{ip}{ip === st.clientIp && <span className="badge amber" style={{ marginLeft: 6 }}>you</span>}</td>
                        <td style={{ textAlign: "right" }}>{blockBtn(ip)} <button className="btn" disabled={busy} onClick={() => unban(ip, jail.name)}>Unban</button></td>
                      </tr>
                    ))}
                  </Rows></table>
                  {jail.banned.length === 0 && <div className="empty" style={{ flex: "none", padding: 12 }}><p>Nobody is banned in this jail.</p></div>}
                </div>
                <div className="section-title">Ban an address</div>
                <div className="actions" style={{ paddingTop: 0, flexWrap: "nowrap", borderBottom: 0 }}>
                  <input className="input mono" style={{ flex: 1, width: "auto" }} placeholder="203.0.113.7" value={banIp} onChange={(e) => setBanIp(e.target.value)} onKeyDown={(e) => e.key === "Enter" && banIp.trim() && ban()} />
                  <button className="btn danger" disabled={busy || !banIp.trim()} onClick={ban} title={`For ${seconds(jail.bantime)}`}><Ban size={13} /> Ban</button>
                  <button className="btn danger" disabled={busy || !banIp.trim() || !blocks?.active} onClick={() => void block(banIp)} title={blocks?.active ? "Until you unblock it (firewall rule)" : "Needs the firewall (ufw) on"}><Lock size={13} /> Block permanently</button>
                </div>
                <p className="footnote" style={{ marginTop: 0 }}>A ban lasts {seconds(jail.bantime)}. Block permanently keeps the address out until you unblock it.</p>
              </>
            )}
          </aside>
        </div>
      )}
      {moreJails !== null && <JailsDialog sid={sid} focus={moreJails} onClose={() => setMoreJails(null)} onDone={(x) => { setData(x); setMoreJails(null); }} />}
      {protecting && <ProtectDialog sid={sid} clientIp={st?.clientIp ?? null} onClose={() => setProtecting(false)} onDone={(x) => { setData(x); setProtecting(false); }} />}
      {unbanAll && (
        <Modal title="Unban an address" subtitle="Removes the address from every jail, for example when you locked yourself out from another machine." onClose={() => setUnbanAll(false)}
          footer={<><button className="btn" onClick={() => setUnbanAll(false)}>Cancel</button><button className="btn primary" disabled={busy || !anyIp.trim()} onClick={async () => { if (await unban(anyIp.trim(), null)) { setUnbanAll(false); setAnyIp(""); } }}>Unban everywhere</button></>}>
          <label className="field"><span>IP address</span><input className="input mono" autoFocus placeholder="203.0.113.7" value={anyIp} onChange={(e) => setAnyIp(e.target.value)} /></label>
        </Modal>
      )}
    </div>
  );
}

const BAN_CHOICES: [number, string][] = [[10, "10 minutes"], [60, "1 hour"], [1440, "1 day"], [10080, "1 week"], [-1, "For good"]];

/** 40 failed logins within 12 hours ban for a day: for attackers who stay under the quick limit. */
const SLOW_DEFAULTS = { slow: true, slowMaxRetry: 40, slowFindTimeMins: 720, slowBanTimeMins: 1440 };

/** Fail2ban → Protect SSH: how many failed logins, within how long, ban for how long. */
function ProtectDialog({ sid, clientIp, onClose, onDone }: { sid: string; clientIp: string | null; onClose: () => void; onDone: (st: Fail2banStatus) => void }) {
  const [p, setP] = useState<SshProtection | null>(null);
  const [saved, setSaved] = useState(false);
  const [extra, setExtra] = useState("");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => {
    api.fail2banProtection(sid).then((x) => {
      setSaved(!!x);
      const base: SshProtection = x ?? { maxRetry: 5, findTimeMins: 10, banTimeMins: 60, increment: true, ignoreSelf: true, recidive: true, ignore: [], ...SLOW_DEFAULTS };
      // The saved list includes this computer's address when it was kept out; show it as the checkbox instead.
      const ignoreSelf = x ? !!clientIp && x.ignore.includes(clientIp) : true;
      setP({ ...base, ignoreSelf: x ? ignoreSelf : true, ignore: base.ignore.filter((i) => i !== clientIp) });
      setExtra(base.ignore.filter((i) => i !== clientIp).join(" "));
    }, () => setP({ maxRetry: 5, findTimeMins: 10, banTimeMins: 60, increment: true, ignoreSelf: true, recidive: true, ignore: [], ...SLOW_DEFAULTS }));
  }, [sid]);
  if (!p) return null;
  const set = (x: Partial<SshProtection>) => setP({ ...p, ...x });
  const go = async () => {
    setBusy(true);
    setProblem(null);
    const protection = { ...p, ignore: extra.split(/[\s,]+/).filter(Boolean) };
    try {
      const st = await withSafetyOverride(
        (force) => runJob((pr) => api.fail2banProtect(sid, protection, force, pr), { key: `f2b-protect:${sid}`, title: "Protecting SSH with Fail2ban", sid, done: () => "SSH protection is on" }),
        "this could lock you out",
      );
      if (st) onDone(st);
    } catch (e) {
      setProblem(asApiError(e).message.replace(/^Invalid input: /, ""));
    } finally {
      setBusy(false);
    }
  };
  const banLabel = p.banTimeMins === -1 ? "for good" : BAN_CHOICES.find(([m]) => m === p.banTimeMins)?.[1] ?? `${p.banTimeMins} minutes`;
  return (
    <Modal title="Protect SSH" subtitle="Ban addresses that keep failing to sign in. Written to Orbital's own Fail2ban file (the stock ones aren't changed), checked by fail2ban before it's kept." keepOnOutsideClick onClose={onClose}
      footer={<><button className="btn" onClick={onClose}>Cancel</button><button className="btn primary" disabled={busy} onClick={go}>{busy ? "Applying…" : saved ? "Save" : "Turn on"}</button></>}>
      <div className="route-form">
        <div className="protect-row">
          Ban after
          <input className="input mono" style={{ width: 64 }} type="number" min={2} max={20} value={p.maxRetry} onChange={(e) => set({ maxRetry: Number(e.target.value) || 0 })} aria-label="Failed attempts" />
          failed logins within
          <input className="input mono" style={{ width: 72 }} type="number" min={1} max={1440} value={p.findTimeMins} onChange={(e) => set({ findTimeMins: Number(e.target.value) || 0 })} aria-label="Minutes" />
          minutes
        </div>
        <div className="field">
          <span>Ban for</span>
          <div className="segmented">
            {BAN_CHOICES.map(([m, label]) => <button key={m} className={p.banTimeMins === m ? "on" : ""} onClick={() => set({ banTimeMins: m })}>{label}</button>)}
          </div>
        </div>
        <label className="check"><input type="checkbox" checked={p.slow} onChange={(e) => set({ slow: e.target.checked })} /> Also catch slow attacks</label>
        {p.slow && (
          <div className="protect-row" style={{ paddingLeft: 24 }}>
            Ban after
            <input className="input mono" style={{ width: 70 }} type="number" min={10} max={1000} value={p.slowMaxRetry} onChange={(e) => set({ slowMaxRetry: Number(e.target.value) || 0 })} aria-label="Failed attempts for slow attacks" />
            failed logins within
            <input className="input mono" style={{ width: 64 }} type="number" min={1} max={168} value={Math.round(p.slowFindTimeMins / 60)} onChange={(e) => set({ slowFindTimeMins: (Number(e.target.value) || 0) * 60 })} aria-label="Hours for slow attacks" />
            hours, for
            <select className="input" style={{ width: 110 }} value={p.slowBanTimeMins} onChange={(e) => set({ slowBanTimeMins: Number(e.target.value) })} aria-label="Ban slow attackers for">
              {BAN_CHOICES.map(([m, label]) => <option key={m} value={m}>{label.toLowerCase()}</option>)}
            </select>
          </div>
        )}
        <label className="check"><input type="checkbox" checked={p.increment} disabled={p.banTimeMins === -1} onChange={(e) => set({ increment: e.target.checked })} /> Ban repeat offenders longer each time (doubling, up to a week)</label>
        <label className="check"><input type="checkbox" checked={p.recidive} onChange={(e) => set({ recidive: e.target.checked })} /> Ban addresses banned 5 times in a day for a week (all services)</label>
        <label className="check"><input type="checkbox" checked={p.ignoreSelf} onChange={(e) => set({ ignoreSelf: e.target.checked })} /> Never ban this computer{clientIp ? <> (<span className="mono">{clientIp}</span>)</> : ""}</label>
        <label className="field">
          <span>Also never ban</span>
          <input className="input mono" value={extra} onChange={(e) => setExtra(e.target.value)} placeholder="198.51.100.0/24 203.0.113.5" />
          <span className="hint">Your office or VPN addresses, separated by spaces.</span>
        </label>
        <p className="faint" style={{ margin: 0, fontSize: 12.5 }}>So: {p.maxRetry} wrong passwords or keys within {p.findTimeMins} min from one address and it's blocked {banLabel}.{p.slow ? ` A slower attacker is blocked after ${p.slowMaxRetry} within ${Math.round(p.slowFindTimeMins / 60)} h.` : ""}</p>
        {problem && <div className="alert" style={{ whiteSpace: "pre-wrap" }}>{problem}</div>}
      </div>
    </Modal>
  );
}

/** Fail2ban → More jails: turn on jails for other services this server runs, and set each one's limits. */
function JailsDialog({ sid, focus, onClose, onDone }: { sid: string; focus: string; onClose: () => void; onDone: (st: Fail2banStatus) => void }) {
  const [opts, setOpts] = useState<JailOption[] | null>(null);
  const [edits, setEdits] = useState<Record<string, JailSetting>>({});
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => {
    api.fail2banJailOptions(sid).then((o) => {
      setOpts(o);
      setEdits(Object.fromEntries(o.filter((x) => x.setting).map((x) => [x.name, x.setting!])));
    }, (e) => setProblem(asApiError(e).message));
  }, [sid]);
  const set = (name: string, x: Partial<JailSetting>) =>
    setEdits((e) => ({ ...e, [name]: { ...(e[name] ?? { name, enabled: true, maxRetry: 5, findTimeMins: 10, banTimeMins: 60 }), ...x } }));
  const go = async () => {
    setBusy(true);
    setProblem(null);
    try {
      const st = await runJob((p) => api.fail2banSetJails(sid, Object.values(edits), p), { key: `f2b-jails:${sid}`, title: "Changing Fail2ban jails", sid, done: () => "Fail2ban jails changed" });
      onDone(st);
    } catch (e) {
      setProblem(asApiError(e).message.replace(/^Invalid input: /, ""));
    } finally {
      setBusy(false);
    }
  };
  const list = (opts ?? []).slice().sort((a, b) => Number(b.available) - Number(a.available) || Number(b.name === focus) - Number(a.name === focus));
  return (
    <Modal title="Jails for other services" wide keepOnOutsideClick onClose={onClose}
      subtitle="Ban addresses that keep failing on websites, mail, FTP or the database, like Protect SSH does for SSH. Only these services' ports are blocked. Written to Orbital's own file and checked by fail2ban first."
      footer={<><button className="btn" onClick={onClose}>Cancel</button><button className="btn primary" disabled={busy || !opts || Object.keys(edits).length === 0} onClick={go}>{busy ? "Applying…" : "Save"}</button></>}>
      {!opts && !problem && <p className="faint">Looking at what this server runs…</p>}
      <div className="jail-options">
        {list.map((o) => {
          const e = edits[o.name];
          const on = !!e?.enabled;
          return (
            <div key={o.name} className={`jail-option ${o.available ? "" : "off"} ${o.name === focus ? "focus" : ""}`}>
              <label className="check" title={o.available ? undefined : `Needs ${o.log}`}>
                <input type="checkbox" checked={on} disabled={!o.available && !on} onChange={(ev) => set(o.name, { enabled: ev.target.checked })} />
                <span><b>{o.label}</b><small className="faint">{o.available ? o.hint : `Not on this server (no ${o.log})`}</small></span>
              </label>
              {on && (
                <div className="protect-row">
                  Ban after
                  <input className="input mono" style={{ width: 58 }} type="number" min={2} max={20} value={e.maxRetry} onChange={(ev) => set(o.name, { maxRetry: Number(ev.target.value) || 0 })} aria-label={`${o.name} failed attempts`} />
                  failures within
                  <input className="input mono" style={{ width: 66 }} type="number" min={1} max={1440} value={e.findTimeMins} onChange={(ev) => set(o.name, { findTimeMins: Number(ev.target.value) || 0 })} aria-label={`${o.name} minutes`} />
                  min, for
                  <select className="input" value={e.banTimeMins} onChange={(ev) => set(o.name, { banTimeMins: Number(ev.target.value) })} aria-label={`${o.name} ban length`}>
                    {BAN_CHOICES.map(([m, label]) => <option key={m} value={m}>{label.toLowerCase()}</option>)}
                    {!BAN_CHOICES.some(([m]) => m === e.banTimeMins) && <option value={e.banTimeMins}>{e.banTimeMins} minutes</option>}
                  </select>
                </div>
              )}
            </div>
          );
        })}
      </div>
      {problem && <div className="alert" style={{ whiteSpace: "pre-wrap", marginTop: 10 }}>{problem}</div>}
    </Modal>
  );
}
