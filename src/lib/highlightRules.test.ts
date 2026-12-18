import { beforeEach, describe, expect, it } from "vitest";
import { cleanRules, compileRules, compiledRules, parseWords, readRulesFile, rulesFile, saveRules } from "./highlightRules";
import { findMatches } from "./outputHighlight";

const mem = new Map<string, string>();
describe("highlight rules", () => {
  beforeEach(() => {
    mem.clear();
    (globalThis as any).localStorage = { getItem: (k: string) => mem.get(k) ?? null, setItem: (k: string, v: string) => void mem.set(k, v), removeItem: (k: string) => void mem.delete(k) };
  });

  it("splits words and bounds them", () => {
    expect(parseWords(" OOM killed, deployed\nOOM KILLED ,, ")).toEqual(["OOM killed", "deployed"]);
    expect(parseWords("x".repeat(100))[0].length).toBe(60);
    expect(parseWords(Array.from({ length: 50 }, (_, i) => `w${i}`).join(",")).length).toBe(20);
  });

  it("drops what is malformed", () => {
    const r = cleanRules([{ kind: "error", words: ["a", 5] }, { kind: "bad", words: ["x"] }, { kind: "ok", words: [] }, null, { kind: "warn", words: ["w"] }]);
    expect(r).toEqual([{ kind: "error", words: ["a"] }, { kind: "warn", words: ["w"] }]);
    expect(cleanRules("nope")).toEqual([]);
  });

  it("matches words, not patterns", () => {
    const c = compileRules([{ kind: "error", words: ["a.b", "OOM killed"] }]);
    const m = findMatches("a.b and axb and oom KILLED", 40, c);
    expect(m.map((x) => [x.start, x.length, x.kind])).toEqual([[0, 3, "error"], [16, 10, "error"]]);
  });

  it("whole words only for plain words, and beats the built-in colours", () => {
    const c = compileRules([{ kind: "ok", words: ["error"] }]);
    expect(findMatches("errors and error", 40, c).filter((m) => m.kind === "ok").map((m) => m.start)).toEqual([11]);
    expect(findMatches("an error", 40, c)[0].kind).toBe("ok");
  });

  it("is stored, cached and shared as a file", () => {
    saveRules([{ kind: "warn", words: ["slow query"] }]);
    expect(compiledRules()).toHaveLength(1);
    saveRules([]);
    expect(compiledRules()).toHaveLength(0);
    const text = rulesFile([{ kind: "ok", words: ["deployed"] }]);
    expect(readRulesFile(text)).toEqual({ ok: true, rules: [{ kind: "ok", words: ["deployed"] }] });
    expect(readRulesFile("{}").ok).toBe(false);
    expect(readRulesFile("nope").ok).toBe(false);
    expect(readRulesFile(JSON.stringify({ kind: "orbital-highlight-rules", rules: [{ kind: "x", words: ["a"] }] })).ok).toBe(false);
  });
});
