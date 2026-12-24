import { Check, LucideIcon } from "lucide-react";
import { MouseEvent as ReactMouseEvent, useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { create } from "zustand";

// A menu, one for the whole window: `openContextMenu(e, items)` from an
// element's onContextMenu, or `openMenuFrom(button, items)` under a button.
// Escape, a click elsewhere, scrolling or resizing closes it.

export interface MenuItem {
  label: string;
  icon?: LucideIcon;
  danger?: boolean;
  /** Ticked: the page shown now, a card that is on. */
  on?: boolean;
  run: () => void;
}
export type MenuEntry = MenuItem | "separator";

interface MenuState {
  /** Where it opens; `up` is the bottom edge it gets when there is no room below. */
  at: { x: number; y: number; up?: number } | null;
  items: MenuEntry[];
  /** The button it belongs to, which also closes it. */
  from: Element | null;
}
const useMenu = create<MenuState>(() => ({ at: null, items: [], from: null }));

export function openContextMenu(e: ReactMouseEvent, items: MenuEntry[]) {
  e.preventDefault();
  e.stopPropagation();
  if (items.length) useMenu.setState({ at: { x: e.clientX, y: e.clientY }, items, from: null });
}

const close = () => useMenu.setState({ at: null, items: [], from: null });

/** Opens the menu under `button` (above it near the bottom of the window), or closes it when it is that button's already. */
export function openMenuFrom(button: Element, items: MenuEntry[]) {
  if (useMenu.getState().from === button) return close();
  const r = button.getBoundingClientRect();
  if (items.length) useMenu.setState({ at: { x: r.left, y: r.bottom + 4, up: r.top - 4 }, items, from: button });
}

/** Whether the open menu is this button's, for `aria-expanded`. */
export const useMenuOpen = (button: { current: Element | null }) => useMenu((m) => m.from !== null && m.from === button.current);

export function ContextMenuHost() {
  const { at, items, from } = useMenu();
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<{ x: number; y: number } | null>(null);
  // Keep it on screen: open up or left when there isn't room.
  useLayoutEffect(() => {
    if (!at || !ref.current) return setPos(null);
    // Not getBoundingClientRect: it opens slightly scaled down.
    const r = { width: ref.current.offsetWidth, height: ref.current.offsetHeight };
    setPos({ x: Math.max(4, Math.min(at.x, window.innerWidth - r.width - 4)), y: Math.max(4, at.y + r.height > window.innerHeight - 4 ? (at.up ?? at.y) - r.height : at.y) });
    ref.current.querySelector<HTMLButtonElement>("button")?.focus();
  }, [at, items]);
  useEffect(() => {
    if (!at) return;
    const down = (e: Event) => { if (!ref.current?.contains(e.target as Node) && !from?.contains(e.target as Node)) close(); };
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        close();
        if (from instanceof HTMLElement) from.focus();
        return;
      }
      if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
      e.preventDefault();
      const all = [...(ref.current?.querySelectorAll<HTMLButtonElement>("button") ?? [])];
      const i = all.indexOf(document.activeElement as HTMLButtonElement);
      all[(i + (e.key === "ArrowDown" ? 1 : all.length - 1)) % all.length]?.focus();
    };
    window.addEventListener("pointerdown", down, true);
    window.addEventListener("keydown", key, true);
    window.addEventListener("resize", close);
    window.addEventListener("blur", close);
    document.addEventListener("scroll", close, true);
    return () => {
      window.removeEventListener("pointerdown", down, true);
      window.removeEventListener("keydown", key, true);
      window.removeEventListener("resize", close);
      window.removeEventListener("blur", close);
      document.removeEventListener("scroll", close, true);
    };
  }, [at]);
  if (!at) return null;
  return (
    <div ref={ref} className="menu context-menu" role="menu" style={{ left: (pos ?? at).x, top: (pos ?? at).y, visibility: pos ? "visible" : "hidden" }}
      onContextMenu={(e) => e.preventDefault()}>
      {items.map((it, i) => it === "separator" ? <div key={i} className="menu-sep" role="separator" /> : (
        <button key={i} role={it.on === undefined ? "menuitem" : "menuitemcheckbox"} aria-checked={it.on} className={`menu-item ${it.danger ? "danger" : ""}`} onClick={() => { close(); it.run(); }}>
          {it.icon && <it.icon size={14} />} <span>{it.label}</span>
          {it.on && <Check size={13} className="menu-tick" />}
        </button>
      ))}
    </div>
  );
}

/** The dragged tab or server, following the pointer. */
export function TearGhost({ ghost, label }: { ghost: { at: { x: number; y: number }; tear: boolean } | null; label: string }) {
  if (!ghost) return null;
  return createPortal(
    <div className={`tear-ghost ${ghost.tear ? "tear" : ""}`} style={{ left: ghost.at.x, top: ghost.at.y }} aria-hidden>
      {label}
      {ghost.tear && <small>Release to open in a new window</small>}
    </div>,
    document.body,
  );
}
