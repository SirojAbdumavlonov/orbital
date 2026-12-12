import { describe, expect, it } from "vitest";
import { startable, transferTitle } from "./transfers";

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
