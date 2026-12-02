import { describe, expect, it } from "vitest";
import { metricsDelay } from "./polling";

describe("metrics polling", () => {
  it("follows the setting for the server in view, 10 s for the rest", () => {
    expect(metricsDelay(true, false, 3)).toBe(3000);
    expect(metricsDelay(false, false, 3)).toBe(10_000);
    expect(metricsDelay(true, false, 0)).toBe(1000);
  });
  it("slows down while the window is hidden, still under the 3 min health alerts need", () => {
    expect(metricsDelay(true, true, 2)).toBe(30_000);
    expect(metricsDelay(false, true, 2)).toBeLessThan(3 * 60_000);
  });
});
