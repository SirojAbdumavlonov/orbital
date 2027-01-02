import { describe, expect, it } from "vitest";
import type { ProjectWay } from "./api";
import { canGenerate, failHints, firstValue, isSecret, looksLikeRepo, missing, projectName, randomSecret, toSpec } from "./putOnline";

const way = (p: Partial<ProjectWay> = {}): ProjectWay => ({ kind: "service", title: "Express", build: "npm ci", start: "npm run start", port: 3000, innerPort: null, output: "", node: null, needs: [{ id: "node:24", title: "" }], warnings: [], blocker: null, ...p });

describe("put my project online", () => {
  it("names a project from its address or folder", () => {
    for (const [from, want] of [
      ["https://github.com/you/My_Shop.git", "my-shop"],
      ["https://github.com/you/shop/tree/main/src?x=1", "shop"],
      ["https://gitlab.com/a/b/shop/-/tree/main", "shop"],
      ["git@github.com:you/api.git", "api"],
      ["/Users/you/code/Моя shop/", "shop"],
      ["C:\\code\\site", "site"],
      ["", ""],
    ]) expect(projectName(from)).toBe(want);
  });

  it("knows a repository's address", () => {
    expect(looksLikeRepo("github.com/you/shop")).toBe(true);
    expect(looksLikeRepo("git@github.com:you/shop.git")).toBe(true);
    expect(looksLikeRepo("my shop")).toBe(false);
    expect(looksLikeRepo("https://github.com")).toBe(false);
  });

  it("offers to make up only the project's own secrets", () => {
    expect(canGenerate("NEXTAUTH_SECRET")).toBe(true);
    expect(canGenerate("DJANGO_SECRET_KEY")).toBe(true);
    expect(canGenerate("STRIPE_SECRET_KEY")).toBe(false);
    expect(canGenerate("GOOGLE_CLIENT_SECRET")).toBe(false);
    expect(canGenerate("PORT")).toBe(false);
    expect(randomSecret()).toMatch(/^[A-Za-z0-9]{48}$/);
    expect(isSecret("DATABASE_URL")).toBe(true);
    expect(isSecret("SITE_NAME")).toBe(false);
  });

  it("starts a field with a value that could be real", () => {
    const s = (name: string, example: string, value = "") => firstValue({ name, example, value });
    expect(s("LANGUAGE", "en")).toBe("en");
    expect(s("SITE_NAME", "your-site")).toBe("");
    expect(s("API_TOKEN", "abc123")).toBe("");
    expect(s("API_TOKEN", "abc123", "mine")).toBe("mine");
  });

  it("sends only filled-in settings", () => {
    const spec = toSpec({ name: "shop", sub: "", way: way(), swapMb: null, env: [["A", "1"], ["B", ""], ["", "x"]], branch: "main", folder: null });
    expect(spec.env).toEqual([["A", "1"]]);
    expect(spec.needs).toEqual(["node:24"]);
  });

  it("says what is missing before the start", () => {
    expect(missing(way())).toBeNull();
    expect(missing(way({ port: null }))).toBeNull();
    expect(missing(way({ start: " " }))).toContain("command");
    expect(missing(way({ port: 80 }))).toContain("1024");
    expect(missing(way({ kind: "docker" }))).toContain("both ports");
  });

  it("explains the usual failures", () => {
    const h = (s: string) => failHints(s, "service").join("\n");
    expect(h("Error: listen EADDRINUSE: address already in use :::3000")).toContain("uses that port");
    expect(h("FATAL ERROR: JavaScript heap out of memory")).toContain("memory");
    expect(h("Killed\n")).toContain("memory");
    expect(h("KeyError: 'DATABASE_URL'")).toContain("setting");
    expect(h("connect ECONNREFUSED 127.0.0.1:5432")).toContain("database");
    expect(h("ModuleNotFoundError: No module named 'flask'")).toContain("requirements.txt");
    expect(h("something odd")).toContain("last lines");
  });
});
