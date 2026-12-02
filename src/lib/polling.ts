/**
 * How long to wait before the next metrics poll: the setting for the server
 * in view, 10 s for the others, and 30 s for all while the window is hidden
 * (still fresh enough for health alerts, which need numbers under 3 min old). Pure; tested.
 */
export function metricsDelay(inView: boolean, windowHidden: boolean, refreshSecs: number): number {
  if (windowHidden) return 30_000;
  return inView ? Math.max(1, refreshSecs) * 1000 : 10_000;
}
