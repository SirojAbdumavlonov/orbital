import { describe, expect, it } from "vitest";
import type { CertbotStatus, CronReport, Metrics, SshdReport, SystemInfo } from "./api";
import type { FirewallState } from "./firewall";
import { checkup } from "./checkup";

const GB = 1024 ** 3;
const metrics = (over: Partial<Metrics> = {}): Metrics =>
  ({
    cores: 4,
    load: [0.5, 0.4, 0.3],
    memTotal: 8 * GB,
    memAvailable: 5 * GB,
    swapTotal: 0,
    disks: [{ filesystem: "/dev/sda1", fsType: "ext4", mount: "/", totalBytes: 100 * GB, usedBytes: 40 * GB, availableBytes: 60 * GB, usedPercent: 40 }],
    ...over,
  }) as unknown as Metrics;
const info = (over: Partial<SystemInfo> = {}): SystemInfo => ({ failedUnits: [], updates: 0, securityUpdates: 0, rebootRequired: false, ...over }) as unknown as SystemInfo;
const firewall = (active: boolean): FirewallState => ({ tool: "ufw", active, rules: 0, incoming: "deny" });

describe("checkup", () => {
  it("a healthy server is all ok", () => {
    const f = checkup({ info: info(), metrics: metrics(), sshd: null, firewall: firewall(true), certs: null });
    expect(f.every((x) => x.level === "ok")).toBe(true);
    expect(f.map((x) => x.title)).toContain("Up to date");
  });

  it("finds the problems, worst first, each with where to fix it", () => {
    const f = checkup({
      info: info({ failedUnits: ["shop.service"], updates: 12, securityUpdates: 3, rebootRequired: true }),
      metrics: metrics({ memAvailable: 0.5 * GB, disks: [{ filesystem: "/dev/sda1", fsType: "ext4", mount: "/", totalBytes: 100 * GB, usedBytes: 93 * GB, availableBytes: 7 * GB, usedPercent: 93 }] } as Partial<Metrics>),
      sshd: { readable: true, checks: [{ id: "root", title: "Root can sign in with a password", level: "bad", setting: "PermitRootLogin", value: "yes", advice: "Set it to prohibit-password" }] } as unknown as SshdReport,
      firewall: "absent",
      certs: { certificates: [{ name: "shop.example.com", domains: [], expires: null, daysLeft: 3, valid: true, keyType: null, certificatePath: null, privateKeyPath: null, status: "" }], autoRenew: { via: "certbot.timer", active: false, nextRun: null }, error: null } as unknown as CertbotStatus,
    });
    const bad = f.filter((x) => x.level === "bad").map((x) => x.title);
    expect(bad).toEqual(expect.arrayContaining(["Disk / is 93% full", "1 service has failed", "3 security updates waiting", "SSH: Root can sign in with a password", "Certificate shop.example.com expires in 3 days"]));
    expect(f.findIndex((x) => x.level !== "bad")).toBeGreaterThan(bad.length - 1);
    expect(f.find((x) => x.title === "1 service has failed")?.go?.tab).toBe("services");
    expect(f.map((x) => x.title)).toEqual(expect.arrayContaining(["A reboot is needed", "No firewall found", "Certificates don't renew automatically"]));
    expect(f.find((x) => x.title.startsWith("Only "))?.level).toBe("bad");
  });

  it("flags containers that restart or crashed", () => {
    const c = (names: string, state: string, status: string) => ({ id: names, names, image: "x", state, status, ports: "", createdAt: "", composeProject: null });
    const f = checkup({ info: null, metrics: null, sshd: null, firewall: null, certs: null, containers: [c("web", "running", "Up 2 days"), c("worker", "restarting", "Restarting (1) 5 seconds ago"), c("job", "exited", "Exited (137) 1 hour ago"), c("old", "exited", "Exited (0) 3 days ago")] });
    expect(f.map((x) => [x.level, x.title])).toEqual([
      ["bad", "Container worker keeps restarting"],
      ["warn", "Container job stopped with an error"],
    ]);
    expect(f[0].go?.tab).toBe("tool:docker");
  });

  it("tells about cron jobs whose last run failed, not paused ones", () => {
    const cron = (...jobs: object[]) => ({ jobs }) as unknown as CronReport;
    const none = { info: null, metrics: null, sshd: null, firewall: null, certs: null };
    expect(checkup({ ...none, cron: cron({ lastFailed: "exit 3", paused: true }, { lastFailed: null, paused: false }) })).toEqual([]);
    const f = checkup({ ...none, cron: cron({ lastFailed: "exit 3", paused: false }, { lastFailed: "signal 9", paused: false }) });
    expect(f.map((x) => [x.level, x.title, x.go?.tab])).toEqual([["warn", "2 cron jobs failed the last time they ran", "tool:cron"]]);
  });

  it("missing data is skipped, not reported as a problem", () => {
    expect(checkup({ info: null, metrics: null, sshd: null, firewall: null, certs: null })).toEqual([]);
  });
});
