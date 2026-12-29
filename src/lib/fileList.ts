import type { FileEntry } from "./api";

// The file list's own rules: order, picking several, and which rows to draw. Pure; tested.

export type SortKey = "name" | "size" | "date";

const names = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });

/** Folders first, whatever the order; equal ones by name. `sizes`: measured folders, by path. */
export function sortFiles(list: FileEntry[], key: SortKey, desc: boolean, sizes?: Map<string, number>): FileEntry[] {
  const by = (e: FileEntry) => (key === "date" ? e.mtime ?? 0 : e.kind === "dir" ? sizes?.get(e.path) ?? -1 : e.size);
  const dir = desc ? -1 : 1;
  return [...list].sort((a, b) => {
    const folder = Number(b.kind === "dir") - Number(a.kind === "dir");
    if (folder) return folder;
    if (key === "name") return dir * names.compare(a.name, b.name);
    return dir * (by(a) - by(b)) || names.compare(a.name, b.name);
  });
}

/** Clicking a column: the first click puts what is usually looked for on top, the next one turns it around. */
export const nextSort = (cur: { key: SortKey; desc: boolean }, key: SortKey) => ({ key, desc: cur.key === key ? !cur.desc : key !== "name" });

/** What a click picks. With Shift everything from `anchor`, with ⌘ (Ctrl) one more or one less. */
export function pickOnClick(order: string[], picked: string[], anchor: string | null, path: string, keys: { add: boolean; range: boolean }): string[] {
  if (keys.range && anchor !== null && order.includes(anchor)) {
    const [a, b] = [order.indexOf(anchor), order.indexOf(path)].sort((x, y) => x - y);
    return order.slice(a, b + 1);
  }
  if (keys.add) return picked.includes(path) ? picked.filter((p) => p !== path) : [...picked, path];
  return [path];
}

/** The row an arrow key goes to; the first or last one when nothing is picked. */
export function stepTo(order: string[], from: string | null, by: 1 | -1): string | null {
  if (!order.length) return null;
  const i = from === null ? -1 : order.indexOf(from);
  if (i < 0) return by > 0 ? order[0] : order[order.length - 1];
  return order[Math.min(order.length - 1, Math.max(0, i + by))];
}

/** The first row whose name starts with what was typed, looking on from the picked one. */
export function typedMatch(list: Pick<FileEntry, "name" | "path">[], from: string | null, typed: string): string | null {
  const t = typed.toLowerCase();
  if (!t) return null;
  const at = Math.max(0, list.findIndex((e) => e.path === from));
  // One letter again goes to the next name with it; more letters may still be this one.
  const start = typed.length === 1 && from !== null ? at + 1 : at;
  for (let i = 0; i < list.length; i++) {
    const e = list[(start + i) % list.length];
    if (e.name.toLowerCase().startsWith(t)) return e.path;
  }
  return null;
}

/** Below this every row is drawn: find-in-page and screen readers then have all of them. */
const DRAW_ALL = 300;
const SPARE = 12;

/** Which rows of a long list to draw: those in view and a few around them. */
export function rowsInView(count: number, rowHeight: number, scrollTop: number, height: number): { from: number; to: number } {
  if (count <= DRAW_ALL || rowHeight <= 0) return { from: 0, to: count };
  const from = Math.max(0, Math.min(count - 1, Math.floor(scrollTop / rowHeight)) - SPARE);
  return { from, to: Math.min(count, Math.ceil((scrollTop + (height || 800)) / rowHeight) + SPARE) };
}

/** Folders seen lately, so going back shows them at once while they load again. */
export class FolderCache {
  private kept = new Map<string, FileEntry[]>();
  constructor(private most = 60) {}
  get(sid: string, path: string) { return this.kept.get(`${sid}\n${path}`); }
  set(sid: string, path: string, list: FileEntry[]) {
    const k = `${sid}\n${path}`;
    this.kept.delete(k);
    this.kept.set(k, list);
    if (this.kept.size > this.most) this.kept.delete(this.kept.keys().next().value!);
  }
}
