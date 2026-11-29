import { describe, expect, it } from "vitest";
import { fleetRow, toCsv, toMarkdown } from "./fleetReport";

const metrics: any = { osName: "Ubuntu 24.04", kernel: "6.8.0", cores: 4, memTotal: 8 * 1024 ** 3, memUsed: 2 * 1024 ** 3, uptimeSecs: 3 * 86400,
  disks: [{ mount: "/", fsType: "ext4", totalBytes: 100, usedPercent: 40 }, { mount: "/var/lib/docker", fsType: "xfs", totalBytes: 100, usedPercent: 91 }, { mount: "/run", fsType: "tmpfs", totalBytes: 10, usedPercent: 99 }] };
const info: any = { os: "Ubuntu 24.04.1 LTS", kernel: "6.8.0-45-generic", cpuThreads: 8, updates: 12, securityUpdates: 3, rebootRequired: true,
  addresses: [{ interface: "eth0", address: "203.0.113.10/32" }, { interface: "docker0", address: "172.17.0.1/16" }, { interface: "eth0", address: "2001:db8::1/64" }] };

describe("server report", () => {
  it("collects the facts of a connected server", () => {
    const r = fleetRow({ name: "web-1", address: "deploy@203.0.113.10", group: "Production", info, metrics });
    expect(r).toMatchObject({ connected: true, os: "Ubuntu 24.04.1 LTS", cpus: 8, memoryGb: 8, memoryUsedPct: 25, disk: "/var/lib/docker", diskPct: 91, uptimeDays: 3, securityUpdates: 3, rebootRequired: true });
    expect(r.addresses).toBe("203.0.113.10 2001:db8::1");
  });
  it("leaves a disconnected server's numbers empty", () => {
    const r = fleetRow({ name: "db", address: "ops@198.51.100.4", group: "", info: null, metrics: null });
    expect(r.connected).toBe(false);
    expect(r.cpus).toBeNull();
    expect(toCsv([r]).split("\r\n")[1]).toBe("db,,ops@198.51.100.4,no,,,,,,,,,,,,");
  });
  it("writes CSV that spreadsheets open safely", () => {
    const r = fleetRow({ name: 'Web "A", main', address: "=cmd|' /C calc'!A0", group: "", info: null, metrics: null });
    const line = toCsv([r]).split("\r\n")[1];
    expect(line.startsWith('"Web ""A"", main",')).toBe(true);
    expect(line).toContain(`"'=cmd|' /C calc'!A0"`);
  });
  it("writes a Markdown table", () => {
    const md = toMarkdown([fleetRow({ name: "a|b", address: "x", group: "", info, metrics })], new Date("2026-11-29T10:00:00Z"));
    expect(md).toContain("As of 2026-11-29 10:00 UTC · 1 of 1 connected");
    expect(md).toContain("| a\\|b |");
  });
});
