import { tr } from "../i18n/translate";
import { api } from "./api";
import { runJob } from "./jobs";

// Restarting a container: `docker restart` succeeds even when the program in
// it stops again a second later, so look at the container before saying it
// worked, and say what is running now.

export interface RestartView {
  /** Why it didn't work after all. */
  failed?: string;
  /** What is running now, for the notification. */
  detail?: string;
}

/** "8080 → 80" for each published port, IPv4 and IPv6 once. Pure. */
function ports(p: unknown): string[] {
  const out = new Set<string>();
  for (const [inside, at] of Object.entries((p ?? {}) as Record<string, { HostPort?: string }[] | null>)) {
    for (const a of at ?? []) if (a.HostPort) out.add(`${a.HostPort} → ${inside.replace(/\/tcp$/, "")}`);
  }
  return [...out];
}

/** What `docker inspect` says after a restart that took `secs`. Pure; tested. */
export function restartView(d: any, secs: number): RestartView {
  const st = d?.State;
  if (!st) return {};
  if (!st.Running || st.Restarting) {
    return { failed: st.OOMKilled ? tr("It started, then ran out of memory and stopped again") : tr(`It started, then stopped again (exit ${st.ExitCode ?? "?"}): see its logs`) };
  }
  const health = st.Health?.Status;
  if (health === "unhealthy") return { failed: tr("It is running, but its health check fails: see its logs") };
  const open = ports(d.NetworkSettings?.Ports);
  const state = health === "healthy" ? tr("Running and healthy") : health === "starting" ? tr("Running, health check still going") : tr("Running");
  const second = [d.Config?.Image, open.length ? open.slice(0, 3).join(", ") + (open.length > 3 ? ` +${open.length - 3}` : "") : null].filter(Boolean).join(" · ");
  return { detail: `${state} · ${tr(`took ${Math.max(1, Math.round(secs))} s`)}${second ? `\n${second}` : ""}` };
}

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
const HEALTH_WAIT_MS = 20_000;

/** Restart a container as a job, then report how it is doing. */
export function restartContainer(sid: string, id: string, name: string, key: string): Promise<RestartView> {
  return runJob(async (p) => {
    const t = Date.now();
    await api.containerAction(sid, id, "restart", p);
    const secs = (Date.now() - t) / 1000;
    // A program that can't start usually stops within a moment.
    await wait(1500);
    for (;;) {
      const d = await api.inspectContainer(sid, id).catch(() => null);
      if (d?.State?.Health?.Status !== "starting" || !d.State.Running || Date.now() - t > HEALTH_WAIT_MS) return restartView(d, secs);
      await wait(2000);
    }
  }, {
    key,
    title: `${name}: restart`,
    sid,
    quietHere: false,
    done: (v) => (v.failed ? { failed: v.failed } : `${name} restarted`),
    detail: (v) => v.detail,
  });
}
