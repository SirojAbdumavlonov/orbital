import { compiledRules } from "./highlightRules";
import type { IDecoration, IMarker, Terminal } from "@xterm/xterm";

// Colours for what a command prints: errors, warnings, addresses, links and
// times stand out. It only paints the cells (a decoration), never changes the
// text, so copying, search and recordings are untouched. Only finished lines
// are looked at, only in the normal screen (not vim or htop), and only cells
// that have no colour of their own, so a program's own colours win.

export type OutKind = "error" | "warn" | "ok" | "ip" | "url" | "time";
export interface OutColors { error: string; warn: string; ok: string; ip: string; url: string; time: string }

const MONTH = "(?:Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec)";
// In priority order: a match is taken by the first rule that finds it, and later rules can't overlap it.
const RULES: [OutKind, RegExp][] = [
  ["url", /https?:\/\/[^\s<>"')\]]+/g],
  ["time", new RegExp(`\\b\\d{4}-\\d{2}-\\d{2}[T ]\\d{2}:\\d{2}:\\d{2}(?:[.,]\\d+)?(?:Z|[+-]\\d{2}:?\\d{2})?|\\b${MONTH}\\s+\\d{1,2}\\s+\\d{2}:\\d{2}:\\d{2}`, "g")],
  ["ip", /\b(?:\d{1,3}\.){3}\d{1,3}(?::\d{1,5})?\b/g],
  ["error", /\b(?:errors?|fail(?:ed|ure|ures)?|fatal|critical|crit|panic|exception|denied|refused|timed out|timeout|unreachable|segfault)\b/gi],
  ["warn", /\b(?:warn(?:ing)?s?|deprecated)\b/gi],
  ["ok", /\b(?:success(?:ful(?:ly)?)?|passed|OK|done|started)\b/g],
];

export interface OutMatch { start: number; length: number; kind: OutKind }

const validIp = (s: string) => s.split(":")[0].split(".").every((n) => Number(n) <= 255);

/** Where the highlighted words are in one line of output. Non-overlapping, in order. Pure; tested. */
export function findMatches(text: string, max = 40, extra: [OutKind, RegExp][] = []): OutMatch[] {
  const taken: OutMatch[] = [];
  const free = (s: number, e: number) => taken.every((m) => e <= m.start || s >= m.start + m.length);
  // The user's own words come first, so they win over the built-in colours.
  for (const [kind, re] of [...extra, ...RULES]) {
    re.lastIndex = 0;
    for (let m = re.exec(text); m && taken.length < max; m = re.exec(text)) {
      if (m[0].length === 0) { re.lastIndex++; continue; }
      if (kind === "ip" && !validIp(m[0])) continue;
      if (free(m.index, m.index + m[0].length)) taken.push({ start: m.index, length: m[0].length, kind });
    }
  }
  return taken.sort((a, b) => a.start - b.start);
}

const MAX_LINES_PER_PASS = 300;
const MAX_DECORATIONS_PER_PASS = 400;

export class OutputHighlighter {
  private scanned = 0;
  private frame = 0;
  private live: IDecoration[] = [];

  constructor(private term: Terminal, private colors: () => OutColors | null) {}

  /** Output arrived: look at the lines it finished, soon. */
  touch() {
    if (this.frame) return;
    this.frame = requestAnimationFrame(() => {
      this.frame = 0;
      this.scan();
    });
  }

  private scan() {
    const b = this.term.buffer.active;
    const now = b.baseY + b.cursorY;
    if (b.type !== "normal") { this.scanned = now; return; }
    const colors = this.colors();
    if (!colors) { this.scanned = now; return; }
    // Lines before the cursor's are finished; the cursor's own may still be typed or redrawn.
    const from = Math.max(this.scanned, now - MAX_LINES_PER_PASS);
    const extra = compiledRules();
    let made = 0;
    for (let y = from; y < now && made < MAX_DECORATIONS_PER_PASS; y++) {
      const line = b.getLine(y);
      if (!line || line.isWrapped) continue;
      // One string for the line, remembering which cell each character sits in (wide characters take two).
      let text = "";
      const cellOf: number[] = [];
      for (let x = 0; x < line.length; x++) {
        const c = line.getCell(x);
        if (!c || c.getWidth() === 0) continue;
        const chars = c.getChars() || " ";
        for (let i = 0; i < chars.length; i++) { text += chars[i]; cellOf.push(x); }
      }
      for (const m of findMatches(text, 40, extra)) {
        const x0 = cellOf[m.start];
        const x1 = cellOf[m.start + m.length - 1];
        if (x0 === undefined || x1 === undefined) continue;
        let plain = true;
        for (let x = x0; x <= x1 && plain; x++) plain = line.getCell(x)?.isFgDefault() ?? false;
        if (!plain) continue;
        const marker: IMarker | undefined = this.term.registerMarker(y - now);
        if (!marker) continue;
        const d = this.term.registerDecoration({ marker, x: x0, width: x1 - x0 + 1, foregroundColor: colors[m.kind] });
        if (d) { this.live.push(d); made++; }
      }
    }
    this.scanned = now;
    if (this.live.length > 4000) this.live = this.live.filter((d) => !d.isDisposed);
  }

  /** The user turned it off (or the terminal closes): take the colours away. */
  clear() {
    for (const d of this.live) d.dispose();
    this.live = [];
  }

  dispose() {
    cancelAnimationFrame(this.frame);
    this.clear();
  }
}
