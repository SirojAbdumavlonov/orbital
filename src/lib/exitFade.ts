import { useEffect } from "react";
import { reducedMotion } from "./settings";

/** Floating layers that fade out when closed. */
const DIALOGS = ".scrim, .modal, .cmdk";
const MENUS = ".menu, .context-menu, .jobs-pop, .tmux-pop, .find-bar";

/**
 * Which removed nodes get a closing animation: dialogs, the command menu and small menus, but
 * not when another one opens in the same moment (a step replacing the previous one),
 * where a fading copy would sit on top of the new one. Pure; tested.
 */
export function exitTargets<T>(removed: T[], added: T[], isLayer: (n: T) => boolean, contains: (outer: T, inner: T) => boolean): T[] {
  if (added.some(isLayer)) return [];
  // A content node removed together with its scrim is animated as part of the scrim.
  const picked = removed.filter(isLayer);
  return picked.filter((n) => !picked.some((o) => o !== n && contains(o, n)));
}

const isDialog = (n: Element) => n.matches(DIALOGS) || !!n.querySelector(":scope > .scrim, :scope > .modal, :scope > .cmdk");
const isMenu = (n: Element) => n.matches(MENUS);

/** An inert copy that looks as the original did: a clone alone forgets what was typed and scrolled. */
function ghostOf(n: Element, scrolled: WeakMap<Element, number>): { ghost: HTMLElement; settle: () => void } {
  const ghost = n.cloneNode(true) as HTMLElement & { inert: boolean };
  const was = [n, ...n.querySelectorAll("*")];
  const now = [ghost, ...ghost.querySelectorAll("*")];
  was.forEach((e, i) => {
    const c = now[i];
    if (e instanceof HTMLInputElement) Object.assign(c, { value: e.type === "file" ? "" : e.value, checked: e.checked });
    else if (e instanceof HTMLTextAreaElement || e instanceof HTMLSelectElement) (c as HTMLTextAreaElement).value = e.value;
  });
  now.forEach((e) => e.removeAttribute("id"));
  ghost.setAttribute("data-exit", "");
  ghost.setAttribute("aria-hidden", "true");
  ghost.inert = true;
  // Scrolling needs a layout, so once it is in the page.
  const settle = () => was.forEach((e, i) => {
    const top = scrolled.get(e);
    if (top) now[i].scrollTo({ top, behavior: "instant" });
  });
  return { ghost, settle };
}

/**
 * Radix dialogs vanish the moment a page stops rendering them (every Cancel button does
 * that), and menus too, so closing snapped while opening glided. Once in App: a removed one
 * is put back as an inert copy that fades out, then dropped. Off with reduced motion.
 */
export function useExitFade() {
  useEffect(() => {
    const scrolled = new WeakMap<Element, number>();
    const onScroll = (e: Event) => {
      if (e.target instanceof Element && e.target.closest(`${DIALOGS}, ${MENUS}`)) scrolled.set(e.target, e.target.scrollTop);
    };
    document.addEventListener("scroll", onScroll, { capture: true, passive: true });
    const obs = new MutationObserver((records) => {
      const removed: Element[] = [];
      const added: Element[] = [];
      const parent = new Map<Element, Node>();
      for (const r of records) {
        r.removedNodes.forEach((n) => {
          // Moved elsewhere (a list being sorted) is not closed.
          if (!(n instanceof Element) || n.hasAttribute("data-exit") || n.isConnected) return;
          removed.push(n);
          parent.set(n, r.target);
        });
        r.addedNodes.forEach((n) => n instanceof Element && !n.hasAttribute("data-exit") && added.push(n));
      }
      if (!removed.length || reducedMotion()) return;
      const inside = (o: Element, i: Element) => o.contains(i);
      const show = (n: Element, place: Node) => {
        const { ghost, settle } = ghostOf(n, scrolled);
        place.appendChild(ghost);
        settle();
        const drop = () => ghost.remove();
        ghost.addEventListener("animationend", (e) => e.target === ghost && drop());
        setTimeout(drop, 400); // in case no animation runs
      };
      for (const n of exitTargets(removed, added, isDialog, inside)) show(n, document.body);
      // A menu hangs from its button, so its copy goes where it was.
      for (const n of exitTargets(removed, added, isMenu, inside)) {
        const place = parent.get(n);
        if (place?.isConnected) show(n, place);
      }
    });
    obs.observe(document.body, { childList: true, subtree: true });
    return () => {
      obs.disconnect();
      document.removeEventListener("scroll", onScroll, { capture: true });
    };
  }, []);
}
