import { describe, expect, it } from "vitest";
import { containerView, serviceView } from "./afterStart";

const up = { State: { Running: true }, Config: { Image: "nginx:1.27" }, NetworkSettings: { Ports: { "80/tcp": [{ HostIp: "0.0.0.0", HostPort: "8080" }, { HostIp: "::", HostPort: "8080" }], "443/tcp": null } } };

describe("after a container started", () => {
  it("says what is running now", () => {
    expect(containerView(up, 2.4)).toEqual({ detail: "Running · took 2 s\nnginx:1.27 · 8080 → 80" });
    expect(containerView({ ...up, State: { Running: true, Health: { Status: "healthy" } } }, 0.2).detail).toContain("Running and healthy · took 1 s");
    expect(containerView({ ...up, State: { Running: true, Health: { Status: "starting" } } }, 3).detail).toContain("health check still going");
  });
  it("doesn't call it done when the program stopped again", () => {
    expect(containerView({ State: { Running: false, ExitCode: 1 } }, 1).failed).toContain("exit 1");
    expect(containerView({ State: { Running: true, Restarting: true, ExitCode: 127 } }, 1).failed).toContain("exit 127");
    expect(containerView({ State: { Running: false, ExitCode: 0 } }, 1)).toEqual({ detail: "It ran and ended without an error" });
    expect(containerView({ State: { Running: false, OOMKilled: true } }, 1).failed).toContain("memory");
    expect(containerView({ State: { Running: true, Health: { Status: "unhealthy" } } }, 1).failed).toContain("health check fails");
  });
  it("says only that it restarted when the container can't be read", () => {
    expect(containerView(null, 1)).toEqual({});
  });
});

describe("after a service started", () => {
  const p = { ActiveState: "active", SubState: "running", Result: "success", ExecMainStatus: "0", NRestarts: "0", MemoryCurrent: "48234496" };
  it("says what is running now", () => {
    expect(serviceView(p, 0.4)).toEqual({ detail: "Running · took 1 s · 46.0 MB of memory" });
    for (const MemoryCurrent of ["[not set]", "18446744073709551615", ""]) expect(serviceView({ ...p, MemoryCurrent }, 2).detail).toBe("Running · took 2 s");
    expect(serviceView({ ...p, ActiveState: "inactive", SubState: "dead" }, 1).detail).toContain("ended without an error");
    expect(serviceView({ ...p, SubState: "exited" }, 1)).toEqual({});
    expect(serviceView({}, 1)).toEqual({});
  });
  it("doesn't call it done when the program stopped again", () => {
    expect(serviceView({ ...p, ActiveState: "failed", SubState: "failed", Result: "exit-code", ExecMainStatus: "203" }, 1).failed).toContain("exit 203");
    expect(serviceView({ ...p, ActiveState: "activating", SubState: "auto-restart", ExecMainStatus: "1" }, 1).failed).toContain("exit 1");
    expect(serviceView({ ...p, NRestarts: "3" }, 1).failed).toContain("keeps stopping");
    expect(serviceView({ ...p, ActiveState: "failed", Result: "oom-kill" }, 1).failed).toContain("memory");
  });
});
