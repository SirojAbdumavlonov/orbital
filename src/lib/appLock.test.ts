import { describe, expect, it } from "vitest";
import { lockChoiceText, LOCK_CHOICES, shouldReport } from "./appLock";

describe("app lock", () => {
  it("reports input at most every few seconds", () => {
    expect(shouldReport(10_000, 0)).toBe(true);
    expect(shouldReport(10_000, 6_000)).toBe(false);
    expect(shouldReport(10_000, 5_000)).toBe(true);
  });
  it("words the choices", () => {
    expect(LOCK_CHOICES.map(lockChoiceText)).toEqual(["Never", "5 min", "10 min", "15 min", "30 min", "1 hour"]);
  });
});
