import { create } from "zustand";

/** Your own order of servers (sidebar and Home's groups), kept on this computer. Ids not in it follow, in the order given. */
const KEY = "orbital.serverOrder";

/** `list` in the saved `order`; servers not in it keep their place after the ordered ones. Pure; tested. */
export function applyOrder<T extends { id: string }>(list: T[], order: string[]): T[] {
  if (!order.length) return list;
  const at = new Map(order.map((id, i) => [id, i]));
  return [...list].sort((a, b) => (at.get(a.id) ?? Infinity) - (at.get(b.id) ?? Infinity) || 0);
}

/** `ids` with `drag` taken out and put before `over` (or after it). Unknown ids leave it as it was. Pure; tested. */
export function moveWithin(ids: string[], drag: string, over: string, after: boolean): string[] {
  if (drag === over || !ids.includes(drag) || !ids.includes(over)) return ids;
  const rest = ids.filter((id) => id !== drag);
  rest.splice(rest.indexOf(over) + (after ? 1 : 0), 0, drag);
  return rest;
}

function load(): string[] {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? "[]");
    return Array.isArray(v) ? v.filter((x) => typeof x === "string") : [];
  } catch { return []; }
}

interface State {
  order: string[];
  /** Move `drag` next to `over` among `shown` (the servers of one group, as listed now). */
  move: (shown: string[], drag: string, over: string, after: boolean) => void;
}

export const useServerOrder = create<State>((set, get) => ({
  order: load(),
  move: (shown, drag, over, after) => {
    const next = moveWithin(shown, drag, over, after);
    if (next === shown || next.every((id, i) => id === shown[i])) return;
    // Other groups keep their own places; this group's servers go last, in the new order.
    const order = [...get().order.filter((id) => !shown.includes(id)), ...next];
    set({ order });
    try { localStorage.setItem(KEY, JSON.stringify(order)); } catch { /* private mode */ }
  },
}));
