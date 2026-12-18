import { describe, expect, it } from "vitest";
import { findMatches } from "./outputHighlight";

const kinds = (s: string) => findMatches(s).map((m) => [s.slice(m.start, m.start + m.length), m.kind]);

describe("colouring output", () => {
  it("finds errors, warnings and successes as whole words", () => {
    expect(kinds("nginx: [emerg] bind() failed (98: Address already in use)")).toEqual([["failed", "error"]]);
    expect(kinds("WARNING: deprecated option")).toEqual([["WARNING", "warn"], ["deprecated", "warn"]]);
    expect(kinds("Test passed, done")).toEqual([["passed", "ok"], ["done", "ok"]]);
    expect(kinds("terrorist errorless")).toEqual([]);
  });
  it("finds addresses, links and times", () => {
    expect(kinds("from 203.0.113.50:443 at 2026-12-18T17:02:06+0000")).toEqual([["203.0.113.50:443", "ip"], ["2026-12-18T17:02:06+0000", "time"]]);
    expect(kinds("Dec 18 17:02:06 host sshd")).toEqual([["Dec 18 17:02:06", "time"]]);
    expect(kinds("see https://example.com/a?b=1 now")).toEqual([["https://example.com/a?b=1", "url"]]);
  });
  it("doesn't take version numbers for addresses, or colour inside a link twice", () => {
    expect(kinds("version 1.2.3.999 and 300.1.1.1")).toEqual([]);
    expect(kinds("https://example.com/error/203.0.113.7")).toEqual([["https://example.com/error/203.0.113.7", "url"]]);
  });
  it("keeps matches apart and in order, and stops at the limit", () => {
    const m = findMatches("error warn error");
    expect(m.map((x) => x.start)).toEqual([0, 6, 11]);
    expect(findMatches("error ".repeat(100), 5)).toHaveLength(5);
  });
});
