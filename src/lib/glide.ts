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

/** Which edges of a scrolling strip have more tabs behind them. */
export function hiddenEdges(scrollLeft: number, clientWidth: number, scrollWidth: number): { left: boolean; right: boolean } {
  return { left: scrollLeft > 1, right: scrollLeft + clientWidth < scrollWidth - 1 };
}

function edges(el: HTMLElement) {
  const e = hiddenEdges(el.scrollLeft, el.clientWidth, el.scrollWidth);
  el.classList.toggle("more-left", e.left);
  el.classList.toggle("more-right", e.right);
}

const lastSelected = new WeakMap<HTMLElement, Element | null>();

/** A newly selected tab that is (partly) out of sight scrolls into view. */
function reveal(el: HTMLElement, child: HTMLElement | null) {
  if (!child || lastSelected.get(el) === child) return;
  lastSelected.set(el, child);
  const left = child.offsetLeft;
  const right = left + child.offsetWidth;
  if (left < el.scrollLeft + 24) el.scrollTo({ left: Math.max(0, left - 24), behavior: "smooth" });
  else if (right > el.scrollLeft + el.clientWidth - 24) el.scrollTo({ left: right - el.clientWidth + 24, behavior: "smooth" });
}

function place(el: HTMLElement, selected: string) {
  if (el.classList.contains("tab-scroll")) {
    edges(el);
    reveal(el, el.querySelector<HTMLElement>(selected));
  }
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
    // Tab strips: fades follow scrolling, and a mouse wheel scrolls them sideways.
    const scrolled = (e: Event) => {
      const t = e.target as HTMLElement;
      if (t.classList?.contains("tab-scroll")) edges(t);
    };
    const wheel = (e: WheelEvent) => {
      const strip = (e.target as Element | null)?.closest?.<HTMLElement>(".tab-scroll");
      if (!strip || Math.abs(e.deltaX) > Math.abs(e.deltaY) || strip.scrollWidth <= strip.clientWidth) return;
      e.preventDefault();
      strip.scrollLeft += e.deltaY;
    };
    document.addEventListener("scroll", scrolled, true);
    document.addEventListener("wheel", wheel, { passive: false });
    document.fonts?.ready.then(schedule).catch(() => {});
    run();
    return () => {
      mo.disconnect();
      sizes.disconnect();
      window.removeEventListener("resize", schedule);
      document.removeEventListener("scroll", scrolled, true);
      document.removeEventListener("wheel", wheel);
      cancelAnimationFrame(frame);
    };
  }, []);
}
