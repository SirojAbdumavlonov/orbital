import { useEffect, useState } from "react";
import { api, asApiError, AutoUpdates } from "../lib/api";
import { useRemote } from "../lib/remote";
import { SessionState, useStore } from "../store";

/** Updates tab: what the server installs by itself, and whether it may restart. */
export function AutoUpdatesPanel({ s }: { s: SessionState }) {
  const sid = s.info.id;
  const { data } = useRemote(() => api.autoUpdates(sid), [sid]);
  const [a, setA] = useState<AutoUpdates | null>(null);
  const [busy, setBusy] = useState(false);
  const toast = useStore((x) => x.toast);
  useEffect(() => setA(data ?? null), [data]);
  if (!a || !a.manager) return null;

  async function save(next: AutoUpdates) {
    setA(next);
    setBusy(true);
    try {
      setA(await api.setAutoUpdates(sid, { enabled: next.enabled, reboot: next.reboot, rebootTime: next.rebootTime }));
      toast({ kind: "success", title: "Automatic updates saved" });
    } catch (e) {
      setA(data ?? null);
      toast({ kind: "error", title: "Couldn't change automatic updates", body: asApiError(e).message });
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="auto-updates">
      <b>Automatic updates</b>
      {!a.installed ? (
        <span className="faint">Not installed. Add "Automatic security updates" from the + next to the server's tabs.</span>
      ) : (
        <>
          <label className="check"><input type="checkbox" checked={a.enabled} disabled={busy} onChange={(e) => void save({ ...a, enabled: e.target.checked })} /><span>Install updates automatically</span></label>
          {a.manager === "apt" ? (
            <>
              <label className="check"><input type="checkbox" checked={a.reboot} disabled={busy || !a.enabled} onChange={(e) => void save({ ...a, reboot: e.target.checked })} /><span>Restart the server when an update needs it, at</span></label>
              <input className="input" type="time" aria-label="Restart time" style={{ width: 100, height: 26 }} value={a.rebootTime} disabled={busy || !a.enabled || !a.reboot} onChange={(e) => setA({ ...a, rebootTime: e.target.value })} onBlur={() => data && a.rebootTime !== data.rebootTime && void save(a)} />
            </>
          ) : (
            <span className="faint">Which updates it installs is set in /etc/dnf/automatic.conf.</span>
          )}
        </>
      )}
    </div>
  );
}
