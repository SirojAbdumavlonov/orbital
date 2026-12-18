import type { TunnelInfo } from "./api";

// Saved tunnels: the setup of a port forward or SOCKS proxy kept per server on
// this computer (localStorage `orbital.tunnels.<profile id>`), so Start and
// Stop don't mean typing it again. Nothing secret is stored. Pure helpers are tested.

export interface SavedTunnel {
  id: string;
  name: string;
  kind: "forward" | "socks";
  remoteHost: string;
  remotePort: number;
  /** null: the same number as the server's port when free, else any free one. */
  localPort: number | null;
}

export type TunnelState = "stopped" | "connecting" | "listening" | "failed";

const key = (profileId: string) => `orbital.tunnels.${profileId}`;

export function loadSaved(profileId: string): SavedTunnel[] {
  try {
    const v = JSON.parse(localStorage.getItem(key(profileId)) ?? "[]");
    return Array.isArray(v) ? v.filter((t) => t && typeof t.id === "string" && (t.kind === "forward" || t.kind === "socks")) : [];
  } catch {
    return [];
  }
}

export function storeSaved(profileId: string, list: SavedTunnel[]) {
  localStorage.setItem(key(profileId), JSON.stringify(list));
}

/** Why a tunnel can't be saved, or null. */
export function tunnelProblem(t: { kind: "forward" | "socks"; remoteHost: string; remotePort: number | null; localPort: number | null }): string | null {
  const port = (n: number | null) => n !== null && Number.isInteger(n) && n >= 1 && n <= 65535;
  if (t.localPort !== null && !port(t.localPort)) return "the port on this computer must be 1–65535";
  if (t.kind === "socks") return null;
  if (!port(t.remotePort)) return "give the port on the server";
  if (!/^[A-Za-z0-9]([A-Za-z0-9.\-]{0,252})$/.test(t.remoteHost.trim()) && !/^[0-9a-fA-F:]+$/.test(t.remoteHost.trim())) return "the server-side host is not a name or an address";
  return null;
}

/** The text on a saved tunnel's route. */
export function routeText(t: SavedTunnel): string {
  const here = t.localPort ? `127.0.0.1:${t.localPort}` : "127.0.0.1";
  return t.kind === "socks" ? `${here} (SOCKS5 proxy)` : `${here} → ${t.remoteHost}:${t.remotePort}`;
}

/** The running tunnel that belongs to a saved one, if any. */
export function runningFor(t: SavedTunnel, running: TunnelInfo[]): TunnelInfo | undefined {
  return running.find((r) =>
    t.kind === "socks"
      ? r.socks && (t.localPort === null || r.localPort === t.localPort)
      : !r.socks && r.remotePort === t.remotePort && r.remoteHost === t.remoteHost && (t.localPort === null || r.localPort === t.localPort),
  );
}

/** What to show: not running, being started, listening, or failed (the reason is the error). */
export function stateOf(running: TunnelInfo | undefined, starting: boolean, failure: string | undefined): TunnelState {
  if (starting) return "connecting";
  if (running) return running.lastError ? "failed" : "listening";
  return failure ? "failed" : "stopped";
}
