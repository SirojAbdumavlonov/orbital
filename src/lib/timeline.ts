import type { MetricEvent, MetricPoint, ServerEvent } from "./api";

// The incident timeline: the server's own records, Orbital's changes and the
// measured spikes, in one list. Pure; tested.

export type TimelineKind = ServerEvent["kind"] | "change" | "spike";
export interface TimelineItem { t: number; kind: TimelineKind; bad: boolean; title: string; detail: string }

export const HIGH = 90;
const METRICS = [
  { key: "cpu", name: "CPU" },
  { key: "mem", name: "Memory" },
  { key: "disk", name: "Disk" },
] as const;

/** One item per stretch above `HIGH` %, at the moment it began. A short dip (one point) doesn't split it. */
export function spikes(points: MetricPoint[], gap: number): TimelineItem[] {
  const out: TimelineItem[] = [];
  for (const m of METRICS) {
    let from: number | null = null, last = 0, peak = 0, below = 0;
    const close = () => {
      if (from === null) return;
      const mins = Math.max(1, Math.round((last - from) / 60));
      out.push({ t: from, kind: "spike", bad: true, title: `${m.name} above ${HIGH}%`, detail: `for ${mins < 120 ? `${mins} min` : `${Math.round(mins / 60)} h`}, peak ${Math.round(peak)}%` });
      from = null;
    };
    for (const p of points) {
      const v = p[m.key];
      // A hole in the history ends the stretch: nothing is known there.
      if (from !== null && p.t - last > gap * 3) close();
      if (v !== null && v >= HIGH) {
        if (from === null) { from = p.t; peak = v; }
        last = p.t; peak = Math.max(peak, v); below = 0;
      } else if (from !== null && ++below > 1) {
        close();
      }
    }
    close();
  }
  return out;
}

function change(e: MetricEvent): TimelineItem {
  const verb = e.action.split(".").slice(1).join(" ").replace(/_/g, " ") || e.action;
  const what = e.target ? ` ${e.target}` : "";
  return { t: e.t, kind: "change", bad: !e.ok, title: `${verb.charAt(0).toUpperCase()}${verb.slice(1)}${what}${e.ok ? "" : " (failed)"}`, detail: "Done from Orbital" };
}

/** Newest first. Orbital's own "restart" is left out when the server says when it started. */
export function mergeTimeline(server: ServerEvent[], changes: MetricEvent[], points: MetricPoint[], gap: number): TimelineItem[] {
  const booted = server.some((e) => e.kind === "boot");
  return [
    ...server,
    ...changes.filter((e) => e.kind !== "restart").map(change),
    ...changes.filter((e) => e.kind === "restart" && !booted).map((e): TimelineItem => ({ t: e.t, kind: "boot", bad: true, title: "The server started (it was restarted)", detail: "" })),
    ...spikes(points, gap),
  ].sort((a, b) => b.t - a.t || a.title.localeCompare(b.title));
}
