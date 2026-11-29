import { describe, expect, it } from "vitest";
import { DELAY_MS, GRACE_MS, waitFor } from "./Tooltips";

describe("tooltip timing", () => {
  it("waits before the first tip", () => {
    expect(waitFor(0, 10_000)).toBe(DELAY_MS);
  });
  it("shows the next one at once while moving along a toolbar", () => {
    expect(waitFor(10_000, 10_000 + GRACE_MS - 1)).toBe(0);
    expect(waitFor(10_000, 10_000 + GRACE_MS + 1)).toBe(DELAY_MS);
  });
});
