import { Clock, Globe2, Power, RefreshCw, Server } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { confirm, Skeleton } from "../components/ui";
import { api, asApiError, RebootWhen, SystemSettings } from "../lib/api";
import { SessionState, useStore } from "../store";
import { BootCard, HostsCard } from "../components/SystemExtras";

/** "2 s ahead", "3 min behind", or null when the clocks agree (within 2 s). */
export function skewText(secs: number | null | undefined): string | null {
  if (secs == null || Math.abs(secs) <= 2) return null;
  const a = Math.abs(secs);
  const amount = a < 120 ? `${a} s` : a < 7200 ? `${Math.round(a / 60)} min` : a < 172800 ? `${Math.round(a / 3600)} h` : `${Math.round(a / 86400)} days`;
  return `${amount} ${secs > 0 ? "ahead of" : "behind"} this computer`;
}

/** What time it is in `tz` at Unix time `now`, or null for a name the browser doesn't know. */
export function timeIn(tz: string, now: number): string | null {
  try {
    return new Date(now * 1000).toLocaleTimeString([], { timeZone: tz, hour: "2-digit", minute: "2-digit" });
  } catch {
    return null;
  }
}

/** The server's name, time zone and time sync, each changed in one step. */
export function SystemView({ s }: { s: SessionState }) {
  const sid = s.info.id;
  const toast = useStore((x) => x.toast);
  const [st, setSt] = useState<SystemSettings | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState(false);
  const [name, setName] = useState("");
  const [tz, setTz] = useState("");

  async function load() {
    setLoading(true);
    try {
      const r = await api.systemSettings(sid);
      setSt(r);
      setName(r.hostname);
      setTz(r.timezone ?? "");
      setError(null);
    } catch (e) {
      setError(asApiError(e).message);
    } finally {
      setLoading(false);
    }
  }
  useEffect(() => { void load(); }, [sid]);

  async function change(what: string, call: () => Promise<SystemSettings>) {
    setBusy(true);
    try {
      const r = await call();
      setSt(r);
      setName(r.hostname);
      setTz(r.timezone ?? "");
      toast({ kind: "success", title: what });
    } catch (e) {
      toast({ kind: "error", title: "Nothing was changed", body: asApiError(e).message });
    } finally {
      setBusy(false);
    }
  }

  async function rename() {
    const n = name.trim().toLowerCase();
    const ok = await confirm({
      title: `Rename the server to ${n}?`,
      body: <>The name changes now and after restarts, and <span className="mono">/etc/hosts</span> is updated so it still resolves. Your shell prompt shows the new name in new terminals. Programs that read the name only at start (mail servers, some monitoring agents) need a restart.</>,
      confirmLabel: "Rename",
    });
    if (ok) await change(`Renamed to ${n}`, () => api.setHostname(sid, n));
  }

  const nameOk = /^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?(\.[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?)*$/.test(name.trim().toLowerCase()) && name.trim().length <= 253;
  const zones = st?.timezones ?? [];
  const tzOk = !!tz && (zones.length === 0 || zones.includes(tz));
  const here = Intl.DateTimeFormat().resolvedOptions().timeZone;
  const skew = skewText(st?.skewSecs);
  const preview = useMemo(() => (st && tzOk ? timeIn(tz, st.now) : null), [st, tz, tzOk]);

  return (
    <div className="view">
      <div className="toolbar">
        <span className="faint">Name, time zone and clock of {s.profile.name}</span>
        <span className="spacer" />
        <button className="icon-btn" aria-label="Refresh" onClick={() => void load()}><RefreshCw size={14} className={loading ? "spin" : ""} /></button>
      </div>
      {error && <div className="alert" style={{ margin: 12 }}>{error}</div>}
      {!st && loading && <Skeleton rows={4} />}
      {st && (
        <div className="scroll">
          <div className="system-grid">
            <section className="system-card">
              <h4><Server size={14} /> Server name</h4>
              <div className="big mono">{st.hostname}</div>
              <div className="row">
                <input className="input mono" value={name} onChange={(e) => setName(e.target.value)} aria-label="New server name" onKeyDown={(e) => { if (e.key === "Enter" && nameOk && name.trim() !== st.hostname) void rename(); }} />
                <button className="btn" disabled={busy || !nameOk || name.trim().toLowerCase() === st.hostname} onClick={() => void rename()}>Rename</button>
              </div>
              {!nameOk && name.trim() && <p className="bad-text">Letters, digits and hyphens, with dots between parts (web-1 or web-1.example.com).</p>}
              {!st.hostsHasName && <p className="warn-text">/etc/hosts has no line for this name, so sudo may print "unable to resolve host". Renaming (even to the same name with a change) adds one.</p>}
              <p>Shown in prompts, logs and alerts. Orbital's own label for the server is set in its connection settings.</p>
            </section>

            <section className="system-card">
              <h4><Globe2 size={14} /> Time zone</h4>
              <div className="big mono">{st.timezone ?? "unknown"}{st.timezone && <span className="faint" style={{ fontSize: 13 }}> · {timeIn(st.timezone, st.now) ?? ""} there</span>}</div>
              <div className="row">
                <input className="input mono" list={`tz-${sid}`} value={tz} onChange={(e) => setTz(e.target.value)} aria-label="Time zone" placeholder="Europe/Berlin" />
                <datalist id={`tz-${sid}`}>{zones.map((z) => <option key={z} value={z} />)}</datalist>
                <button className="btn" disabled={busy || !tzOk || tz === st.timezone} onClick={() => void change(`Time zone set to ${tz}`, () => api.setTimezone(sid, tz))}>Set</button>
              </div>
              <div className="row">
                {here && here !== st.timezone && <button className="chip" onClick={() => setTz(here)}>Like this computer: {here}</button>}
                {st.timezone !== "UTC" && <button className="chip" onClick={() => setTz("UTC")}>UTC</button>}
              </div>
              {preview && tz !== st.timezone && <p>It will be {preview} on the server.</p>}
              {tz && !tzOk && <p className="bad-text">This server has no time zone called {tz}.</p>}
              <p>Changes what logs, cron and timers count as "09:00". Many prefer UTC on servers, so times line up everywhere.</p>
            </section>

            <section className="system-card">
              <h4><Clock size={14} /> Clock</h4>
              <div className="big">
                {st.synchronized ? <span className="ok-text">In sync</span> : st.ntp ? <span className="warn-text">Syncing…</span> : <span className="bad-text">Not kept in sync</span>}
                {st.syncService && <span className="faint" style={{ fontSize: 13 }}> · {st.syncService}</span>}
              </div>
              {skew && <p className={Math.abs(st.skewSecs ?? 0) > 60 ? "bad-text" : "warn-text"}>The server's clock is {skew}. Certificates, sign-ins with codes and log times go wrong when clocks drift.</p>}
              {!skew && <p>The server's clock matches this computer's.</p>}
              {st.timedatectl ? (
                <div className="row">
                  {st.ntp
                    ? <button className="btn" disabled={busy} onClick={async () => { if (await confirm({ title: "Stop keeping the clock in sync?", body: "The clock then drifts a few seconds a week. Only turn this off if something else sets the time (a hypervisor, or a time server you run yourself).", confirmLabel: "Turn off", danger: true })) void change("Time sync is off", () => api.setTimeSync(sid, false)); }}>Turn time sync off</button>
                    : <button className="btn primary" disabled={busy} onClick={() => void change("Time sync is on", () => api.setTimeSync(sid, true))}>Keep the clock in sync</button>}
                </div>
              ) : (
                <p>This server has no timedatectl (no systemd), so time sync is managed by its own tools.</p>
              )}
            </section>

            <RestartCard s={s} st={st} busy={busy} change={change} />

            <HostsCard s={s} />

            <BootCard s={s} />
          </div>
        </div>
      )}
    </div>
  );
}

/** "in 25 min" / "in 3 h 10 min" / "in 2 days" from now to `at` (Unix seconds). */
export function untilText(at: number, now: number): string {
  const m = Math.max(0, Math.floor((at - now) / 60));
  if (m < 1) return "in less than a minute";
  if (m < 60) return `in ${m} min`;
  if (m < 48 * 60) return `in ${Math.floor(m / 60)} h${m % 60 ? ` ${m % 60} min` : ""}`;
  return `in ${Math.round(m / 1440)} days`;
}

function RestartCard({ s, st, busy, change }: { s: SessionState; st: SystemSettings; busy: boolean; change: (what: string, call: () => Promise<SystemSettings>) => Promise<void> }) {
  const sid = s.info.id;
  const [mode, setMode] = useState<"in" | "at">("in");
  const [minutes, setMinutes] = useState("15");
  const [time, setTime] = useState("03:30");
  const [message, setMessage] = useState("");
  const when: RebootWhen = mode === "in" ? { kind: "inMinutes", minutes: Number(minutes) } : { kind: "at", time };
  const ok = mode === "in" ? /^\d+$/.test(minutes) && Number(minutes) >= 1 && Number(minutes) <= 10080 : /^([01]\d|2[0-3]):[0-5]\d$/.test(time);
  const sched = st.scheduled;
  const now = Math.floor(Date.now() / 1000) + (st.skewSecs ?? 0);

  async function schedule() {
    const what = mode === "in" ? `in ${minutes} minutes` : `at ${time} (server time)`;
    const go = await confirm({
      title: `Restart ${s.profile.name} ${what}?`,
      body: <>Everyone logged in gets a notice{message.trim() ? " with your message" : ""}, and new logins are refused in the last 5 minutes. Your connection drops when it restarts; Orbital reconnects when the server is back. You can cancel until then.</>,
      confirmLabel: "Schedule restart",
      danger: true,
    });
    if (go) await change(`Restart scheduled ${what}`, () => api.scheduleReboot(sid, when, message));
  }

  return (
    <section className="system-card">
      <h4><Power size={14} /> Restart later</h4>
      {sched ? (
        <>
          <div className="big"><span className="warn-text">{sched.mode === "poweroff" ? "Shutdown" : "Restart"} {untilText(sched.at, now)}</span></div>
          <p>At {new Date(sched.at * 1000).toLocaleString([], { dateStyle: "medium", timeStyle: "short" })} (your time).</p>
          <div className="row"><button className="btn" disabled={busy} onClick={() => void change("The restart is cancelled", () => api.cancelReboot(sid))}>Cancel it</button></div>
        </>
      ) : (
        <>
          <div className="segmented">
            <button className={mode === "in" ? "on" : ""} onClick={() => setMode("in")}>In minutes</button>
            <button className={mode === "at" ? "on" : ""} onClick={() => setMode("at")}>At a time</button>
          </div>
          <div className="row">
            {mode === "in"
              ? <input className="input mono" inputMode="numeric" aria-label="Minutes from now" value={minutes} onChange={(e) => setMinutes(e.target.value.replace(/\D/g, ""))} />
              : <input className="input mono" type="time" aria-label="Time on the server" value={time} onChange={(e) => setTime(e.target.value)} />}
            <button className="btn danger" disabled={busy || !ok} onClick={() => void schedule()}>Schedule</button>
          </div>
          <input className="input" placeholder="Message for logged-in users (optional)" value={message} maxLength={200} onChange={(e) => setMessage(e.target.value)} />
          <p>For a kernel update in a quiet hour. {mode === "at" && st.timezone ? `The time is the server's (${st.timezone}).` : "Restarting now is in the Updates tab."}</p>
        </>
      )}
    </section>
  );
}
