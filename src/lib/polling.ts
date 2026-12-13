import { useEffect, useRef } from "react";

/**
 * How long to wait before the next metrics poll: the setting for the server
 * in view, 30 s for the others, and 60 s for all while the window is hidden
 * (still fresh enough for health alerts, which need numbers under 3 min old). Pure; tested.
 */
export function metricsDelay(inView: boolean, windowHidden: boolean, refreshSecs: number, servers = 1): number {
  if (windowHidden) return 60_000;
  // With many servers open, the ones out of view are read less often (still well inside health alerts' 3 minutes).
  return inView ? Math.max(1, refreshSecs) * 1000 : servers > 8 ? 60_000 : 30_000;
}

/** Whether a poll paused while the window was hidden should run at once on return. Pure; tested. */
export function dueOnReturn(lastRun: number, now: number, everyMs: number): boolean {
  return now - lastRun >= everyMs;
}

/**
 * Like setInterval for reading a server, but nothing is sent while Orbital's window
 * is hidden or minimised; on return a poll that fell due runs at once. `run` may
 * change between renders: the latest one is called.
 */
export function useVisibleInterval(run: () => void, everyMs: number, enabled = true, deps: unknown[] = []) {
  const fn = useRef(run);
  fn.current = run;
  useEffect(() => {
    if (!enabled) return;
    let last = Date.now();
    const go = () => { last = Date.now(); fn.current(); };
    const t = setInterval(() => { if (!document.hidden) go(); }, everyMs);
    const onShow = () => { if (!document.hidden && dueOnReturn(last, Date.now(), everyMs)) go(); };
    document.addEventListener("visibilitychange", onShow);
    return () => { clearInterval(t); document.removeEventListener("visibilitychange", onShow); };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [enabled, everyMs, ...deps]);
}
