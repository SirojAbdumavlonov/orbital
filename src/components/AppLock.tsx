import { Lock } from "lucide-react";
import { useEffect, useState } from "react";
import { createPortal } from "react-dom";
import { api, asApiError } from "../lib/api";
import { DEMO_LOCK } from "../lib/appLock";
import { isApp } from "../lib/platform";

/** Covers the whole window while the app is locked. Rendered outside the app's root, which is made inert. */
export function AppLock({ locked }: { locked: boolean }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function unlock() {
    setBusy(true);
    setError(null);
    try {
      await api.unlockApp();
      if (!isApp) window.dispatchEvent(new CustomEvent(DEMO_LOCK, { detail: false }));
    } catch (e) {
      setError(asApiError(e).message);
    } finally {
      setBusy(false);
    }
  }

  // Ask at once; a cancelled prompt leaves the button.
  useEffect(() => { if (locked) void unlock(); else setError(null); }, [locked]); // eslint-disable-line react-hooks/exhaustive-deps

  if (!locked) return null;
  return createPortal(
    <div className="app-lock" role="dialog" aria-modal="true" aria-label="Orbital is locked">
      <div className="app-lock-card">
        <Lock size={28} className="faint" />
        <h2>Orbital is locked</h2>
        <p className="muted">Your connections and terminals are still running. Unlock to use them.</p>
        <button className="btn primary" autoFocus disabled={busy} onClick={() => void unlock()}>{busy ? "Waiting…" : "Unlock"}</button>
        {error && <p className="bad-text" style={{ fontSize: 12 }}>{error}</p>}
      </div>
    </div>,
    document.body,
  );
}
