import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

const css = readFileSync("src/styles.css", "utf8") + readFileSync("src/mono.css", "utf8");

// Text must be readable in both themes with every accent: WCAG AA, 4.5:1.

function block(selector) {
  const at = css.indexOf(`${selector} {`);
  if (at < 0) throw new Error(`no ${selector} in the styles`);
  const body = css.slice(at, css.indexOf("}", at));
  return Object.fromEntries([...body.matchAll(/--([\w-]+):\s*(#[0-9a-f]{6}(?:[0-9a-f]{2})?|var\(--[\w-]+\))/gi)].map((m) => [m[1], m[2]]));
}
const value = (t, name) => {
  const v = t[name];
  if (!v) throw new Error(`no --${name}`);
  return v.startsWith("var(") ? value(t, v.slice(6, -1)) : v;
};
const rgb = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
const luminance = (h) => {
  const [r, g, b] = rgb(h).map((x) => x / 255).map((x) => (x <= 0.03928 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
function contrast(a, b) {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}
/** A see-through colour as it looks on a background. */
function over(top, under) {
  const a = parseInt(top.slice(7, 9), 16) / 255;
  const u = rgb(under);
  return `#${rgb(top).map((x, i) => Math.round(x * a + u[i] * (1 - a)).toString(16).padStart(2, "0")).join("")}`;
}

const dark = block(":root");
const light = { ...dark, ...block(':root[data-theme="light"]') };
const PANELS = ["slate-0", "slate-1", "slate-2", "slate-3"];
const BADGES = ["ok", "bad", "warn"].map((k) => [k, /background: (#\w{8})/.exec(css.slice(css.indexOf(`.badge.${k} {`)))[1]]);

describe("text contrast", () => {
  it("measures like WCAG", () => {
    expect(contrast("#000000", "#ffffff")).toBeCloseTo(21, 5);
    expect(contrast("#777777", "#ffffff")).toBeCloseTo(4.48, 2);
    expect(over("#ffffff80", "#000000")).toBe("#808080");
  });
  const looks = ["midnight", "graphite", "nord"].map((n) => [n, { ...dark, ...block(`:root[data-dark="${n}"]:not([data-theme="light"])`) }]);
  const MONO = ':root[data-look="mono"]';
  const mono = { ...dark, ...block(MONO), ...block(`${MONO}[data-accent="amber"]`) };
  const monoLight = { ...light, ...block(MONO), ...block(`${MONO}[data-theme="light"]`), ...block(`${MONO}[data-accent="amber"][data-theme="light"]`) };
  looks.push(["mono", mono], ["mono light", monoLight]);

  for (const [theme, t] of [["dark", dark], ["light", light], ...looks]) {
    it(`${theme}: text, states and log colours on every panel`, () => {
      const low = [];
      const check = (what, fg, bg) => { const c = contrast(fg, bg); if (c < 4.5) low.push(`${what} ${c.toFixed(2)}`); };
      for (const p of PANELS) {
        for (const c of ["ink", "ink-2", "ink-3", "ok", "bad", "warn", "log-error", "log-warn", ...[1, 2, 3, 4, 5, 6].map((n) => `log-${n}`)]) check(`${c} on ${p}`, value(t, c), value(t, p));
      }
      for (const [name, soft] of BADGES) for (const p of ["slate-1", "slate-2"]) check(`${name} badge on ${p}`, value(t, name), over(soft, value(t, p)));
      check("danger button", value(t, "danger-ink"), value(t, "danger-bg"));
      expect(low).toEqual([]);
    });
    for (const accent of ["amber", "blue", "teal", "green", "violet", "rose", "graphite"]) {
      it(`${theme}: the ${accent} accent as text and on buttons`, () => {
        const base = theme.endsWith("light") ? ':root[data-theme="light"]' : ":root";
        const a = accent === "amber" ? t : { ...t, ...block(`${base}[data-accent="${accent}"]`) };
        const text = value(a, "accent-text");
        for (const p of PANELS) {
          expect(contrast(text, value(a, p)), p).toBeGreaterThanOrEqual(4.5);
          expect(contrast(text, over(value(a, "amber-soft"), value(a, p))), `selected on ${p}`).toBeGreaterThanOrEqual(4.5);
        }
        expect(contrast(value(a, "amber-ink"), value(a, "amber")), "button").toBeGreaterThanOrEqual(4.5);
      });
    }
  }
  it("text uses the readable accent, not the button colour", () => {
    expect(css.match(/(?<![-\w])color: var\(--amber\)/g)).toBeNull();
  });
});

describe("terminal backgrounds", () => {
  it("match the app's dark styles", () => {
    const themes = readFileSync("src/lib/termThemes.ts", "utf8");
    const list = themes.match(/APP_TERM_BG = \{([^}]*)\}/)[1];
    for (const [, style, colour] of list.matchAll(/(\w+): "(#\w{6})"/g)) {
      const selector = style === "orbital" ? ":root {" : style === "mono" ? ':root[data-look="mono"] {' : `:root[data-dark="${style}"]`;
      const at = css.indexOf(selector);
      expect(css.slice(at, css.indexOf("}", at)), style).toContain(`--term-bg: ${colour};`);
    }
  });
});
