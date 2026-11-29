import { autoUpdate, computePosition, flip, offset, shift } from "@floating-ui/dom";
import { useEffect, useRef } from "react";

/** How long the pointer rests on something before its tip shows. */
export const DELAY_MS = 450;
/** Moving to a neighbour within this time shows its tip at once (like a toolbar). */
export const GRACE_MS = 400;

/** Places whose own UI owns the pointer: native titles are left alone there. */
const SKIP = ".xterm, .monaco-editor, [data-no-tip]";

/** The element whose `title` should show for `target`, if any. */
export function tipTarget(target: EventTarget | null): HTMLElement | null {
  const el = (target as Element | null)?.closest?.<HTMLElement>("[title], [data-tip]") ?? null;
  if (!el || el.closest(SKIP)) return null;
  const text = el.getAttribute("title") ?? el.dataset.tip ?? "";
  return text.trim() ? el : null;
}

/** Whether to wait before showing: not when another tip closed a moment ago. */
export function waitFor(lastHiddenAt: number, now: number): number {
  return now - lastHiddenAt < GRACE_MS ? 0 : DELAY_MS;
}

/**
 * Every `title` in the app becomes a styled tooltip that appears quickly,
 * sits beside what it explains and never covers the pointer, instead of the
 * system's late, plain one. Views keep writing `title=""`; while a tip shows,
 * the attribute moves to `data-tip` so the system's own doesn't appear too.
 */
export function Tooltips() {
  const tip = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const box = tip.current!;
    let current: HTMLElement | null = null;
    let timer = 0;
    let stop: (() => void) | null = null;
    let hiddenAt = 0;

    const restore = (el: HTMLElement) => {
      // React may have set a new title meanwhile; that one wins.
      if (!el.hasAttribute("title") && el.dataset.tip != null) el.setAttribute("title", el.dataset.tip);
      delete el.dataset.tip;
    };
    const hide = () => {
      clearTimeout(timer);
      if (current) restore(current);
      current = null;
      stop?.();
      stop = null;
      if (box.classList.contains("on")) hiddenAt = performance.now();
      box.classList.remove("on");
    };
    const show = (el: HTMLElement) => {
      const text = el.getAttribute("title") ?? el.dataset.tip ?? "";
      el.dataset.tip = text;
      el.removeAttribute("title");
      box.textContent = text;
      stop = autoUpdate(el, box, () => {
        void computePosition(el, box, { placement: "top", strategy: "fixed", middleware: [offset(6), flip({ fallbackPlacements: ["bottom", "right", "left"] }), shift({ padding: 8 })] }).then(({ x, y, placement }) => {
          box.style.transform = `translate(${Math.round(x)}px, ${Math.round(y)}px)`;
          box.dataset.side = placement.split("-")[0];
        });
      });
      box.classList.add("on");
    };
    const over = (e: PointerEvent) => {
      if (e.pointerType === "touch") return;
      const el = tipTarget(e.target);
      if (el === current) return;
      hide();
      if (!el) return;
      // The native tip must not start its own timer meanwhile.
      el.dataset.tip = el.getAttribute("title") ?? el.dataset.tip ?? "";
      el.removeAttribute("title");
      current = el;
      timer = window.setTimeout(() => current === el && el.isConnected && show(el), waitFor(hiddenAt, performance.now()));
    };
    const out = (e: PointerEvent) => {
      if (current && !current.contains(e.relatedTarget as Node | null)) hide();
    };
    const focus = (e: FocusEvent) => {
      const el = tipTarget(e.target);
      if (!el || !(e.target as Element).matches(":focus-visible")) return;
      hide();
      current = el;
      show(el);
    };
    document.addEventListener("pointerover", over);
    document.addEventListener("pointerout", out);
    document.addEventListener("pointerdown", hide, true);
    document.addEventListener("keydown", hide, true);
    document.addEventListener("wheel", hide, { passive: true, capture: true });
    document.addEventListener("focusin", focus);
    document.addEventListener("focusout", hide);
    window.addEventListener("blur", hide);
    return () => {
      hide();
      document.removeEventListener("pointerover", over);
      document.removeEventListener("pointerout", out);
      document.removeEventListener("pointerdown", hide, true);
      document.removeEventListener("keydown", hide, true);
      document.removeEventListener("wheel", hide, true);
      document.removeEventListener("focusin", focus);
      document.removeEventListener("focusout", hide);
      window.removeEventListener("blur", hide);
    };
  }, []);
  return <div ref={tip} className="tooltip" role="tooltip" aria-hidden="true" />;
}
