import { PointerEvent as ReactPointerEvent, useRef, useState } from "react";

// Tabs (and servers in the sidebar) tear off like a browser's: drag one away
// from where it sits and let go, and it opens in a window of its own there.
// A short drag is still a click; dragging along the row does nothing.

export interface Point { x: number; y: number }
export interface Box { left: number; top: number; right: number; bottom: number }

/** Movement before a press counts as a drag rather than a click. */
export const DRAG_START = 6;
/** How far from the row it must be dropped to tear off. */
export const TEAR_DISTANCE = 56;

export type DragState = "none" | "drag" | "tear";

/**
 * What a drag that started at `start` and is now at `now` means, for an item
 * whose row is `row`, in a window `view` wide/high. Out of the window always
 * tears off; inside it, far enough from the row (above/below for a tab row,
 * beside it for the sidebar's list).
 */
export function dragState(start: Point, now: Point, row: Box, view: { width: number; height: number }, axis: "y" | "x" = "y"): DragState {
  if (Math.hypot(now.x - start.x, now.y - start.y) < DRAG_START) return "none";
  if (now.x < 0 || now.y < 0 || now.x > view.width || now.y > view.height) return "tear";
  const away = axis === "y" ? Math.max(row.top - now.y, now.y - row.bottom) : Math.max(row.left - now.x, now.x - row.right);
  return away >= TEAR_DISTANCE ? "tear" : "drag";
}

/** Where a dragged item would land next to `target`: after it once the pointer is past its middle (sideways in a grid of tiles, downwards in a list). Pure; tested. */
export function dropSide(target: Box, at: Point, dir: "x" | "y"): boolean {
  return dir === "x" ? at.x > (target.left + target.right) / 2 : at.y > (target.top + target.bottom) / 2;
}

export interface Drop { id: string; after: boolean }

export interface TearOff {
  /** Spread on the draggable element. */
  handlers: {
    onPointerDown: (e: ReactPointerEvent<HTMLElement>) => void;
    onPointerMove: (e: ReactPointerEvent<HTMLElement>) => void;
    onPointerUp: (e: ReactPointerEvent<HTMLElement>) => void;
    onPointerCancel: () => void;
    onClickCapture: (e: React.MouseEvent) => void;
  };
  /** The item being dragged and where the pointer is, for the floating ghost. */
  ghost: { id: string; at: Point; tear: boolean; over: Drop | null } | null;
}

/**
 * Pointer handling for tear-off. `onTear(id, screenPoint)` runs on release far
 * enough away. The element needs `data-tear-id` (which item) and sits inside
 * `rowSelector`'s element (the row it is measured against).
 */
export function useTearOff(
  rowSelector: string,
  onTear: ((id: string, at: Point) => void) | null,
  axis: "y" | "x" = "y",
  /** Dragging onto another item with the same `data-order-group` moves it there (`onTear` null: no tearing at all). */
  onReorder?: (id: string, over: string, after: boolean) => void,
): TearOff {
  const drag = useRef<{ id: string; start: Point; row: Box; el: HTMLElement; pointer: number; moved: boolean; over: Drop | null } | null>(null);
  const suppressClick = useRef(false);
  const [ghost, setGhost] = useState<TearOff["ghost"]>(null);
  const state = (e: { clientX: number; clientY: number }) => {
    const d = drag.current!;
    const s = dragState(d.start, { x: e.clientX, y: e.clientY }, d.row, { width: window.innerWidth, height: window.innerHeight }, axis);
    return s === "tear" && !onTear ? "drag" : s;
  };
  /** The item under the pointer that this one may be placed next to. */
  const dropAt = (d: NonNullable<typeof drag.current>, e: { clientX: number; clientY: number }): Drop | null => {
    const group = d.el.dataset.orderGroup;
    if (!onReorder || !group) return null;
    // A group's heading takes the item in.
    const into = document.elementFromPoint(e.clientX, e.clientY)?.closest<HTMLElement>("[data-drop-group]");
    if (into && `in:${into.dataset.dropGroup}` !== group) return { id: `group:${into.dataset.dropGroup}`, after: false };
    const t = document.elementFromPoint(e.clientX, e.clientY)?.closest<HTMLElement>("[data-order-group]");
    if (!t || t.dataset.orderGroup !== group || !t.dataset.tearId || t.dataset.tearId === d.id) return null;
    return { id: t.dataset.tearId, after: dropSide(t.getBoundingClientRect(), { x: e.clientX, y: e.clientY }, t.dataset.orderDir === "x" ? "x" : "y") };
  };
  const end = () => {
    const d = drag.current;
    if (d) try { d.el.releasePointerCapture(d.pointer); } catch { /* gone */ }
    drag.current = null;
    setGhost(null);
  };
  return {
    ghost,
    handlers: {
      onPointerDown: (e) => {
        if (e.button !== 0) return;
        suppressClick.current = false;
        const el = e.currentTarget;
        const id = el.dataset.tearId;
        const row = (el.closest(rowSelector) ?? el).getBoundingClientRect();
        if (!id) return;
        drag.current = { id, start: { x: e.clientX, y: e.clientY }, row, el, pointer: e.pointerId, moved: false, over: null };
      },
      onPointerMove: (e) => {
        const d = drag.current;
        if (!d) return;
        const s = state(e);
        if (s === "none" && !d.moved) return;
        if (!d.moved) {
          d.moved = true;
          // Keep getting the pointer when it leaves the window.
          try { d.el.setPointerCapture(d.pointer); } catch { /* not supported */ }
        }
        d.over = s === "tear" ? null : dropAt(d, e);
        setGhost({ id: d.id, at: { x: e.clientX, y: e.clientY }, tear: s === "tear", over: d.over });
      },
      onPointerUp: (e) => {
        const d = drag.current;
        if (!d) return;
        if (d.moved) {
          // The click that follows this release (if any) isn't a click on the tab.
          suppressClick.current = true;
          setTimeout(() => { suppressClick.current = false; }, 0);
          if (state(e) === "tear") onTear?.(d.id, { x: e.screenX, y: e.screenY });
          else if (d.over) onReorder?.(d.id, d.over.id, d.over.after);
        }
        end();
      },
      onPointerCancel: end,
      onClickCapture: (e) => {
        if (suppressClick.current) {
          suppressClick.current = false;
          e.stopPropagation();
          e.preventDefault();
        }
      },
    },
  };
}
