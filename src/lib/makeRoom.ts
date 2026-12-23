import { useEffect } from "react";
import { reducedMotion } from "./settings";

/** Things that come and go between other content and push it down. */
const BANNERS = ".alert, .notice, .tool-hintbar, .stale-bar, .term-lost, .job-bar, .setup-bar";
/** More than this below a banner moves at once: a long list is not worth the work. */
const MOST = 40;

/** What to glide: the siblings after the banner that take part in the layout, or none if there are too many. Pure; tested. */
export function movers<T>(after: T[], flows: (n: T) => boolean): T[] {
  const list = after.filter(flows);
  return list.length > MOST ? [] : list;
}

function following(from: Element | null): HTMLElement[] {
  const all: HTMLElement[] = [];
  for (let e = from; e && all.length <= MOST; e = e.nextElementSibling) if (e instanceof HTMLElement) all.push(e);
  return movers(all, (e) => {
    const s = getComputedStyle(e);
    return s.display !== "none" && s.position !== "absolute" && s.position !== "fixed";
  });
}

/** How far `next` moves when `banner` is taken out of the layout. */
function push(banner: HTMLElement, next: HTMLElement): number {
  const withIt = next.getBoundingClientRect().top;
  const display = banner.style.display;
  banner.style.display = "none";
  const without = next.getBoundingClientRect().top;
  banner.style.display = display;
  return withIt - without;
}

function glide(list: HTMLElement[], from: number) {
  if (Math.abs(from) < 1) return;
  const style = getComputedStyle(document.documentElement);
  const timing = { duration: parseFloat(style.getPropertyValue("--dur")) || 200, easing: style.getPropertyValue("--ease-out").trim() || "ease-out", composite: "add" as const };
  for (const e of list) e.animate([{ transform: `translateY(${from}px)` }, { transform: "translateY(0)" }], timing);
}

/** Once in App: what lies below a banner glides when it appears or goes, instead of jumping. Off with reduced motion. */
export function useMakeRoom() {
  useEffect(() => {
    const obs = new MutationObserver((records) => {
      const hits = records.flatMap((r) => {
        const pick = (l: NodeList) => [...l].filter((n): n is HTMLElement => n instanceof HTMLElement && n.matches(BANNERS) && !n.closest("[data-exit]"));
        return [...pick(r.addedNodes).map((n) => ({ n, r, came: true })), ...pick(r.removedNodes).map((n) => ({ n, r, came: false }))];
      });
      // Several at once is a page being drawn, which has its own entrance.
      if (hits.length !== 1 || reducedMotion()) return;
      const { n, r, came } = hits[0];
      if (came) {
        const list = following(n.nextElementSibling);
        if (n.isConnected && list.length) glide(list, -push(n, list[0]));
        return;
      }
      const next = r.nextSibling;
      if (n.isConnected || !next?.isConnected || next.parentNode !== r.target) return;
      const list = following(next instanceof Element ? next : null);
      if (!list.length) return;
      // Measured with the banner back for a moment; nothing is painted in between.
      const copy = n.cloneNode(true) as HTMLElement;
      copy.setAttribute("data-exit", "");
      r.target.insertBefore(copy, next);
      const from = push(copy, list[0]);
      copy.remove();
      glide(list, from);
    });
    obs.observe(document.body, { childList: true, subtree: true });
    return () => obs.disconnect();
  }, []);
}
