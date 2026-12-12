import { AlertTriangle, X } from "lucide-react";
import { useOpenNotices, useWatcherUpdates } from "../lib/watcherUpdates";
import { useStore } from "../store";

/**
 * Servers that still run an older server-alerts watcher because Orbital
 * couldn't connect to them by itself. Closable; it comes back only when
 * another server joins the list.
 */
export function WatcherNotice() {
  const open = useOpenNotices();
  const close = useWatcherUpdates((x) => x.close);
  const connecting = useStore((x) => x.connecting);
  if (!open.length) return null;
  return (
    <div className="watch-notice" role="alert">
      <div className="watch-notice-head">
        <AlertTriangle size={16} />
        <b>Server alerts must be updated</b>
        <button className="icon-btn" aria-label="Close this warning" onClick={close}><X size={14} /></button>
      </div>
      <p>This Orbital changed the alert script, but {open.length === 1 ? "this server still runs" : "these servers still run"} the old one, so the changes don't apply there yet:</p>
      <ul>
        {open.map(([id, n]) => (
          <li key={id}>
            <span><b>{n.name}</b>: {n.reason}</span>
            <button className="btn" disabled={!!connecting[id]} onClick={() => void useStore.getState().connect(id)}>{connecting[id] ? "Connecting…" : "Connect"}</button>
          </li>
        ))}
      </ul>
      <p className="faint">Once connected, it's updated by itself. You can also open Server alerts there and click Update.</p>
    </div>
  );
}
