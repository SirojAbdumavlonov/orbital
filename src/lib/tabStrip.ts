import { create } from "zustand";
import { applyOrder, moveWithin } from "./serverOrder";

// A server's tabs: which of them fit in the row (the rest are in its "more"
// menu), and the order they were dragged into. One order for every server, so
// Terminal put first is first everywhere. Pure parts are tested.

const KEY = "orbital.tabOrder";
/** The tabs every server has, in their usual order. */
export const FIXED_TABS = ["files", "monitor", "terminal", "services", "activity"];

/**
 * Indexes of the tabs that don't fit in `room`: from the end, except the
 * selected one, which is always shown. `more` is what the menu's button takes
 * when there is one, `gap` the space between two tabs. Pure; tested.
 */
export function tabsOver(widths: number[], room: number, more: number, gap: number, selected: number): number[] {
  const total = (l: number[]) => l.reduce((n, w) => n + w, 0) + gap * Math.max(0, l.length - 1);
  if (total(widths) <= room) return [];
  const shown = widths.map((_, i) => i);
  while (shown.length > 1 && total(shown.map((i) => widths[i])) > room - more) {
    const last = shown[shown.length - 1];
    shown.splice(last === selected ? shown.length - 2 : shown.length - 1, 1);
  }
  return widths.map((_, i) => i).filter((i) => !shown.includes(i));
}

/** `shown` as it now stands, with the tabs only other servers have (`old`) kept after the one they followed. Pure; tested. */
export function mergeOrder(old: string[], shown: string[]): string[] {
  const out = [...shown];
  old.forEach((id, i) => {
    if (out.includes(id)) return;
    const before = old.slice(0, i).reverse().find((x) => out.includes(x));
    out.splice(before ? out.indexOf(before) + 1 : 0, 0, id);
  });
  return out;
}

/** A server's tabs in the saved order. Pure; tested. */
export const orderTabs = (tabs: string[], order: string[]) => applyOrder(tabs.map((id) => ({ id })), order).map((t) => t.id);

export function readOrder(raw: string | null): string[] {
  try {
    const v = JSON.parse(raw ?? "[]");
    return Array.isArray(v) ? v.filter((x) => typeof x === "string") : [];
  } catch { return []; }
}

interface State {
  order: string[];
  /** Put `tab` next to `over` among `shown`, the tabs as listed now. */
  move: (shown: string[], tab: string, over: string, after: boolean) => void;
  reset: () => void;
}

const load = () => { try { return readOrder(localStorage.getItem(KEY)); } catch { return []; } };

export const useTabOrder = create<State>((set, get) => ({
  order: load(),
  move: (shown, tab, over, after) => {
    const next = moveWithin(shown, tab, over, after);
    if (next === shown || next.every((id, i) => id === shown[i])) return;
    const order = mergeOrder(get().order.length ? get().order : FIXED_TABS, next);
    set({ order });
    try { localStorage.setItem(KEY, JSON.stringify(order)); } catch { /* private mode */ }
  },
  reset: () => {
    set({ order: [] });
    try { localStorage.removeItem(KEY); } catch { /* private mode */ }
  },
}));
