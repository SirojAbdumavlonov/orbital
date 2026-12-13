import { describe, expect, it } from "vitest";
import { dueOnReturn, metricsDelay } from "./polling";

describe("metrics polling", () => {
  it("follows the setting for the server in view, 30 s for the rest", () => {
    expect(metricsDelay(true, false, 3)).toBe(3000);
    expect(metricsDelay(false, false, 3)).toBe(30_000);
    expect(metricsDelay(true, false, 0)).toBe(1000);
    expect(metricsDelay(false, false, 3, 20)).toBe(60_000);
    expect(metricsDelay(true, false, 3, 20)).toBe(3000);
  });
  it("slows down while the window is hidden, still under the 3 min health alerts need", () => {
    expect(metricsDelay(true, true, 2)).toBe(60_000);
    expect(metricsDelay(false, true, 2)).toBeLessThan(3 * 60_000);
  });
  it("runs a paused poll at once on return only when it fell due", () => {
    expect(dueOnReturn(0, 4000, 5000)).toBe(false);
    expect(dueOnReturn(0, 5000, 5000)).toBe(true);
    expect(dueOnReturn(0, 60_000, 5000)).toBe(true);
  });
});
