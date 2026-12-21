// Any colour as the accent: nudged until text in it is readable on every panel of
// the theme (4.5:1) and the button's own text is readable on it. Pure; tested.

export interface DerivedAccent { amber: string; text: string; ink: string; soft: string }

const PANELS = { dark: ["#161c28", "#1a2130", "#1d2534", "#242e40"], light: ["#e8ecf2", "#f3f5f8", "#ffffff", "#edf0f5"] };

const rgb = (h: string) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
const hex = (c: number[]) => `#${c.map((x) => Math.round(Math.min(255, Math.max(0, x))).toString(16).padStart(2, "0")).join("")}`;
function luminance(h: string) {
  const [r, g, b] = rgb(h).map((x) => x / 255).map((x) => (x <= 0.03928 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
export function contrast(a: string, b: string) {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}
/** Mix towards white (t>0) or black (t<0). */
function shade(h: string, t: number) {
  const target = t > 0 ? 255 : 0;
  return hex(rgb(h).map((x) => x + (target - x) * Math.abs(t)));
}
/** The accent as it looks when it is see-through over a panel. */
function over(c: string, alpha: number, under: string) {
  const u = rgb(under);
  return hex(rgb(c).map((x, i) => x * alpha + u[i] * (1 - alpha)));
}

export const validColour = (v: unknown): v is string => typeof v === "string" && /^#[0-9a-f]{6}$/i.test(v);

export function deriveAccent(colour: string, theme: "dark" | "light"): DerivedAccent {
  const panels = PANELS[theme];
  const toward = theme === "dark" ? 1 : -1; // dark theme: lighter text, light theme: darker
  const readable = (c: string) => panels.every((p) => contrast(c, over(c, 0.12, p)) >= 4.5 && contrast(c, p) >= 4.5);
  let text = colour.toLowerCase();
  for (let i = 1; i <= 40 && !readable(text); i++) text = shade(colour, toward * i * 0.025);
  // The button colour keeps the pick's own look; it only has to stand out from the panel.
  let amber = colour.toLowerCase();
  const standsOut = (c: string) => contrast(c, panels[1]) >= 2;
  for (let i = 1; i <= 40 && !standsOut(amber); i++) amber = shade(colour, toward * i * 0.025);
  const ink = contrast("#000000", amber) >= contrast("#ffffff", amber) ? "#0a0d13" : "#ffffff";
  const ink2 = contrast(ink, amber) >= 4.5 ? ink : contrast("#000000", amber) >= contrast("#ffffff", amber) ? "#000000" : "#ffffff";
  return { amber, text, ink: ink2, soft: `${amber}${theme === "dark" ? "1f" : "24"}` };
}
