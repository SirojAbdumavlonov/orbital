import { describe, expect, it } from "vitest";
import { contrast, deriveAccent, validColour } from "./accentColour";
import { palette256 } from "./palette";

describe("custom accent", () => {
  it("is readable as text and under button text, whatever colour is picked", () => {
    for (const theme of ["dark", "light"] as const) {
      const panels = theme === "dark" ? ["#161c28", "#1a2130", "#1d2534", "#242e40"] : ["#e8ecf2", "#f3f5f8", "#ffffff", "#edf0f5"];
      for (const c of palette256()) {
        const a = deriveAccent(c, theme);
        for (const p of panels) expect(contrast(a.text, p), `${c} text on ${p} (${theme})`).toBeGreaterThanOrEqual(4.5);
        expect(contrast(a.ink, a.amber), `${c} button (${theme})`).toBeGreaterThanOrEqual(4.5);
      }
    }
  });
  it("keeps a colour that is already fine", () => {
    expect(deriveAccent("#6ea8ff", "dark").amber).toBe("#6ea8ff");
  });
  it("checks the hex form", () => {
    expect(validColour("#a1b2c3")).toBe(true);
    expect(validColour("red")).toBe(false);
    expect(validColour("#fff")).toBe(false);
  });
});
