import { useSyncExternalStore } from "react";

// Which servers the user is looking at. A lost connection comes back by itself only for
// those, and only while the window is selected (store.ts, `watchLost`).

interface Where {
  active: string | null;
  globalView: unknown;
  wsShown: string | null;
}

/** Is this server's page, or a workspace with its terminals, in front? Pure; tested. */
export function onScreen(st: Where, s: { info: { id: string }; profile: { id: string } }, workspaceProfiles: string[]): boolean {
  if (st.wsShown) return workspaceProfiles.includes(s.profile.id);
  return !st.globalView && st.active === s.info.id;
}

/** This window is selected: not behind another app or another Orbital window. */
export const windowSelected = () => document.visibilityState === "visible" && document.hasFocus();

const EVENTS = ["focus", "blur"] as const;
export function onWindowSelected(f: () => void): () => void {
  for (const e of EVENTS) window.addEventListener(e, f);
  document.addEventListener("visibilitychange", f);
  return () => {
    for (const e of EVENTS) window.removeEventListener(e, f);
    document.removeEventListener("visibilitychange", f);
  };
}
export const useWindowSelected = () => useSyncExternalStore(onWindowSelected, windowSelected);

/** Seconds until the next try while a server stays away: it may be restarting, or be gone for hours. Pure; tested. */
export const nextTry = (failed: number) => [15, 30][failed - 1] ?? 60;
