import { describe, expect, it } from "vitest";
import { APP_TERM_BG, TERM_THEME_NAMES, termColors } from "./termThemes";

const luminance = (hex: string) => {
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255).map((c) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
const contrast = (a: string, b: string) => {
  const [x, y] = [luminance(a), luminance(b)].sort((m, n) => n - m);
  return (x + 0.05) / (y + 0.05);
};

describe("terminal themes", () => {
  it("keeps ordinary text readable in every theme and text colour", () => {
    for (const name of TERM_THEME_NAMES)
      for (const app of ["light", "dark"] as const)
        for (const text of ["theme", "white", "green", "amber", "blue"] as const) {
          for (const bg of [undefined, ...Object.values(APP_TERM_BG)]) {
            const c = termColors(name, app, text, bg);
            expect(contrast(c.foreground, c.background), `${name} ${app} ${text} ${bg}`).toBeGreaterThanOrEqual(4.5);
          }
        }
  });

  it("takes the app's background only while the app is dark", () => {
    expect(termColors("bilibili", "dark", "theme", APP_TERM_BG.midnight).background).toBe("#05070b");
    expect(termColors("bilibili", "light", "theme", APP_TERM_BG.midnight).background).toBe("#000000");
  });
});
