import { beforeEach, expect, it, vi } from "vitest";
import rust from "../../crates/orbital-core/src/stats.rs?raw";
import apiSource from "./api.ts?raw";
import { countError, takeErrors } from "./errorCounts";
import { TOOL_AREA } from "./toolAreas";
import { countCommand, countUse, FEATURE_OF, OTHER_FEATURES, PART_OF, returnUsage, setCounting, takeUsage } from "./usageCounts";

const kept = new Map<string, string>();
vi.stubGlobal("localStorage", { getItem: (k: string) => kept.get(k) ?? null, setItem: (k: string, v: string) => void kept.set(k, v), removeItem: (k: string) => void kept.delete(k) });
beforeEach(() => kept.clear());

const list = (name: string) => {
  const body = rust.match(new RegExp(`pub const ${name}: &\\[&str\\] = &\\[([\\s\\S]*?)\\];`))![1].replace(/\/\/.*/g, "");
  return [...body.matchAll(/"([^"]+)"/g)].map((m) => m[1]);
};

it("uses the engine's lists", () => {
  expect([...new Set([...Object.values(FEATURE_OF), ...OTHER_FEATURES])].sort()).toEqual(list("FEATURES").sort());
  for (const part of [...Object.values(PART_OF), "dialog", "background"]) expect(list("PARTS")).toContain(part);
  for (const tool of Object.keys(TOOL_AREA)) expect(list("VIEWS"), tool).toContain(tool);
  // Every counted command exists.
  for (const cmd of Object.keys(FEATURE_OF)) expect(apiSource, cmd).toContain(`"${cmd}"`);
});

it("counts commands that are a feature, and nothing else", () => {
  countCommand("safe_write");
  countCommand("safe_write");
  countCommand("list_dir");
  countCommand("toString");
  countUse("views", "docker");
  expect(takeUsage()).toEqual({ views: { docker: 1 }, features: { safe_save: 2 }, crashes: {} });
  expect(takeUsage()).toEqual({ views: {}, features: {}, crashes: {} });
});

it("adds a report that didn't arrive to the next one", () => {
  countUse("views", "docker");
  const lost = takeUsage();
  countUse("views", "docker");
  returnUsage(lost);
  expect(takeUsage().views).toEqual({ docker: 2 });
});

it("counts nothing while statistics are off, and forgets what it had", () => {
  countUse("views", "docker");
  setCounting(false);
  countUse("views", "files");
  countError("connect", "AuthFailed");
  setCounting(true);
  expect(takeUsage().views).toEqual({});
  expect(takeErrors()).toEqual({});
});
