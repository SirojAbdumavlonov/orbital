import { freeName } from "./paste";

// Archives in the Files tab. The endings match `kind_of` in fileops.rs.

const ENDINGS = [".tar.gz", ".tar.bz2", ".tar.xz", ".tar.zst", ".tgz", ".tbz2", ".tbz", ".txz", ".tzst", ".tar", ".zip", ".gz"];

const endingOf = (name: string) => ENDINGS.find((e) => name.toLowerCase().endsWith(e) && name.length > e.length) ?? null;

export const isArchive = (name: string) => endingOf(name) !== null;

/** A new folder to unpack `name` into: its name without the ending, free among `taken`. */
export function unpackFolder(name: string, taken: string[]): string {
  const e = endingOf(name);
  return freeName(e ? name.slice(0, -e.length) : `${name} unpacked`, taken, true);
}

/** A free archive name for `name`: "site.tar.gz", then "site copy.tar.gz". */
export function archiveName(name: string, ending: ".tar.gz" | ".zip", taken: string[]): string {
  const used = new Set(taken);
  for (let i = 0; ; i++) {
    const n = `${name}${i === 0 ? "" : i === 1 ? " copy" : ` copy ${i}`}${ending}`;
    if (!used.has(n)) return n;
  }
}

/** Where `text` occurs in `line`, for marking it: [before, match, after]; null when the cut line lost it. */
export function splitMatch(line: string, text: string, matchCase: boolean): [string, string, string] | null {
  const i = matchCase ? line.indexOf(text) : line.toLowerCase().indexOf(text.toLowerCase());
  if (i < 0) return null;
  // Keep the match in view on a long line.
  const from = i > 60 ? i - 40 : 0;
  return [(from ? "…" : "") + line.slice(from, i), line.slice(i, i + text.length), line.slice(i + text.length)];
}

/** Matches by file, in the order they came. */
export function byFile<T extends { path: string }>(matches: T[]): [string, T[]][] {
  const m = new Map<string, T[]>();
  for (const x of matches) {
    const l = m.get(x.path);
    if (l) l.push(x);
    else m.set(x.path, [x]);
  }
  return [...m];
}
