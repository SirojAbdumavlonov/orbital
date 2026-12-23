import { create } from "zustand";
import type { Metrics } from "./api";

// The last measurements of each connected server, newest last. Kept apart from the
// main store on purpose: a sample arrives every few seconds for every server, and in
// the main store each one redrew the sidebar, the header and every page listening to it.
// Only what shows numbers listens here.

const KEEP = 90;
const NONE: Metrics[] = [];

export const useLiveMetrics = create<{ by: Record<string, Metrics[]> }>(() => ({ by: {} }));

export function pushMetrics(sid: string, m: Metrics) {
  useLiveMetrics.setState((s) => ({ by: { ...s.by, [sid]: [...(s.by[sid] ?? NONE).slice(1 - KEEP), m] } }));
}

export const metricsOf = (sid: string): Metrics[] => useLiveMetrics.getState().by[sid] ?? NONE;
const last = (list: Metrics[] | undefined): Metrics | undefined => list?.[list.length - 1];
export const lastMetrics = (sid: string | undefined): Metrics | undefined => (sid ? last(metricsOf(sid)) : undefined);

/** A server's recent samples; redraws when a new one arrives. */
export const useMetricsOf = (sid: string): Metrics[] => useLiveMetrics((s) => s.by[sid] ?? NONE);
export const useLastMetrics = (sid: string | undefined): Metrics | undefined => useLiveMetrics((s) => (sid ? last(s.by[sid]) : undefined));

/** A reconnect gave the server a new session id: its graphs carry on. */
export function moveMetrics(from: string, to: string) {
  useLiveMetrics.setState((s) => {
    const { [from]: old, ...by } = s.by;
    return old ? { by: { ...by, [to]: [...old, ...(by[to] ?? NONE)].slice(-KEEP) } } : {};
  });
}

export function forgetMetrics(sid: string) {
  useLiveMetrics.setState((s) => {
    if (!s.by[sid]) return {};
    const { [sid]: _, ...by } = s.by;
    return { by };
  });
}
