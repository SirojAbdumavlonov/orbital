import { tr } from "../i18n/translate";
import { api, type ActionReport, type OnProgress, type ServiceAction } from "./api";
import { bytes } from "./format";
import { runJob } from "./jobs";

// Starting or restarting a container or a service: `docker restart` and
// `systemctl restart` succeed even when the program stops again a second later,
// so look before saying it worked, and say what is running now.

export interface StartView {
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

const took = (secs: number) => tr(`took ${Math.max(1, Math.round(secs))} s`);
const stoppedAgain = (exit: unknown) => tr(`It started, then stopped again (exit ${exit}): see its logs`);
const noMemory = () => tr("It started, then ran out of memory and stopped again");
const ended = () => tr("It ran and ended without an error");

/** What `docker inspect` says after a start that took `secs`. Pure; tested. */
export function containerView(d: any, secs: number): StartView {
  const st = d?.State;
  if (!st) return {};
  if (!st.Running || st.Restarting) {
    if (st.OOMKilled) return { failed: noMemory() };
    return st.ExitCode === 0 && !st.Restarting ? { detail: ended() } : { failed: stoppedAgain(st.ExitCode ?? "?") };
  }
  const health = st.Health?.Status;
  if (health === "unhealthy") return { failed: tr("It is running, but its health check fails: see its logs") };
  const open = ports(d.NetworkSettings?.Ports);
  const state = health === "healthy" ? tr("Running and healthy") : health === "starting" ? tr("Running, health check still going") : tr("Running");
  const second = [d.Config?.Image, open.length ? open.slice(0, 3).join(", ") + (open.length > 3 ? ` +${open.length - 3}` : "") : null].filter(Boolean).join(" · ");
  return { detail: `${state} · ${took(secs)}${second ? `\n${second}` : ""}` };
}

/** What `systemctl show` says after a start that took `secs`. Pure; tested. */
export function serviceView(p: Record<string, string>, secs: number): StartView {
  const state = p.ActiveState;
  if (!state) return {};
  if (p.Result === "oom-kill") return { failed: noMemory() };
  if (state === "failed" || p.SubState === "auto-restart") return { failed: stoppedAgain(p.ExecMainStatus || "?") };
  // Systemd counts from 0 again when it is started by hand.
  if (state === "active" && Number(p.NRestarts) > 0) return { failed: tr("It keeps stopping and starting again: see its logs") };
  if (state === "inactive") return { detail: ended() };
  if (state !== "active" || p.SubState !== "running") return {};
  const memory = Number(p.MemoryCurrent);
  // "[not set]", or the largest number there is, when systemd doesn't measure it.
  const uses = memory > 0 && memory < 2 ** 60 ? ` · ${tr(`${bytes(memory)} of memory`)}` : "";
  return { detail: `${tr("Running")} · ${took(secs)}${uses}` };
}

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
const HEALTH_WAIT_MS = 20_000;

// A program that can't start usually stops within a moment.
const SETTLE_MS = 1500;

/** Start, restart or change a service; after a start, `after` says how it is doing. */
export async function serviceAction(sid: string, unit: string, action: ServiceAction, p?: OnProgress): Promise<ActionReport & { after?: StartView }> {
  const t = Date.now();
  const r = await api.serviceAction(sid, unit, action, p);
  if (r.output.exitCode !== 0 || (action !== "start" && action !== "restart")) return r;
  const secs = (Date.now() - t) / 1000;
  await wait(SETTLE_MS);
  const d = await api.serviceDetail(sid, unit).catch(() => null);
  return { ...r, after: d ? serviceView(d.properties, secs) : {} };
}

/** Start or restart a container as a job, then report how it is doing. `started`: it is up, though its health check may go on. */
export function startContainer(sid: string, id: string, name: string, key: string, action: "start" | "restart" = "restart", started?: () => void): Promise<StartView> {
  return runJob(async (p) => {
    const t = Date.now();
    await api.containerAction(sid, id, action, p);
    const secs = (Date.now() - t) / 1000;
    await wait(SETTLE_MS);
    started?.();
    for (;;) {
      const d = await api.inspectContainer(sid, id).catch(() => null);
      if (d?.State?.Health?.Status !== "starting" || !d.State.Running || Date.now() - t > HEALTH_WAIT_MS) return containerView(d, secs);
      await wait(2000);
    }
  }, {
    key,
    title: `${name}: ${action}`,
    sid,
    quietHere: false,
    done: (v) => (v.failed ? { failed: v.failed } : action === "restart" ? `${name} restarted` : `${name} started`),
    detail: (v) => v.detail,
  });
}
