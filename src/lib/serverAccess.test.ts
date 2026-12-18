import { describe, expect, it, vi } from "vitest";
import { onServer, whyNot } from "./serverAccess";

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

describe("whyNot", () => {
  it("says what to do when a server needs the user", () => {
    expect(whyNot({ kind: "CredentialsRequired", message: "x" })).toMatch(/Connect to it once/);
    expect(whyNot({ kind: "UnknownHostKey", message: "x" })).toMatch(/fingerprint/);
  });
  it("otherwise gives the error itself", () => {
    expect(whyNot({ kind: "Other", message: "connection refused" })).toBe("connection refused");
  });
});
