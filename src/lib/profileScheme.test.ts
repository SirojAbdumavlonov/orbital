import { beforeEach, describe, expect, it } from "vitest";
import { schemeFor, setSchemeFor, validScheme } from "./profileScheme";

const mem = new Map<string, string>();
beforeEach(() => {
  mem.clear();
  (globalThis as any).localStorage = { getItem: (k: string) => mem.get(k) ?? null, setItem: (k: string, v: string) => void mem.set(k, v), removeItem: (k: string) => void mem.delete(k) };
});

describe("a server's own terminal colours", () => {
  it("knows the schemes", () => {
    expect(validScheme("orbital")).toBe(true);
    expect(validScheme("nope")).toBe(false);
    expect(validScheme(3)).toBe(false);
  });
  it("is kept per server and can be cleared", () => {
    expect(schemeFor("a")).toBeNull();
    setSchemeFor("a", "orbital");
    expect(schemeFor("a")).toBe("orbital");
    expect(schemeFor("b")).toBeNull();
    setSchemeFor("a", null);
    expect(schemeFor("a")).toBeNull();
  });
  it("ignores a damaged value", () => {
    mem.set("orbital.profileScheme.a", "<script>");
    expect(schemeFor("a")).toBeNull();
  });
});
