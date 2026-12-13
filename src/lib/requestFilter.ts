import type { TrafficConnection, TrafficRequest } from "./api";

// Filters for the Requests tab. Pure, so they are tested without a server.

export interface RequestFilter {
  /** A site (exact), or "" for all. "(unknown)" means requests whose site isn't known. */
  host: string;
  /** Client address: starts with this ("203.0.113." matches the range). */
  ip: string;
  /** Status classes shown, e.g. ["4xx", "5xx"]; empty = all. */
  classes: string[];
  method: string;
  /** Text in the path, referer or agent. */
  text: string;
  /** Only requests this recent (seconds before now); 0 = everything read. */
  withinSecs: number;
}

export const NO_FILTER: RequestFilter = { host: "", ip: "", classes: [], method: "", text: "", withinSecs: 0 };
export const UNKNOWN_HOST = "(unknown)";

export const statusClass = (s: number) => `${Math.floor(s / 100)}xx`;

export function filterRequests(list: TrafficRequest[], f: RequestFilter, now = Date.now() / 1000): TrafficRequest[] {
  const ip = f.ip.trim().toLowerCase();
  const text = f.text.trim().toLowerCase();
  return list.filter((r) => {
    if (f.host && (f.host === UNKNOWN_HOST ? r.host !== "" : r.host.toLowerCase() !== f.host.toLowerCase())) return false;
    if (ip && !r.ip.toLowerCase().startsWith(ip)) return false;
    if (f.classes.length && !f.classes.includes(statusClass(r.status))) return false;
    if (f.method && r.method !== f.method) return false;
    if (f.withinSecs && (r.ts == null || now - r.ts > f.withinSecs)) return false;
    if (text && !`${r.path} ${r.referer} ${r.agent} ${r.user}`.toLowerCase().includes(text)) return false;
    return true;
  });
}

/** The values of a field with how often each occurs, most first. */
export function tally<T>(list: T[], key: (x: T) => string): { key: string; count: number }[] {
  const m = new Map<string, number>();
  for (const x of list) m.set(key(x), (m.get(key(x)) ?? 0) + 1);
  return [...m.entries()].map(([key, count]) => ({ key, count })).sort((a, b) => b.count - a.count || a.key.localeCompare(b.key));
}

export interface ConnectionFilter { direction: "" | "in" | "out"; text: string; hideLocal: boolean }

export function filterConnections(list: TrafficConnection[], f: ConnectionFilter): TrafficConnection[] {
  const t = f.text.trim().toLowerCase();
  return list.filter((c) => {
    if (f.direction && c.direction !== f.direction) return false;
    if (f.hideLocal && c.loopback) return false;
    if (t && !`${c.remote} ${c.name} ${c.process} ${c.remotePort} ${c.localPort}`.toLowerCase().includes(t)) return false;
    return true;
  });
}

/** `curl` that repeats a request as logged (method, site and path; no headers or body: the log has none). */
export function asCurl(r: TrafficRequest): string {
  const host = r.host || "HOST";
  const q = (s: string) => `'${s.replace(/'/g, "'\\''")}'`;
  return `curl -i${r.method && r.method !== "GET" ? ` -X ${r.method}` : ""} ${q(`https://${host}${r.path.startsWith("/") ? r.path : `/${r.path}`}`)}`;
}
