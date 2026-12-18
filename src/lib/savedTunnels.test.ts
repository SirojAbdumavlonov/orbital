import { describe, expect, it } from "vitest";
import type { TunnelInfo } from "./api";
import { routeText, runningFor, SavedTunnel, stateOf, tunnelProblem } from "./savedTunnels";

const info = (o: Partial<TunnelInfo>): TunnelInfo => ({ id: "x", sessionId: "s", localPort: 5432, remoteHost: "localhost", remotePort: 5432, openConnections: 0, totalConnections: 0, bytes: 0, label: null, lastError: null, ...o } as TunnelInfo);
const saved = (o: Partial<SavedTunnel>): SavedTunnel => ({ id: "a", name: "db", kind: "forward", remoteHost: "localhost", remotePort: 5432, localPort: null, ...o });

describe("saved tunnels", () => {
  it("checks what can be saved", () => {
    expect(tunnelProblem({ kind: "forward", remoteHost: "localhost", remotePort: 5432, localPort: null })).toBeNull();
    expect(tunnelProblem({ kind: "forward", remoteHost: "localhost", remotePort: null, localPort: null })).toMatch(/port on the server/);
    expect(tunnelProblem({ kind: "forward", remoteHost: "bad host!", remotePort: 80, localPort: null })).toMatch(/host/);
    expect(tunnelProblem({ kind: "forward", remoteHost: "db", remotePort: 80, localPort: 70000 })).toMatch(/1–65535/);
    expect(tunnelProblem({ kind: "socks", remoteHost: "", remotePort: null, localPort: 1080 })).toBeNull();
  });
  it("finds the running tunnel of a saved one", () => {
    const list = [info({ id: "1", socks: true, localPort: 1080 }), info({ id: "2" })];
    expect(runningFor(saved({}), list)?.id).toBe("2");
    expect(runningFor(saved({ kind: "socks" }), list)?.id).toBe("1");
    expect(runningFor(saved({ remotePort: 6379 }), list)).toBeUndefined();
    expect(runningFor(saved({ localPort: 9999 }), list)).toBeUndefined();
  });
  it("tells the four states apart", () => {
    expect(stateOf(undefined, false, undefined)).toBe("stopped");
    expect(stateOf(undefined, true, undefined)).toBe("connecting");
    expect(stateOf(info({}), false, undefined)).toBe("listening");
    expect(stateOf(info({ lastError: "nothing answers" }), false, undefined)).toBe("failed");
    expect(stateOf(undefined, false, "refused")).toBe("failed");
  });
  it("words the route", () => {
    expect(routeText(saved({ localPort: 15432 }))).toBe("127.0.0.1:15432 → localhost:5432");
    expect(routeText(saved({ kind: "socks", localPort: 1080 }))).toContain("SOCKS5");
  });
});
