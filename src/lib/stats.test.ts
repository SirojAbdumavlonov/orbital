import { expect, it, vi } from "vitest";
import { needsNotice } from "./stats";

vi.mock("./api", () => ({ api: {} }));

it("shows the notice unless statistics are off or it was answered", () => {
  const state = (enabled: boolean | null, available = true) => ({ available, enabled, details: false, name: "" });
  expect(needsNotice(state(null), false)).toBe(true);
  expect(needsNotice(state(true), false)).toBe(true);
  expect(needsNotice(state(false), false)).toBe(false);
  expect(needsNotice(state(null), true)).toBe(false);
  expect(needsNotice(state(null, false), false)).toBe(false);
  expect(needsNotice(null, false)).toBe(false);
});
