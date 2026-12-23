import { KeyRound } from "lucide-react";
import { useEffect, useState } from "react";
import { isApp } from "../lib/platform";
import { Animated } from "./ui";

/** The demo's stand-in for the app's event. */
export const DEMO_TOUCH = "orbital-demo-security-key";

/** A note above everything while a security key blinks and waits for a touch (crates/orbital-core/src/securitykey.rs). */
export function SecurityKeyTouch() {
  // The server it signs in to; "" while a new key is being made.
  const [host, setHost] = useState<string | null>(null);
  useEffect(() => {
    let off: (() => void) | undefined;
    let gone = false;
    if (isApp) {
      import("@tauri-apps/api/event").then(({ listen }) => listen<string | null>("security-key", (e) => setHost(e.payload))).then((f) => { if (gone) f(); else off = f; }).catch(() => {});
    } else {
      const h = (e: Event) => setHost((e as CustomEvent).detail);
      window.addEventListener(DEMO_TOUCH, h);
      off = () => window.removeEventListener(DEMO_TOUCH, h);
    }
    return () => { gone = true; off?.(); };
  }, []);
  return (
    <Animated className="key-touch-place">
      {host !== null && (
        <div className="key-touch" role="status">
          <KeyRound size={16} />
          <div>
            <strong>Touch your security key</strong>
            <div className="faint">{host ? <>It's signing in to <span data-no-i18n>{host}</span>.</> : "It's making a new key."}</div>
          </div>
        </div>
      )}
    </Animated>
  );
}
