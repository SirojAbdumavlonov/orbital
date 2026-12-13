import { beforeEach, describe, expect, it } from "vitest";
import { resetStray, shouldShow, strayText } from "./strayErrors";

describe("stray errors", () => {
  beforeEach(resetStray);
  it("shows a message once in 15 seconds", () => {
    expect(shouldShow("boom", 0)).toBe(true);
    expect(shouldShow("boom", 5_000)).toBe(false);
    expect(shouldShow("boom", 16_000)).toBe(true);
  });
  it("caps a burst of different messages", () => {
    expect([1, 2, 3, 4].map((n) => shouldShow(`m${n}`, n))).toEqual([true, true, true, false]);
  });
  it("reads text from anything thrown", () => {
    expect(strayText(new Error("x"))).toBe("x");
    expect(strayText("y")).toBe("y");
    expect(strayText({ a: 1 })).toBe('{"a":1}');
    expect(strayText(undefined)).toBe("Unknown error");
  });
});
