import { describe, expect, it } from "vitest";
import { skewText, timeIn, untilText } from "./SystemView";

describe("clock skew in words", () => {
  it("is quiet when the clocks agree", () => {
    expect(skewText(null)).toBeNull();
    expect(skewText(2)).toBeNull();
    expect(skewText(-1)).toBeNull();
  });
  it("says how far and which way", () => {
    expect(skewText(45)).toBe("45 s ahead of this computer");
    expect(skewText(-600)).toBe("10 min behind this computer");
    expect(skewText(3 * 3600)).toBe("3 h ahead of this computer");
    expect(skewText(-5 * 86400)).toBe("5 days behind this computer");
  });
  it("shows the time in a zone, or nothing for an unknown one", () => {
    expect(timeIn("UTC", 0)).toMatch(/(00|12).00/);
    expect(timeIn("Not/AZone", 0)).toBeNull();
  });
});

describe("time until a restart", () => {
  it("counts down in words", () => {
    expect(untilText(1030, 1000)).toBe("in less than a minute");
    expect(untilText(1000 + 25 * 60, 1000)).toBe("in 25 min");
    expect(untilText(1000 + 3 * 3600 + 600, 1000)).toBe("in 3 h 10 min");
    expect(untilText(1000 + 3 * 86400, 1000)).toBe("in 3 days");
  });
});
