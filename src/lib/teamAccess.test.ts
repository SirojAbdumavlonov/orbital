import { describe, expect, it, vi } from "vitest";
import { hasAccess, inBatches, onServer, removalPlan, whyNot, type RowState } from "./teamAccess";

describe("onServer", () => {
  it("uses a session that is already open and leaves it open", async () => {
    const io = { connect: vi.fn(), disconnect: vi.fn() };
    expect(await onServer("p1", () => "s1", async (sid) => sid, io)).toBe("s1");
    expect(io.connect).not.toHaveBeenCalled();
    expect(io.disconnect).not.toHaveBeenCalled();
  });

  it("closes a session it opened, also when the work fails", async () => {
    const io = { connect: vi.fn(async () => ({ id: "s2" })), disconnect: vi.fn(async () => {}) };
    await expect(onServer("p1", () => null, async () => { throw new Error("no"); }, io)).rejects.toThrow("no");
    expect(io.disconnect).toHaveBeenCalledWith("s2");
  });
});

describe("inBatches", () => {
  it("does everything, never more than the size at once", async () => {
    let now = 0, most = 0;
    const done: number[] = [];
    await inBatches([1, 2, 3, 4, 5, 6, 7], 3, async (n) => {
      most = Math.max(most, ++now);
      await new Promise((r) => setTimeout(r, 2));
      now--;
      done.push(n);
    });
    expect(done.sort()).toEqual([1, 2, 3, 4, 5, 6, 7]);
    expect(most).toBe(3);
  });
});

describe("removalPlan", () => {
  const states: Record<string, RowState> = {
    a: { kind: "current", user: "deploy", until: null },
    b: { kind: "none", user: "deploy", until: null },
    c: { kind: "old", user: "root", until: null },
    d: { kind: "error", message: "timed out" },
  };
  it("takes away current and replaced keys, and names what it couldn't check", () => {
    expect(removalPlan(["a", "b", "c", "d"], states)).toEqual({ checking: false, take: ["a", "c"], unknown: ["d"] });
  });
  it("isn't ready while any server is still being checked", () => {
    expect(removalPlan(["a", "e"], states).checking).toBe(true);
    expect(removalPlan(["a"], { a: { kind: "checking" } }).checking).toBe(true);
  });
  it("counts a replaced key as access", () => {
    expect(hasAccess(states.c)).toBe(true);
    expect(hasAccess(states.b)).toBe(false);
  });
});

describe("whyNot", () => {
  it("says what to do when a server needs the user", () => {
    expect(whyNot({ kind: "CredentialsRequired", message: "x" })).toMatch(/Connect to it once/);
    expect(whyNot({ kind: "UnknownHostKey", message: "x" })).toMatch(/fingerprint/);
  });
  it("otherwise gives the error itself", () => {
    expect(whyNot({ kind: "Other", message: "connection refused" })).toBe("connection refused");
  });
});
