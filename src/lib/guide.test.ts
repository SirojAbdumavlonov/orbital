import { describe, expect, it } from "vitest";
import { guideSteps, startsHidden } from "./guide";

const none = { connected: false, health: false, tool: false, hidden: false };

describe("getting started", () => {
  it("ticks steps off as they happen", () => {
    expect(guideSteps(none, 0).map((s) => s.done)).toEqual([false, false, false, false, false]);
    expect(guideSteps({ ...none, connected: true, tool: true }, 1).map((s) => s.done)).toEqual([true, true, false, true, false]);
    expect(guideSteps(none, 1, true).map((s) => s.id + s.done)).toContain("alertstrue");
  });
  it("is only for new users", () => {
    expect(startsHidden(null, 0)).toBe(false);
    expect(startsHidden(null, 3)).toBe(true);
    expect(startsHidden({ ...none }, 3)).toBe(false);
    expect(startsHidden({ ...none, hidden: true }, 0)).toBe(true);
  });
});
