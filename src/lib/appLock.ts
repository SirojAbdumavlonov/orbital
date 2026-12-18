import { useEffect, useState } from "react";
import { api } from "./api";
import { isApp } from "./platform";
import { useSettings } from "./settings";

/** Whether a new input is worth telling the lock about: at most every `gap` ms. Pure; tested. */
export function shouldReport(now: number, last: number, gap = 5000): boolean {
  return now - last >= gap;
}

/** The idle choices in Settings, in minutes (0 = never). */
export const LOCK_CHOICES = [0, 5, 10, 15, 30, 60] as const;

export function lockChoiceText(m: number): string {
  return m === 0 ? "Never" : m === 60 ? "1 hour" : `${m} min`;
}

/** The browser demo has no system to lock; it lets the lock screen be tried by hand. */
export const DEMO_LOCK = "orbital-demo-lock";

/**
 * Keeps the lock settings in step with the app, reports input, and says
 * whether the window is locked now. Lock state lives in the app's shell so
 * every window locks and opens together.
 */
export function useAppLock(): boolean {
  const [locked, setLocked] = useState(false);
  const minutes = useSettings((s) => s.autoLockMinutes);
  const onSleep = useSettings((s) => s.lockOnSleep);

  useEffect(() => {
    let alive = true;
    api.presenceStatus().then((p) => {
      if (alive) void api.lockConfig(minutes, onSleep, p.available).catch(() => {});
    }).catch(() => {});
    return () => { alive = false; };
  }, [minutes, onSleep]);

  useEffect(() => {
    let last = 0;
    const seen = () => {
      const now = Date.now();
      if (shouldReport(now, last)) { last = now; void api.lockActivity().catch(() => {}); }
    };
    const events = ["pointerdown", "keydown", "wheel", "pointermove"] as const;
    events.forEach((e) => window.addEventListener(e, seen, { capture: true, passive: true }));
    return () => events.forEach((e) => window.removeEventListener(e, seen, { capture: true }));
  }, []);

  useEffect(() => {
    let off: (() => void) | undefined;
    let gone = false;
    api.lockStatus().then((v) => !gone && setLocked(v)).catch(() => {});
    if (isApp) {
      import("@tauri-apps/api/event").then(({ listen }) => listen<boolean>("app-lock", (e) => setLocked(e.payload))).then((f) => { if (gone) f(); else off = f; }).catch(() => {});
    } else {
      const h = (e: Event) => setLocked(Boolean((e as CustomEvent).detail));
      window.addEventListener(DEMO_LOCK, h);
      off = () => window.removeEventListener(DEMO_LOCK, h);
    }
    return () => { gone = true; off?.(); };
  }, []);

  // A locked window takes no input at all, not even in a terminal that had focus.
  useEffect(() => {
    const root = document.getElementById("root");
    if (!root) return;
    if (locked) {
      (document.activeElement as HTMLElement | null)?.blur?.();
      root.setAttribute("inert", "");
    } else {
      root.removeAttribute("inert");
    }
  }, [locked]);

  return locked;
}
