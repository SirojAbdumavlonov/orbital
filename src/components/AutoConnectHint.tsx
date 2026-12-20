import { Plug, X } from "lucide-react";
import { useState } from "react";
import { hintState, setHintState } from "../lib/autoConnect";
import { useSettings } from "../lib/settings";
import { useStore } from "../store";

/**
 * Home, first run only: Orbital opens nothing by itself until told to. Closing
 * the hint (or turning auto connect on) ends it for good.
 */
export function AutoConnectHint() {
  const [shown, setShown] = useState(hintState() === "show");
  const profiles = useStore((s) => s.profiles.length);
  const setGlobalView = useStore((s) => s.setGlobalView);
  const on = useSettings((s) => s.restoreSession);
  if (!shown || !profiles) return null;
  const close = () => { setHintState("done"); setShown(false); };
  if (on) { close(); return null; }
  return (
    <section className="guide auto-hint" aria-label="Connecting at launch">
      <div className="guide-head">
        <Plug size={14} />
        <b>Servers stay closed when Orbital starts</b>
        <span className="spacer" />
        <button className="icon-btn" aria-label="Close this hint" title="Close this hint" onClick={close}><X size={14} /></button>
      </div>
      <p className="faint">
        To have chosen servers open by themselves at launch, turn on “Connect when Orbital starts” in that server's settings
        (Edit server), or for all of them in Settings → Starting Orbital.
      </p>
      <div className="welcome-actions">
        <button className="btn" onClick={() => { close(); setGlobalView("settings"); }}>Open Settings</button>
      </div>
    </section>
  );
}
