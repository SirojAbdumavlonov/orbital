import { create } from "zustand";
import type { Layout } from "./termLayout";

// Terminal layouts you can save and open again on any server: the arrangement
// (which terminal sits where, how big), each terminal's folder and whether it
// runs as root, and a command to type when it opens ("tail -f …"). Kept on this
// computer (localStorage `orbital.termLayouts`). The tree functions are pure and tested.

export interface Slot { title: string; cwd: string | null; root: boolean; /** Typed into the shell once it is open; empty for none. */ run: string }
export type Tree = { k: "pane"; slot: number } | { k: "split"; dir: "row" | "column"; ratio: number; a: Tree; b: Tree };
export interface SavedLayout { id: string; name: string; slots: Slot[]; tree: Tree }

export const MAX_RUN = 300;
export const MAX_NAME = 40;
export const MAX_LAYOUTS = 30;

/** A start command is one line of what you would type; control characters and line breaks are dropped. */
export function cleanRun(s: string): string {
  // eslint-disable-next-line no-control-regex
  return s.replace(/[\u0000-\u001f\u007f]/g, " ").trim().slice(0, MAX_RUN);
}

export function cleanName(s: string): string {
  // eslint-disable-next-line no-control-regex
  return s.replace(/[\u0000-\u001f\u007f]/g, " ").trim().slice(0, MAX_NAME);
}

interface TabInfo { key: string; title: string; cwd: string | null; root: boolean }

/** The layout on screen as something that can be saved: terminals become numbered slots. Null when there is no layout (one terminal). */
export function capture(layout: Layout | null, terminals: TabInfo[], runs: Record<string, string> = {}): { slots: Slot[]; tree: Tree } | null {
  if (!layout) return null;
  const slots: Slot[] = [];
  const walk = (l: Layout): Tree => {
    if (l.k === "pane") {
      const t = terminals.find((x) => x.key === l.key);
      slots.push({ title: t?.title ?? "shell", cwd: t?.cwd ?? null, root: !!t?.root, run: cleanRun(runs[l.key] ?? "") });
      return { k: "pane", slot: slots.length - 1 };
    }
    return { k: "split", dir: l.dir, ratio: l.ratio, a: walk(l.a), b: walk(l.b) };
  };
  const tree = walk(layout);
  return { slots, tree };
}

/** The live layout for a saved one, once its terminals are open: `keys[i]` is the terminal opened for slot i. */
export function instantiate(tree: Tree, keys: string[]): Layout {
  if (tree.k === "pane") return { k: "pane", key: keys[tree.slot] };
  return { k: "split", dir: tree.dir, ratio: tree.ratio, a: instantiate(tree.a, keys), b: instantiate(tree.b, keys) };
}

/** Reads what localStorage held, keeping only well-formed layouts (a damaged file never breaks the terminal). */
export function parseSaved(raw: unknown): SavedLayout[] {
  if (!Array.isArray(raw)) return [];
  const okTree = (t: unknown, n: number, depth = 0): t is Tree => {
    if (!t || typeof t !== "object" || depth > 8) return false;
    const x = t as Record<string, unknown>;
    if (x.k === "pane") return Number.isInteger(x.slot) && (x.slot as number) >= 0 && (x.slot as number) < n;
    return x.k === "split" && (x.dir === "row" || x.dir === "column") && typeof x.ratio === "number" && x.ratio > 0 && x.ratio < 1 && okTree(x.a, n, depth + 1) && okTree(x.b, n, depth + 1);
  };
  const out: SavedLayout[] = [];
  for (const r of raw) {
    const x = r as Record<string, unknown>;
    if (!x || typeof x.id !== "string" || typeof x.name !== "string" || !Array.isArray(x.slots) || x.slots.length < 2 || x.slots.length > 16) continue;
    const slots: Slot[] = [];
    for (const s of x.slots as Record<string, unknown>[]) {
      if (!s || typeof s.title !== "string") break;
      slots.push({ title: s.title.slice(0, 60), cwd: typeof s.cwd === "string" ? s.cwd : null, root: s.root === true, run: typeof s.run === "string" ? cleanRun(s.run) : "" });
    }
    if (slots.length === x.slots.length && okTree(x.tree, slots.length)) out.push({ id: x.id, name: cleanName(x.name) || "Layout", slots, tree: x.tree });
  }
  return out.slice(0, MAX_LAYOUTS);
}

const KEY = "orbital.termLayouts";

function load(): SavedLayout[] {
  try { return parseSaved(JSON.parse(localStorage.getItem(KEY) ?? "[]")); } catch { return []; }
}

interface State { list: SavedLayout[]; save(name: string, c: { slots: Slot[]; tree: Tree }): void; remove(id: string): void }

export const useSavedLayouts = create<State>((set, get) => ({
  list: load(),
  save(name, c) {
    const n = cleanName(name) || "Layout";
    // The same name replaces the older one.
    const list = [...get().list.filter((l) => l.name !== n), { id: `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`, name: n, ...c }].slice(-MAX_LAYOUTS);
    localStorage.setItem(KEY, JSON.stringify(list));
    set({ list });
  },
  remove(id) {
    const list = get().list.filter((l) => l.id !== id);
    localStorage.setItem(KEY, JSON.stringify(list));
    set({ list });
  },
}));
