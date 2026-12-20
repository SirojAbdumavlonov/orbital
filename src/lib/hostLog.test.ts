import { describe, expect, it } from "vitest";
import type { HostEvent, KeyAudit } from "./api";
import { countBad, filterHost, keyNames, keyText } from "./hostLog";

const ev = (p: Partial<HostEvent>): HostEvent => ({ t: 1, kind: "signin", bad: false, user: "alice", address: "203.0.113.5", title: "alice signed in with a key", detail: "", key: null, ...p });

describe("host log", () => {
  const events = [
    ev({}),
    ev({ kind: "failed", user: "", address: "198.51.100.9", title: "5 failed sign-ins from 198.51.100.9", detail: "tried: root" }),
    ev({ kind: "sudo", bad: true, user: "bob", address: "", title: "bob tried sudo: /bin/cat /etc/shadow" }),
  ];
  it("filters by kind, concern and text", () => {
    expect(filterHost(events, "all", false, "")).toHaveLength(3);
    expect(filterHost(events, "sudo", false, "")).toHaveLength(1);
    expect(filterHost(events, "all", true, "")).toHaveLength(1);
    expect(filterHost(events, "all", false, "198.51")).toHaveLength(1);
    expect(filterHost(events, "all", false, "  ROOT ")).toHaveLength(1);
    expect(countBad(events)).toBe(1);
  });
  it("names the key a sign-in used, and says when nobody has it", () => {
    const audit = { complete: true, keys: [{ user: "deploy", line: "", algorithm: "ssh-ed25519", comment: "ci", fingerprint: "SHA256:aaa", options: null, weak: null, also: [] }] } as KeyAudit;
    const names = keyNames(audit);
    expect(keyText("SHA256:aaa", names, true)).toEqual({ text: "deploy (ci)", unknown: false });
    expect(keyText("SHA256:zzz", names, true)).toEqual({ text: "SHA256:zzz", unknown: true });
    // Keys weren't readable: say nothing rather than call every key unknown.
    expect(keyText("SHA256:zzz", names, false).unknown).toBe(false);
    expect(keyText(null, names, true).text).toBe("");
  });
});
