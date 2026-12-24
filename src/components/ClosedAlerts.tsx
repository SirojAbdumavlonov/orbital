import { CheckCircle2, Send } from "lucide-react";
import { useState } from "react";
import { api, asApiError, NotifyChannel } from "../lib/api";
import { runJob } from "../lib/jobs";
import { useRemote } from "../lib/remote";
import { useWatched } from "../lib/serverWatch";
import { useSettings } from "../lib/settings";
import { isSsh, SessionState, useStore } from "../store";
import { confirm } from "./ui";

const ALL_ON = { disk: true, memory: true, load: true, services: true, containers: true, restart: true, certificates: true, backups: true, configs: true, logins: true, weberrors: true, cron: true };

/**
 * Settings → Monitoring: alerts above come from Orbital, so only while it's
 * open. This says which servers also have Server alerts, and sets them up.
 */
export function ClosedAlerts() {
  const sessions = useStore((x) => x.sessions);
  const profiles = useStore((x) => x.profiles);
  const watched = useWatched((w) => w.byProfile);
  const thresholds = useSettings((x) => x.thresholds);
  const { data: channels } = useRemote(() => api.notifyChannels(), []);
  const [busy, setBusy] = useState(false);
  const telegram = (channels ?? []).find((c: NotifyChannel) => c.config.kind === "telegram" && c.enabled);
  const live = new Map<string, SessionState>(Object.values(sessions).filter((s) => !s.lost && isSsh(s)).map((s) => [s.profile.id, s]));
  const ssh = profiles.filter((p) => (p.protocol ?? "sftp") === "sftp");
  const todo = [...live.values()].filter((s) => !watched[s.profile.id]);

  async function setUp() {
    if (!telegram) return;
    const names = todo.map((s) => s.profile.name).join(", ");
    const ok = await confirm({
      title: `Set up server alerts on ${todo.length === 1 ? names : `${todo.length} servers`}?`,
      body: `A small watcher is installed on ${names}. It checks every 5 minutes and sends to ${telegram.name}, also while Orbital is closed. The bot token is kept on each server, readable by its administrator only. Change or remove it in each server's Server alerts tab.`,
      confirmLabel: "Install",
    });
    if (!ok) return;
    setBusy(true);
    for (const s of todo) {
      const sid = s.info.id;
      try {
        // Not over a watcher that is already there (installed from another computer).
        const st = await api.watchStatus(sid);
        if (!st.installed) {
          await runJob((p) => api.watchInstall(sid, { channelId: telegram.id, checks: ALL_ON, thresholds, interval: 5 }, p), { key: `watch:${sid}`, title: `Setting up server alerts on ${s.profile.name}`, sid, done: (x) => (x.testError ? "Set up, but the test message didn't arrive" : "Server alerts are on") });
          useWatched.getState().note(s.profile.id, telegram.id);
        } else useWatched.getState().note(s.profile.id, st.channelId, st.chatId);
      } catch (e) {
        useStore.getState().toast({ kind: "error", title: `Couldn't set up ${s.profile.name}`, body: asApiError(e).message });
      }
    }
    setBusy(false);
  }

  const open = (sid: string) => {
    useStore.getState().setGlobalView(null);
    useStore.setState({ active: sid });
    useStore.getState().openTool(sid, "alerts");
  };

  return (
    <div className="setting setting-block">
      <div className="setting-text">
        <b>Alerts while Orbital is closed</b>
        <small>The alerts above are sent by this computer, so only while Orbital is open. For alerts at any time, a server needs Server alerts installed. What it checks and how often is set in that server's Server alerts tab; changed limits are sent to it from here.</small>
      </div>
      {ssh.length === 0 ? <p className="faint">Add a server first.</p> : (
        <div className="closed-alerts">
          {ssh.map((p) => {
            const s = live.get(p.id);
            return (
              <div key={p.id} className="closed-alerts-row">
                <span>{p.name}</span>
                {watched[p.id] ? <span className="ok-text"><CheckCircle2 size={12} /> Server alerts on</span> : <span className="faint">{s ? "Not set up" : "Not known to be set up"}</span>}
                {s ? <button className="btn ghost" onClick={() => open(s.info.id)}>Configure</button> : <span className="faint">connect to change</span>}
              </div>
            );
          })}
          {todo.length > 0 && (
            telegram
              ? <button className="btn" disabled={busy} onClick={setUp}><Send size={13} /> Set up on {todo.length === 1 ? todo[0].profile.name : `${todo.length} connected servers`}…</button>
              : <p className="faint">Add a Telegram channel above first: server alerts are sent through Telegram.</p>
          )}
        </div>
      )}
    </div>
  );
}
