import { api, type Container, type Metrics, type Service } from "./api";
import { bytes } from "./format";
import { lastMetrics } from "./liveMetrics";

// A server in a few lines, to go with a question in any AI chat: the chat can't
// look for itself. Names and states only; Orbital hides likely secrets after it.

/** The program alone: its arguments may hold a password. */
const programName = (command: string) => (command.split(/\s/)[0].split("/").pop() || command).slice(0, 40);

export function summaryText(m: Metrics | undefined, services: Service[] | null, containers: Container[] | null): string {
  const out: string[] = [];
  if (m) {
    out.push(`System: ${m.osName}, kernel ${m.kernel}, up ${Math.floor(m.uptimeSecs / 86400)} days`);
    out.push(`Processor: ${m.cores} cores${m.cpuPercent === null ? "" : `, ${Math.round(m.cpuPercent)}% busy`}, load ${m.load.join(" ")}`);
    out.push(`Memory: ${bytes(m.memUsed)} of ${bytes(m.memTotal)} used, swap ${bytes(m.swapUsed)} of ${bytes(m.swapTotal)}`);
    for (const d of m.disks) out.push(`Disk ${d.mount}: ${bytes(d.availableBytes)} free of ${bytes(d.totalBytes)}`);
    if (m.processes.length) out.push(`Busiest programs: ${m.processes.slice(0, 5).map((p) => `${programName(p.command)} (${Math.round(p.cpuPercent)}% CPU)`).join(", ")}`);
  }
  if (services) {
    const failed = services.filter((s) => s.active === "failed").map((s) => s.unit);
    const running = services.filter((s) => s.sub === "running").map((s) => s.unit.replace(/\.service$/, ""));
    out.push(`Failed services: ${failed.join(", ") || "none"}`);
    out.push(`Running services: ${running.slice(0, 60).join(", ") || "none"}`);
  }
  if (containers) {
    out.push(containers.length ? "Containers:" : "Containers: none");
    for (const c of containers.slice(0, 40)) out.push(`- ${c.names}: ${c.image}, ${c.status}`);
  }
  return out.join("\n");
}

export async function serverSummary(sid: string, has: { systemd: boolean; docker: boolean }): Promise<string> {
  const [m, services, containers] = await Promise.all([
    lastMetrics(sid) ?? api.metrics(sid).catch(() => undefined),
    has.systemd ? api.listServices(sid).catch(() => null) : null,
    has.docker ? api.listContainers(sid).catch(() => null) : null,
  ]);
  return summaryText(m, services, containers);
}
