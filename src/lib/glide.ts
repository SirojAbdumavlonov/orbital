import { useEffect } from "react";

/** Containers whose selected child gets a sliding indicator, and how to find it. */
const GROUPS: [container: string, selected: string][] = [
  [".segmented", ":scope > button.on"],
  [".tab-scroll", ":scope > .tab.on"],
];

/**
 * Where a container's indicator goes: the selected child's offset and width,
 * or null when nothing is selected (or the child isn't laid out: hidden).
 */
export function glideBox(child: { offsetLeft: number; offsetWidth: number } | null): { x: number; w: number } | null {
  if (!child || child.offsetWidth === 0) return null;
  return { x: child.offsetLeft, w: child.offsetWidth };
}

function place(el: HTMLElement, selected: string) {
  const box = glideBox(el.querySelector<HTMLElement>(selected));
  if (!box) {
    el.classList.remove("glide-on");
    return;
  }
  const x = `${box.x}px`;
  const w = `${box.w}px`;
  if (el.style.getPropertyValue("--glide-x") === x && el.style.getPropertyValue("--glide-w") === w && el.classList.contains("glide-on")) return;
  el.style.setProperty("--glide-x", x);
  el.style.setProperty("--glide-w", w);
  el.classList.add("glide", "glide-on");
  // The first placement jumps; later ones slide.
  if (!el.classList.contains("glide-ready")) requestAnimationFrame(() => el.classList.add("glide-ready"));
}

/**
 * One observer for the whole app: every segmented control and tab strip gets
 * an indicator that slides to the selected item, without the views changing
 * their markup (they keep marking the selected button `.on`).
 */
export function useGlide() {
  useEffect(() => {
    let frame = 0;
    const sizes = new ResizeObserver(() => schedule());
    const watched = new WeakSet<Element>();
    const run = () => {
      for (const [container, selected] of GROUPS) {
        document.querySelectorAll<HTMLElement>(container).forEach((el) => {
          if (!watched.has(el)) {
            watched.add(el);
            sizes.observe(el);
          }
          place(el, selected);
        });
      }
    };
    const schedule = () => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(run);
    };
    const mo = new MutationObserver((records) => {
      // Only class changes and added nodes can move an indicator.
      if (records.some((r) => r.type === "childList" || (r.target as Element).matches?.(".on, .segmented *, .tab-scroll *"))) schedule();
    });
    mo.observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ["class"] });
    window.addEventListener("resize", schedule);
    document.fonts?.ready.then(schedule).catch(() => {});
    run();
    return () => {
      mo.disconnect();
      sizes.disconnect();
      window.removeEventListener("resize", schedule);
      cancelAnimationFrame(frame);
    };
  }, []);
}
