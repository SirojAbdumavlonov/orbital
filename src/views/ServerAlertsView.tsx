import { AlertTriangle, ArrowUpCircle, BellOff, BellRing, Sun, CheckCircle2, Pause, Play, RefreshCw, Send, Settings2, ShieldCheck, Trash2, XCircle } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { CrashGuard } from "../components/CrashGuard";
import { JobProgress } from "../components/JobProgress";
import { ChannelDialog } from "../components/NotifyChannels";
import { confirm } from "../components/ui";
import { api, asApiError, NotifyChannel, WatchChecks, WatchSetup, WatchStatus, WatchThresholds } from "../lib/api";
import { runJob, useRunningJob } from "../lib/jobs";
import { recordCronFailures } from "../lib/cronFailures";
import { useRemote } from "../lib/remote";
import { deliveryView, keyLabel, useWatched, watchActivity, watchedChannel } from "../lib/serverWatch";
import { useWatcherUpdates } from "../lib/watcherUpdates";
import { openSetting } from "../lib/settingsSearch";
import { DEFAULT_THRESHOLDS, useSettings } from "../lib/settings";
import { SessionState, useStore } from "../store";

const CHECKS: { id: keyof WatchChecks; label: string; hint: string }[] = [
  { id: "disk", label: "Disks filling up or failing", hint: "every local disk, running out of file entries, and SMART health" },
  { id: "memory", label: "Memory running out", hint: "when it stays that way" },
  { id: "load", label: "CPU overloaded", hint: "when it stays that way" },
  { id: "services", label: "Services down", hint: "failed (at once), or set to start but not running; a firewall that didn't start" },
  { id: "containers", label: "Containers in trouble", hint: "restarting, unhealthy, dead, or stopped with an error" },
  { id: "restart", label: "The server restarted", hint: "noticed on its first check after starting" },
  { id: "certificates", label: "HTTPS certificates about to expire", hint: "Let's Encrypt, less than 14 days left" },
  { id: "backups", label: "Backups that failed", hint: "scheduled in Orbital's Backups tab" },
  { id: "configs", label: "Web server configs with errors", hint: "nginx, Apache, HAProxy: the next reload would fail" },
  { id: "logins", label: "Sign-ins from new addresses", hint: "SSH sign-in from an address this server hasn't seen before" },
  { id: "weberrors", label: "Web server errors", hint: "a fifth or more of recent requests answered with a 5xx error" },
  { id: "cron", label: "Cron jobs that failed", hint: "with the exit code; cron is asked to record them (Debian and Ubuntu)" },
];

const ALL_ON: WatchChecks = { disk: true, memory: true, load: true, services: true, containers: true, restart: true, certificates: true, backups: true, configs: true, logins: true, weberrors: true, cron: true };

const clean = (e: unknown) => asApiError(e).message.replace(/^Invalid input: /, "");

/**
 * Server alerts: a small watcher on the server checks it every minute and
 * sends Telegram messages itself, so alerts arrive while Orbital is closed.
 */
export function ServerAlertsView({ s }: { s: SessionState }) {
  const sid = s.info.id;
  const { data: st, error, loading, reload } = useRemote(() => api.watchStatus(sid), [sid]);
  const job = useRunningJob(`watch:${sid}`);
  const [editing, setEditing] = useState(false);
  const note = useWatched((w) => w.note);
  useEffect(() => {
    if (!st) return;
    note(s.profile.id, watchedChannel(st), st.chatId);
    const w = useWatcherUpdates.getState();
    w.seen(s.profile.id, st.installed ? st.version ?? "unknown" : null);
    if (!st.installed || !st.updateAvailable) w.notice(s.profile.id, null);
  }, [st, s.profile.id]);

  if (error) return <div className="empty"><div><h3>Couldn't read the server alerts' state</h3><p>{error.message}</p><button className="btn" onClick={reload}>Try again</button></div></div>;
  if (!st) return <div className="empty"><div><RefreshCw size={22} className="spin faint" /></div></div>;

  return (
    <div className="view">
      <div className="toolbar">
        <BellRing size={15} className="faint" />
        <b>Server alerts</b>
        {st.installed && <span className="faint">{st.active ? "on" : "paused"}{st.version ? ` · v${st.version}` : ""}{st.scheduler === "cron" ? " · cron" : ""}</span>}
        <span className="spacer" />
        <button className="icon-btn" aria-label="Refresh" onClick={reload}><RefreshCw size={14} className={loading ? "spin" : ""} /></button>
      </div>
      {job && <div className="job-bar"><JobProgress job={job} /></div>}
      <div className="scroll agent">
        {!st.installed || editing ? (
          <Setup s={s} st={st} onDone={() => { setEditing(false); reload(); }} onCancel={st.installed ? () => setEditing(false) : undefined} />
        ) : (
          <Installed s={s} st={st} reload={reload} onEdit={() => setEditing(true)} />
        )}
      </div>
    </div>
  );
}

function Setup({ s, st, onDone, onCancel }: { s: SessionState; st: WatchStatus; onDone: () => void; onCancel?: () => void }) {
  const sid = s.info.id;
  const appLimits = useSettings((x) => x.thresholds) ?? DEFAULT_THRESHOLDS;
  const { data: all, reload: reloadChannels } = useRemote(() => api.notifyChannels(), []);
  const channels = useMemo(() => (all ?? []).filter((c: NotifyChannel) => c.config.kind === "telegram"), [all]);
  const [channelId, setChannelId] = useState(st.channelId ?? "");
  const [checks, setChecks] = useState<WatchChecks>({ ...ALL_ON, ...st.checks });
  const [limits, setLimits] = useState<WatchThresholds>(st.thresholds ?? appLimits);
  const [err, setErr] = useState<string | null>(null);
  const [connecting, setConnecting] = useState(false);
  const [interval, setCheckEvery] = useState(st.interval || 5);
  const job = useRunningJob(`watch:${sid}`);
  // Set up from another computer: its bot isn't in this one's Settings, and
  // doesn't need to be. The settings can be saved with the bot left in place.
  const onServer = st.installed && !st.configError && st.channelId && all && !all.some((c) => c.id === st.channelId) ? st.channelId : null;
  useEffect(() => {
    if (!channelId && channels.length) setChannelId(channels.find((c) => c.enabled)?.id ?? channels[0].id);
  }, [channels]);
  // Coming back from Settings with a new bot: look again.
  useEffect(() => {
    const again = () => document.visibilityState === "visible" && reloadChannels();
    window.addEventListener("focus", again);
    return () => window.removeEventListener("focus", again);
  }, []);

  const num = (k: keyof WatchThresholds, v: string) => setLimits({ ...limits, [k]: Number(v) });
  const setup: WatchSetup = { channelId, checks, thresholds: limits, interval };

  async function install() {
    setErr(null);
    try {
      const r = await runJob((p) => api.watchInstall(sid, setup, p), {
        key: `watch:${sid}`,
        title: st.installed ? "Saving the server alerts' settings" : "Setting up server alerts",
        sid,
        done: (x) => (x.testError ? "Server alerts are set up, but the test message didn't arrive" : "Server alerts are on: a test message was sent"),
      });
      if (r.testError) useStore.getState().toast({ kind: "error", title: "The server couldn't message Telegram", body: r.testError });
      onDone();
    } catch (e) {
      setErr(clean(e));
    }
  }

  return (
    <div className="agent-setup">
      {connecting && (
        <CrashGuard name="Connect Telegram" layer onDismiss={() => setConnecting(false)}>
          <ChannelDialog channel={null} kind="telegram" inSetup onClose={() => setConnecting(false)} onSaved={() => { setConnecting(false); reloadChannels(); }} />
        </CrashGuard>
      )}
      {!st.installed && (
        <div className="agent-intro">
          <p>Get a Telegram message when <b>{s.profile.name}</b> needs attention, and when it's fine again, even while Orbital is closed and this computer is off. A small watcher runs on the server and checks it every few minutes.</p>
          <ul className="agent-safety">
            <li><ShieldCheck size={13} /> One small file run by a timer at the pace you choose: nothing running in between.</li>
            <li><ShieldCheck size={13} /> Each problem is told once, after it lasted, and once when it's fixed; at most 20 messages an hour.</li>
            <li><ShieldCheck size={13} /> If you block the bot or it loses access, it stops sending at once and tells you here why.</li>
            <li><ShieldCheck size={13} /> The bot token is kept on the server where only the administrator can read it.</li>
          </ul>
        </div>
      )}
      {err && <div className="alert">{err}</div>}
      <div className="form">
        <label className="field">
          <span>Send to</span>
          {all && channels.length === 0 && !onServer ? (
            <div className="notice alerts-first">
              <b>First, connect a Telegram bot</b> (2 minutes, once for all your servers): create it with @BotFather, paste its token, and pick the chat that should get the messages. Then come back to this page; the server is set up in one click.
              <div className="row" style={{ gap: 8, marginTop: 8 }}>
                <button className="btn primary" onClick={() => setConnecting(true)}><Send size={13} /> Connect Telegram</button>
                <button className="btn" onClick={() => openSetting({ section: "Monitoring", title: "Also send alerts to", words: "" })}>Other ways (email…)</button>
              </div>
            </div>
          ) : (
            <select className="input" value={channelId} onChange={(e) => setChannelId(e.target.value)} disabled={!all}>
              {onServer && <option value={onServer}>The bot already set up on this server</option>}
              {channels.map((c) => (
                <option key={c.id} value={c.id}>{c.name}{c.config.kind === "telegram" ? ` (${c.config.chatName || c.config.chatId})` : ""}{c.enabled ? "" : " · off in Settings"}</option>
              ))}
            </select>
          )}
          {onServer && channelId === onServer && <small className="hint">Set up from another computer{st.channel ? ` (${st.channel})` : ""}. Its bot stays as it is.</small>}
          <small className="hint">A Telegram channel from Settings → Notifications. Its alerts about this server then come from the server only, not twice.</small>
        </label>

        <label className="field">
          <span>Check the server every</span>
          <select className="input" style={{ width: 180 }} value={interval} onChange={(e) => setCheckEvery(Number(e.target.value))}>
            {[1, 2, 5, 10, 15].map((m) => <option key={m} value={m}>{m === 1 ? "minute" : `${m} minutes`}</option>)}
          </select>
          <small className="hint">Longer pauses mean less work for the server, and alerts arrive a little later.</small>
        </label>

        <div className="section-title" style={{ padding: 0 }}>What to watch</div>
        <div className="watch-checks">
          {CHECKS.map((c) => (
            <label key={c.id} className="check">
              <input type="checkbox" checked={checks[c.id]} onChange={(e) => setChecks({ ...checks, [c.id]: e.target.checked })} />
              <span>{c.label} <span className="faint">· {c.hint}</span></span>
            </label>
          ))}
        </div>

        <div className="watch-limits">
          <label className="field"><span>Disk: warn at %</span><input className="input" type="number" min={50} max={100} value={limits.diskWarn} onChange={(e) => num("diskWarn", e.target.value)} /></label>
          <label className="field"><span>Disk: urgent at %</span><input className="input" type="number" min={50} max={100} value={limits.diskBad} onChange={(e) => num("diskBad", e.target.value)} /></label>
          <label className="field"><span>Memory used %</span><input className="input" type="number" min={50} max={100} value={limits.memBad} onChange={(e) => setLimits({ ...limits, memBad: Number(e.target.value), memWarn: Math.min(limits.memWarn, Number(e.target.value)) })} /></label>
          <label className="field"><span>Load per core</span><input className="input" type="number" min={0.5} max={50} step={0.1} value={limits.loadBad} onChange={(e) => setLimits({ ...limits, loadBad: Number(e.target.value), loadWarn: Math.min(limits.loadWarn, Number(e.target.value)) })} /></label>
        </div>

        <div className="agent-actions">
          <span className="spacer" />
          {onCancel && <button className="btn" onClick={onCancel}>Cancel</button>}
          <button className="btn primary" disabled={!channelId || !!job} onClick={install}><Send size={13} /> {st.installed ? "Save settings" : `Set up on ${s.profile.name}`}</button>
        </div>
        <p className="footnote">Installs <span className="mono">/opt/orbital-watch</span> (and what it needs to run, if missing), with a systemd timer, or cron where there's no systemd. If the whole server goes down it can't message you: an Uptime check in Orbital, or another monitor outside the server, covers that.</p>
      </div>
    </div>
  );
}

function Installed({ s, st, reload, onEdit }: { s: SessionState; st: WatchStatus; reload: () => void; onEdit: () => void }) {
  const sid = s.info.id;
  const { toast } = useStore.getState();
  const job = useRunningJob(`watch:${sid}`);
  const [testing, setTesting] = useState(false);
  const view = deliveryView(st);
  const { data: agent } = useRemote(() => api.agentStatus(sid).catch(() => null), [sid]);
  const note = useWatched((w) => w.note);

  async function test() {
    setTesting(true);
    try {
      const resumed = await api.watchTest(sid);
      toast({ kind: "success", title: resumed ? "Sending again: the test message arrived" : "Test message sent from the server", body: "Check Telegram: if it arrived, alerts will too." });
    } catch (e) {
      toast({ kind: "error", title: "The test message didn't arrive", body: clean(e) });
    } finally {
      setTesting(false);
      reload();
    }
  }
  async function setActive(on: boolean) {
    try {
      await api.watchSetActive(sid, on);
      toast({ kind: "success", title: on ? "Server alerts are on again" : "Server alerts are paused" });
    } catch (e) {
      toast({ kind: "error", title: "That didn't work", body: clean(e) });
    }
    reload();
  }
  async function update() {
    try {
      await runJob((p) => api.watchUpdate(sid, p), { key: `watch:${sid}`, title: "Updating server alerts", sid, done: () => "Server alerts are up to date" });
    } catch {
      /* the job reports it */
    }
    reload();
  }
  async function ignore(key: string, on: boolean) {
    try {
      await api.watchIgnore(sid, key, on);
      toast({ kind: "success", title: on ? `No more messages about ${keyLabel(key)}` : `Watching ${keyLabel(key)} again` });
    } catch (e) {
      toast({ kind: "error", title: "That didn't work", body: clean(e) });
    }
    reload();
  }
  async function setDaily(t: string | null) {
    try {
      await api.watchSetDaily(sid, t);
      toast({ kind: "success", title: t ? `Daily summary at ${t} (server time)` : "Daily summary is off", body: t ? "If it stops arriving, the server or the watcher is down." : undefined });
    } catch (e) {
      toast({ kind: "error", title: "That didn't work", body: clean(e) });
    }
    reload();
  }
  async function remove() {
    if (!(await confirm({ title: `Remove server alerts from ${s.profile.name}?`, body: "The watcher, its settings (with the bot token), its state and its log are deleted from the server. Alerts about this server then come only from Orbital, while it's open.", confirmLabel: "Remove", danger: true }))) return;
    try {
      await api.watchRemove(sid);
      note(s.profile.id, null);
      toast({ kind: "success", title: "Server alerts were removed" });
    } catch (e) {
      toast({ kind: "error", title: "Couldn't remove them", body: clean(e) });
    }
    reload();
  }

  const now = st.now ?? Date.now() / 1000;
  const ago = (t: number | null) => (t ? (now - t < 60 ? "just now" : now - t < 3600 ? `${Math.floor((now - t) / 60)} min ago` : now - t < 86400 ? `${Math.floor((now - t) / 3600)} h ago` : `${Math.floor((now - t) / 86400)} d ago`) : "never");
  const log = st.recent.map(watchActivity).filter(Boolean).reverse().slice(0, 25) as { time: string; text: string; tone?: string }[];
  const Icon = view.tone === "ok" ? CheckCircle2 : view.tone === "warn" ? AlertTriangle : XCircle;

  return (
    <>
      {st.updateAvailable && (
        <div className="agent-update">
          <ArrowUpCircle size={18} />
          <div>
            <b>An update for the watcher is ready</b>
            <div className="faint">This server runs {st.version ? `version ${st.version}` : "an older version"}; Orbital has {st.latestVersion}. Your settings stay.</div>
          </div>
          <button className="btn primary" disabled={!!job} onClick={update}>Update</button>
        </div>
      )}
      <section className={`panel agent-card watch-state ${view.tone}`}>
        <div className="agent-paired">
          <Icon size={18} className={view.tone === "ok" ? "ok-text" : view.tone === "warn" ? "warn-text" : "bad-text"} />
          <div>
            <b>{view.title}</b>
            {view.body && <div className="faint">{view.body}</div>}
            {view.fix && <div className="watch-fix">{view.fix}</div>}
            <div className="faint watch-meta">To {st.channel ?? "Telegram"} · last check {ago(st.lastRun)} · last message {ago(st.lastSent)}{st.dropped ? ` · ${st.dropped} never sent` : ""}</div>
          </div>
        </div>
      </section>

      <div className="agent-actions">
        <button className={`btn ${view.testResumes ? "primary" : ""}`} disabled={!!job || testing} onClick={test}><Send size={13} /> {testing ? "Sending…" : view.testResumes ? "Send a test and start again" : "Send a test message"}</button>
        {st.active
          ? <button className="btn" disabled={!!job} onClick={() => setActive(false)}><Pause size={13} /> Pause</button>
          : <button className="btn" disabled={!!job} onClick={() => setActive(true)}><Play size={13} /> Resume</button>}
        <button className="btn" disabled={!!job} onClick={onEdit}><Settings2 size={13} /> Change settings…</button>
        {!st.updateAvailable && (view.tone === "bad" && !view.testResumes) && <button className="btn" disabled={!!job} onClick={update}><RefreshCw size={13} /> Update</button>}
        <span className="spacer" />
        <button className="btn danger" disabled={!!job} onClick={remove}><Trash2 size={13} /> Remove</button>
      </div>

      {agent?.installed && agent.alerts && (
        <div className="notice">The AI agent on this server sends its own alerts too, so some problems may arrive twice. Turn its alerts off in the AI agent tab if you only want these.</div>
      )}

      <div className="agent-daily">
        <Sun size={14} className="faint" />
        <span>Daily summary in Telegram</span>
        <select className="input" style={{ width: 150, height: 28 }} value={st.daily ?? ""} disabled={!!job} onChange={(e) => setDaily(e.target.value || null)}>
          <option value="">Off</option>
          {["07:00", "08:00", "09:00", "10:00", "12:00", "18:00", "21:00"].map((t) => <option key={t} value={t}>at {t}</option>)}
        </select>
        <span className="faint">"All fine" or what's open, with disks, memory and load, once a day (server time). If it stops arriving, the server or the watcher is down.</span>
      </div>

      {st.checks?.cron && (st.cronLog === "off" || st.cronLog === "none") && (
        <div className="notice notice-act">
          <span>{st.cronLog === "off" ? "Failed cron jobs aren't noticed yet: this server's cron has to be asked to record them." : "Failed cron jobs can't be noticed here: only Debian's and Ubuntu's cron records them. Systemd timers are watched on every server."}</span>
          {st.cronLog === "off" && <button className="btn" disabled={!!job} onClick={async () => { if (await recordCronFailures(sid)) reload(); }}>Record failed jobs…</button>}
        </div>
      )}

      {st.checkErrors.length > 0 && (
        <div className="notice">Couldn't check: {st.checkErrors.map(([k, e]) => `${k} (${e})`).join("; ")}. The rest is still watched.</div>
      )}

      <div className="section-title">Open problems</div>
      {st.problems.length === 0 ? <p className="faint" style={{ padding: "0 16px" }}>Nothing right now.</p> : (
        <table className="table">
          <tbody>{st.problems.map((p) => <tr key={p.key}><td style={{ width: 24 }}>{p.level === "bad" ? <XCircle size={14} className="bad-text" /> : <AlertTriangle size={14} className="warn-text" />}</td><td>{p.text}</td><td className="faint" style={{ whiteSpace: "nowrap" }}>{p.alerted ? "told you" : "watching whether it lasts"}</td><td style={{ width: 1 }}><button className="btn" disabled={!!job} title="No more messages about this one (for example a certificate you no longer use)" onClick={() => ignore(p.key, true)}><BellOff size={13} /> Ignore</button></td></tr>)}</tbody>
        </table>
      )}

      {st.ignore.length > 0 && (
        <>
          <div className="section-title">Ignored</div>
          <table className="table">
            <tbody>{st.ignore.map((k) => <tr key={k}><td className="faint">{keyLabel(k)}</td><td style={{ width: 1 }}><button className="btn" disabled={!!job} onClick={() => ignore(k, false)}>Watch again</button></td></tr>)}</tbody>
          </table>
        </>
      )}

      <div className="section-title">Recent activity</div>
      {log.length === 0 ? <p className="faint" style={{ padding: "0 16px" }}>Nothing yet.</p> : (
        <table className="table">
          <tbody>{log.map((l, i) => <tr key={i}><td className="faint mono" style={{ width: 110, whiteSpace: "nowrap" }}>{l.time}</td><td className={l.tone === "bad" ? "bad-text" : undefined}>{l.text}</td></tr>)}</tbody>
        </table>
      )}
    </>
  );
}
