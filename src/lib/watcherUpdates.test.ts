import { describe, expect, it } from "vitest";
import { missReason, needsVisit, noticeSignature } from "./watcherUpdates";
import { keyLabel } from "./serverWatch";

describe("updating server alerts after an Orbital update", () => {
  it("visits only servers last seen with another watcher, and not connected ones", () => {
    const known = { a: "1.3.0", b: "1.4.0", c: "unknown", d: "1.3.0" };
    expect(needsVisit(known, "1.4.0", new Set(["d"]))).toEqual(["a", "c"]);
    expect(needsVisit({}, "1.4.0", new Set())).toEqual([]);
    // Newer, from an Orbital on another computer: nothing to do there.
    expect(needsVisit({ a: "1.10.0", b: "unknown" }, "1.4.0", new Set())).toEqual(["b"]);
  });

  it("says why a server couldn't be reached by itself", () => {
    expect(missReason("CredentialsRequired", "x")).toMatch(/password/);
    expect(missReason("UnknownHostKey", "x")).toMatch(/host key/);
    expect(missReason("PresenceRequired", "")).toMatch(/Touch ID/);
    expect(missReason("ConnectFailed", "ConnectFailed: timed out reaching 203.0.113.10:22")).toBe("timed out reaching 203.0.113.10:22");
    expect(missReason("Other", "")).toBe("it couldn't be reached");
  });

  it("a closed warning comes back only when another server joins it", () => {
    const one = { a: { name: "web-1", reason: "r" } };
    const two = { ...one, b: { name: "db-1", reason: "r" } };
    expect(noticeSignature(one, "1.4.0")).toBe(noticeSignature({ a: { name: "renamed", reason: "other" } }, "1.4.0"));
    expect(noticeSignature(one, "1.4.0")).not.toBe(noticeSignature(two, "1.4.0"));
    expect(noticeSignature(one, "1.4.0")).not.toBe(noticeSignature(one, "1.5.0"));
  });

  it("names the new problems in words", () => {
    expect(keyLabel("backup:db")).toBe("Backup db");
    expect(keyLabel("stopped:nginx.service")).toBe("Not running: nginx");
    expect(keyLabel("firewall")).toBe("Firewall");
    expect(keyLabel("smart:/dev/sda")).toBe("Disk health /dev/sda");
  });
});
