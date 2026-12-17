import { Zap } from "lucide-react";
import { useEffect, useState } from "react";
import { api, asApiError, type App, type AutoDeploy, type NotifyChannel } from "../lib/api";
import { relativeTime } from "../lib/format";
import { useStore } from "../store";
import { confirm, Modal } from "./ui";

/** Deploy on git push for one app: whether it is on, and what it last did. */
export function AutoDeployCard({ sid, app }: { sid: string; app: App }) {
  const toast = useStore((x) => x.toast);
  const [state, setState] = useState<AutoDeploy | null>(null);
  const [editing, setEditing] = useState(false);
  useEffect(() => {
    let alive = true;
    setState(null);
    const load = () => api.autoDeploy(sid, app.id).then((s) => { if (alive) setState(s); }, () => {});
    void load();
    const t = setInterval(() => { if (!document.hidden) void load(); }, 30_000);
    return () => { alive = false; clearInterval(t); };
  }, [sid, app.id]);
  if (!state) return null;

  async function off() {
    if (!(await confirm({ title: `Stop deploying ${app.name} on push?`, body: "The server stops looking for new commits. The app keeps running as it is now.", confirmLabel: "Turn off" }))) return;
    try {
      await api.autoDeployOff(sid, app.id);
      setState({ on: false, healthUrl: null, telegram: false, lastAt: null, lastOk: false, lastMessage: null });
    } catch (e) {
      toast({ kind: "error", title: "Couldn't turn it off", body: asApiError(e).message });
    }
  }

  return (
    <div className={`autodeploy ${state.on ? "on" : ""}`}>
      <Zap size={16} />
      <div>
        <b>{state.on ? "Deploys by itself when you push" : "Deploy on git push"}</b>
        {!state.on && <span className="faint">You push to <span className="mono" data-no-i18n>{app.branch}</span>, the server pulls, builds and restarts. If that fails, it puts the previous version back.</span>}
        {state.on && state.lastAt == null && <span className="faint">Watching <span className="mono" data-no-i18n>{app.branch}</span>. The next push is deployed within a minute.</span>}
        {state.on && state.lastAt != null && <span className={state.lastOk ? "faint" : "bad-text"}>{relativeTime(state.lastAt)}: <span data-no-i18n>{state.lastMessage}</span></span>}
      </div>
      {state.on
        ? <><button className="btn" onClick={() => setEditing(true)}>Change</button><button className="btn" onClick={off}>Turn off</button></>
        : <button className="btn" onClick={() => setEditing(true)}>Turn on</button>}
      {editing && <SetupDialog sid={sid} app={app} state={state} onClose={() => setEditing(false)} onDone={(s) => { setState(s); setEditing(false); }} />}
    </div>
  );
}

function SetupDialog({ sid, app, state, onClose, onDone }: { sid: string; app: App; state: AutoDeploy; onClose: () => void; onDone: (s: AutoDeploy) => void }) {
  const [health, setHealth] = useState(state.healthUrl ?? "");
  const [channel, setChannel] = useState("");
  const [channels, setChannels] = useState<NotifyChannel[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    api.notifyChannels().then((all) => {
      const telegram = all.filter((c) => c.config.kind === "telegram");
      setChannels(telegram);
      if (!state.on || state.telegram) setChannel(telegram[0]?.id ?? "");
    }, () => {});
  }, [state.on, state.telegram]);
  async function save() {
    setBusy(true);
    setError(null);
    try {
      onDone(await api.autoDeployOn(sid, app.id, { healthUrl: health.trim() || null, channelId: channel || null }));
    } catch (e) {
      setError(asApiError(e).message.replace(/^Invalid input: /, ""));
      setBusy(false);
    }
  }
  return (
    <Modal title={`Deploy ${app.name} on push`} subtitle="The server checks your git repository every minute, with Orbital closed too. It uses the app's build commands and restart as they are now; after you change them, save this again." onClose={onClose} keepOnOutsideClick
      footer={<><button className="btn" onClick={onClose}>Cancel</button><button className="btn primary" disabled={busy} onClick={save}>{busy ? "Setting up…" : state.on ? "Save" : "Turn on"}</button></>}>
      <div className="form">
        <label className="field"><span>Address to check after each deploy <span className="faint">(optional)</span></span>
          <input className="input mono" value={health} placeholder="https://example.com" spellCheck={false} onChange={(e) => setHealth(e.target.value)} />
          <small className="hint">If it doesn't answer after the restart, the previous version is put back.</small>
        </label>
        <label className="field"><span>Tell me on Telegram</span>
          <select className="input" value={channel} onChange={(e) => setChannel(e.target.value)}>
            <option value="">Don't</option>
            {channels.map((c) => <option key={c.id} value={c.id} data-no-i18n>{c.name}</option>)}
          </select>
          <small className="hint">{channels.length ? "The bot's token is copied to the server, readable by root only." : "Add a Telegram bot in Settings → Alerts to get a message for each deploy."}</small>
        </label>
        {error && <div className="notice bad-text" style={{ margin: 0 }}>{error}</div>}
      </div>
    </Modal>
  );
}
