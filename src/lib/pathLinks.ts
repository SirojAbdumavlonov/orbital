// Paths in a terminal that a ⌘-click (Ctrl) opens in Files. Pure; tested.

export interface PathHit { /** Where it starts and ends in the line (end is after the last character). */ start: number; end: number; path: string; line: number | null }

// After a space, a quote, a bracket, = or : (so not inside a web address or a word).
const PATH = /(?<=^|[\s"'`([{<=,]|[A-Za-z]:(?=~?\/[\w.]))(~?\/[^\s"'`()[\]{}<>|;,:*?!$\\]+)(?::(\d{1,7}))?/g;

export function pathsIn(text: string, home: string): PathHit[] {
  const out: PathHit[] = [];
  for (const m of text.matchAll(PATH)) {
    // A sentence's full stop isn't part of the name.
    const raw = m[2] ? m[1] : m[1].replace(/\.+$/, "");
    if (raw.startsWith("//") || raw.replace(/[~/.]/g, "") === "" || /^\/(dev|proc|sys)(\/|$)/.test(raw)) continue;
    const start = m.index + m[0].indexOf(m[1]);
    const path = raw.startsWith("~") ? home.replace(/\/+$/, "") + raw.slice(1) : raw;
    out.push({ start, end: start + raw.length + (m[2] ? m[2].length + 1 : 0), path: path.replace(/(.)\/+$/, "$1"), line: m[2] ? Number(m[2]) : null });
  }
  return out;
}
