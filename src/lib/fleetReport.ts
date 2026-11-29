import type { Metrics, SystemInfo } from "./api";

/** One server in the report; missing facts stay null (not connected, or not known). */
export interface FleetRow {
  name: string;
  address: string;
  group: string;
  connected: boolean;
  os: string | null;
  kernel: string | null;
  cpus: number | null;
  memoryGb: number | null;
  memoryUsedPct: number | null;
  /** Fullest real disk: its mount and how full. */
  disk: string | null;
  diskPct: number | null;
  uptimeDays: number | null;
  updates: number | null;
  securityUpdates: number | null;
  rebootRequired: boolean | null;
  addresses: string;
}

export interface FleetInput {
  name: string;
  address: string;
  group: string;
  info: SystemInfo | null;
  metrics: Metrics | null;
}

const round1 = (n: number) => Math.round(n * 10) / 10;

export function fleetRow(x: FleetInput): FleetRow {
  const m = x.metrics;
  const i = x.info;
  const disks = (m?.disks ?? []).filter((d) => d.totalBytes > 0 && !/^(tmpfs|devtmpfs|overlay|squashfs)$/.test(d.fsType));
  const fullest = disks.sort((a, b) => b.usedPercent - a.usedPercent)[0];
  return {
    name: x.name,
    address: x.address,
    group: x.group,
    connected: !!(m || i),
    os: i?.os ?? m?.osName ?? null,
    kernel: i?.kernel ?? m?.kernel ?? null,
    cpus: i?.cpuThreads ?? m?.cores ?? null,
    memoryGb: m ? round1(m.memTotal / 1024 ** 3) : null,
    memoryUsedPct: m && m.memTotal ? Math.round((m.memUsed / m.memTotal) * 100) : null,
    disk: fullest?.mount ?? null,
    diskPct: fullest ? Math.round(fullest.usedPercent) : null,
    uptimeDays: m ? round1(m.uptimeSecs / 86400) : null,
    updates: i?.updates ?? null,
    securityUpdates: i?.securityUpdates ?? null,
    rebootRequired: i ? i.rebootRequired : null,
    addresses: (i?.addresses ?? []).filter((a) => !a.interface.startsWith("docker") && !a.interface.startsWith("br-") && !a.interface.startsWith("veth")).map((a) => a.address.replace(/\/\d+$/, "")).join(" "),
  };
}

export const COLUMNS: [keyof FleetRow, string][] = [
  ["name", "Server"], ["group", "Group"], ["address", "SSH"], ["connected", "Connected"], ["os", "OS"], ["kernel", "Kernel"],
  ["cpus", "CPUs"], ["memoryGb", "Memory GB"], ["memoryUsedPct", "Memory used %"], ["disk", "Fullest disk"], ["diskPct", "Disk used %"],
  ["uptimeDays", "Up (days)"], ["updates", "Updates"], ["securityUpdates", "Security updates"], ["rebootRequired", "Restart needed"], ["addresses", "Addresses"],
];

const cell = (v: FleetRow[keyof FleetRow]) => (v == null ? "" : typeof v === "boolean" ? (v ? "yes" : "no") : String(v));

/** RFC 4180 CSV: quoted when needed, CRLF line ends (spreadsheets open it as is). */
export function toCsv(rows: FleetRow[]): string {
  const q = (s: string) => (/[",\r\n]/.test(s) || /^[=+\-@]/.test(s) ? `"${(/^[=+\-@]/.test(s) ? "'" : "") + s.replace(/"/g, '""')}"` : s);
  return [COLUMNS.map(([, h]) => q(h)).join(","), ...rows.map((r) => COLUMNS.map(([k]) => q(cell(r[k]))).join(","))].join("\r\n") + "\r\n";
}

/** A Markdown table, for a wiki page or a chat message. */
export function toMarkdown(rows: FleetRow[], when: Date): string {
  const esc = (s: string) => s.replace(/\|/g, "\\|").replace(/\n/g, " ");
  const head = `| ${COLUMNS.map(([, h]) => h).join(" | ")} |\n|${COLUMNS.map(() => " --- ").join("|")}|`;
  const body = rows.map((r) => `| ${COLUMNS.map(([k]) => esc(cell(r[k])) || "—").join(" | ")} |`).join("\n");
  return `# Servers\n\nAs of ${when.toISOString().slice(0, 16).replace("T", " ")} UTC · ${rows.filter((r) => r.connected).length} of ${rows.length} connected\n\n${head}\n${body}\n`;
}
