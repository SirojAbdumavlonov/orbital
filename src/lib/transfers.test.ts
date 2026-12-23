import { lostSession } from "./api";
import { describe, expect, it } from "vitest";
import { keepGoing, startable, transferTitle } from "./transfers";

describe("transfer queue", () => {
  it("starts waiting transfers oldest first, two at a time", () => {
    const q = (...s: ("waiting" | "running" | "failed")[]) => s.map((status, i) => ({ id: `t${i}`, status }));
    expect(startable(q("waiting", "waiting", "waiting"))).toEqual(["t0", "t1"]);
    expect(startable(q("running", "waiting", "waiting"))).toEqual(["t1"]);
    expect(startable(q("running", "running", "waiting"))).toEqual([]);
    // A failed one waits for Retry and doesn't hold a slot.
    expect(startable(q("failed", "waiting", "failed", "waiting"))).toEqual(["t1", "t3"]);
    expect(startable(q("waiting"), 0)).toEqual([]);
    expect(startable([])).toEqual([]);
  });

  it("names a transfer by direction", () => {
    expect(transferTitle({ kind: "upload", name: "a.txt" })).toBe("Uploading a.txt");
    expect(transferTitle({ kind: "download", name: "b.iso" })).toBe("Downloading b.iso");
    expect(transferTitle({ kind: "folder", name: "logs" })).toBe("Downloading logs");
  });
});

describe("a transfer whose connection drops", () => {
  const lost = { kind: "NotConnected", message: "lost" };
  it("goes on while each try gets further, and gives up when none does", async () => {
    let bytes = 0;
    let tries = 0;
    await expect(keepGoing(async () => { tries++; bytes += 10; if (tries < 6) throw lost; return "ok"; }, () => bytes)).resolves.toBe("ok");
    tries = 0;
    await expect(keepGoing(async () => { tries++; throw lost; }, () => 0)).rejects.toBe(lost);
    expect(tries).toBe(2);
  });
  it("doesn't repeat other failures", async () => {
    let tries = 0;
    const no = { kind: "PermissionDenied", message: "no" };
    await expect(keepGoing(async () => { tries++; throw no; }, () => tries)).rejects.toBe(no);
    expect(tries).toBe(1);
  });
  it("reconnects the server the engine names, of the two in a copy", () => {
    const args = { srcSessionId: "a", dstSessionId: "b" };
    expect(lostSession({ kind: "NotConnected", data: { sessionId: "b" } }, args)).toBe("b");
    expect(lostSession({ kind: "NotConnected", data: null }, args)).toBe("a");
    expect(lostSession({}, { sessionId: "c" })).toBe("c");
    expect(lostSession({}, {})).toBeNull();
  });
});
