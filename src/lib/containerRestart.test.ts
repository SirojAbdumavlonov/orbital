import { describe, expect, it } from "vitest";
import { restartView } from "./containerRestart";

const up = { State: { Running: true }, Config: { Image: "nginx:1.27" }, NetworkSettings: { Ports: { "80/tcp": [{ HostIp: "0.0.0.0", HostPort: "8080" }, { HostIp: "::", HostPort: "8080" }], "443/tcp": null } } };

describe("after a container restart", () => {
  it("says what is running now", () => {
    expect(restartView(up, 2.4)).toEqual({ detail: "Running · took 2 s\nnginx:1.27 · 8080 → 80" });
    expect(restartView({ ...up, State: { Running: true, Health: { Status: "healthy" } } }, 0.2).detail).toContain("Running and healthy · took 1 s");
    expect(restartView({ ...up, State: { Running: true, Health: { Status: "starting" } } }, 3).detail).toContain("health check still going");
  });
  it("doesn't call it done when the program stopped again", () => {
    expect(restartView({ State: { Running: false, ExitCode: 1 } }, 1).failed).toContain("exit 1");
    expect(restartView({ State: { Running: true, Restarting: true, ExitCode: 127 } }, 1).failed).toContain("exit 127");
    expect(restartView({ State: { Running: false, OOMKilled: true } }, 1).failed).toContain("memory");
    expect(restartView({ State: { Running: true, Health: { Status: "unhealthy" } } }, 1).failed).toContain("health check fails");
  });
  it("says only that it restarted when the container can't be read", () => {
    expect(restartView(null, 1)).toEqual({});
  });
});
