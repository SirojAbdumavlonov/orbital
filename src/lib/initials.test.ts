import { describe, expect, it } from "vitest";
import { initials, tileColour } from "./initials";

describe("server tiles", () => {
  it("takes two letters from a name", () => {
    expect(initials("prod-web-01")).toBe("PW");
    expect(initials("db primary")).toBe("DP");
    expect(initials("staging")).toBe("ST");
    expect(initials("media (R2)")).toBe("MR");
    expect(initials("x")).toBe("X");
    expect(initials("  ")).toBe("?");
  });
  it("keeps the label colour, else one that doesn't change", () => {
    expect(tileColour("web", "#ff0000")).toBe("#ff0000");
    expect(tileColour("web", "red; }")).toMatch(/^var\(--log-[1-6]\)$/);
    expect(tileColour("web", null)).toBe(tileColour("web"));
  });
});
