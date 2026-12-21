// Terminal panes as a tree: a pane, or two halves split side by side or one above the other.
// Dragging a terminal onto the edge of another docks it there; everything here is pure and
// tested, the view only draws what `place` returns.

export type Layout = { k: "pane"; key: string } | { k: "split"; dir: "row" | "column"; ratio: number; a: Layout; b: Layout };
export type Edge = "left" | "right" | "top" | "bottom" | "center";
export interface Rect { x: number; y: number; w: number; h: number }
export interface Divider { path: string; dir: "row" | "column"; x: number; y: number; w: number; h: number; ratio: number; box: Rect }

export const MIN_RATIO = 0.12;

export const pane = (key: string): Layout => ({ k: "pane", key });

export function keysOf(l: Layout | null | undefined): string[] {
  if (!l) return [];
  return l.k === "pane" ? [l.key] : [...keysOf(l.a), ...keysOf(l.b)];
}

/** Takes a pane out; its sibling takes the whole space. Null when nothing is left. */
export function remove(l: Layout | null, key: string): Layout | null {
  if (!l) return null;
  if (l.k === "pane") return l.key === key ? null : l;
  const a = remove(l.a, key);
  const b = remove(l.b, key);
  if (!a) return b;
  if (!b) return a;
  return a === l.a && b === l.b ? l : { ...l, a, b };
}

/** Drops panes whose terminal is gone. A single pane is no layout at all. */
export function prune(l: Layout | null | undefined, keys: string[]): Layout | null {
  let out: Layout | null = l ?? null;
  for (const k of keysOf(l)) if (!keys.includes(k)) out = remove(out, k);
  return out && out.k === "pane" ? null : out;
}

function replace(l: Layout, key: string, f: (p: Layout) => Layout): Layout {
  if (l.k === "pane") return l.key === key ? f(l) : l;
  return { ...l, a: replace(l.a, key, f), b: replace(l.b, key, f) };
}

/**
 * Moves `drag` next to `target` on the given edge (or swaps them for "center").
 * `base` is the current layout, or null when one terminal fills the screen (then `target`
 * is that terminal).
 */
export function dock(base: Layout | null, drag: string, target: string, edge: Edge): Layout | null {
  if (drag === target) return base;
  const start = base ?? pane(target);
  if (edge === "center") {
    if (!keysOf(start).includes(drag)) return replace(start, target, () => pane(drag));
    const swap = (l: Layout): Layout => (l.k === "pane" ? (l.key === drag ? pane(target) : l.key === target ? pane(drag) : l) : { ...l, a: swap(l.a), b: swap(l.b) });
    return swap(start);
  }
  const without = remove(start, drag);
  if (!without || !keysOf(without).includes(target)) return base;
  const dir = edge === "left" || edge === "right" ? "row" : "column";
  const first = edge === "left" || edge === "top";
  return replace(without, target, (p) => ({ k: "split", dir, ratio: 0.5, a: first ? pane(drag) : p, b: first ? p : pane(drag) }));
}

/** Where each pane and each divider is, as fractions of the whole area. */
export function place(l: Layout | null, whole: Rect = { x: 0, y: 0, w: 1, h: 1 }, path = ""): { panes: Map<string, Rect>; dividers: Divider[] } {
  const panes = new Map<string, Rect>();
  const dividers: Divider[] = [];
  const walk = (n: Layout, r: Rect, p: string) => {
    if (n.k === "pane") return void panes.set(n.key, r);
    if (n.dir === "row") {
      const w = r.w * n.ratio;
      walk(n.a, { ...r, w }, p + "a");
      walk(n.b, { x: r.x + w, y: r.y, w: r.w - w, h: r.h }, p + "b");
      dividers.push({ path: p, dir: "row", x: r.x + w, y: r.y, w: 0, h: r.h, ratio: n.ratio, box: r });
    } else {
      const h = r.h * n.ratio;
      walk(n.a, { ...r, h }, p + "a");
      walk(n.b, { x: r.x, y: r.y + h, w: r.w, h: r.h - h }, p + "b");
      dividers.push({ path: p, dir: "column", x: r.x, y: r.y + h, w: r.w, h: 0, ratio: n.ratio, box: r });
    }
  };
  if (l) walk(l, whole, path);
  return { panes, dividers };
}

/** The split at `path` ("" is the root, "a"/"b" go down) gets a new ratio, kept away from the edges. */
export function setRatio(l: Layout, path: string, ratio: number): Layout {
  const r = Math.min(1 - MIN_RATIO, Math.max(MIN_RATIO, ratio));
  if (l.k === "pane") return l;
  if (!path) return { ...l, ratio: r };
  return path[0] === "a" ? { ...l, a: setRatio(l.a, path.slice(1), ratio) } : { ...l, b: setRatio(l.b, path.slice(1), ratio) };
}

/** Which edge of a pane a point (fractions inside the pane, 0–1) is closest to; the middle swaps. */
export function edgeAt(fx: number, fy: number): Edge {
  const m = Math.min(fx, 1 - fx, fy, 1 - fy);
  if (m > 0.28) return "center";
  if (m === fx) return "left";
  if (m === 1 - fx) return "right";
  return m === fy ? "top" : "bottom";
}

/** The rectangle a drop would give the dragged pane, to draw as a preview. */
export function previewRect(r: Rect, edge: Edge): Rect {
  switch (edge) {
    case "left": return { ...r, w: r.w / 2 };
    case "right": return { x: r.x + r.w / 2, y: r.y, w: r.w / 2, h: r.h };
    case "top": return { ...r, h: r.h / 2 };
    case "bottom": return { x: r.x, y: r.y + r.h / 2, w: r.w, h: r.h / 2 };
    default: return r;
  }
}
