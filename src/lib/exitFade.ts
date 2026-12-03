import { useEffect } from "react";
import { reducedMotion } from "./settings";

/** Floating layers that fade out when closed. */
const LAYERS = ".scrim, .modal, .cmdk";

/**
 * Which removed nodes get a closing animation: dialogs and the command menu, but not
 * when another dialog opens in the same moment (a step replacing the previous one),
 * where a fading copy would sit on top of the new one. Pure; tested.
 */
export function exitTargets<T>(removed: T[], added: T[], isLayer: (n: T) => boolean, contains: (outer: T, inner: T) => boolean): T[] {
  if (added.some(isLayer)) return [];
  // A content node removed together with its scrim is animated as part of the scrim.
  const picked = removed.filter(isLayer);
  return picked.filter((n) => !picked.some((o) => o !== n && contains(o, n)));
}

const isLayer = (n: Element) => n.matches(LAYERS) || !!n.querySelector(":scope > .scrim, :scope > .modal, :scope > .cmdk");

/**
 * Radix dialogs vanish the moment a page stops rendering them (every Cancel button does
 * that), so closing snapped while opening glided. Once in App: a removed dialog is put
 * back as an inert copy that fades out, then dropped. Off with reduced motion.
 */
export function useExitFade() {
  useEffect(() => {
    const obs = new MutationObserver((records) => {
      const removed: Element[] = [];
      const added: Element[] = [];
      for (const r of records) {
        r.removedNodes.forEach((n) => n instanceof Element && !n.hasAttribute("data-exit") && removed.push(n));
        r.addedNodes.forEach((n) => n instanceof Element && !n.hasAttribute("data-exit") && added.push(n));
      }
      if (reducedMotion()) return;
      for (const n of exitTargets(removed, added, isLayer, (o, i) => o.contains(i))) {
        const ghost = n.cloneNode(true) as HTMLElement;
        ghost.setAttribute("data-exit", "");
        ghost.setAttribute("aria-hidden", "true");
        ghost.removeAttribute("id");
        ghost.querySelectorAll("[id]").forEach((e) => e.removeAttribute("id"));
        (ghost as HTMLElement & { inert: boolean }).inert = true;
        document.body.appendChild(ghost);
        const drop = () => ghost.remove();
        ghost.addEventListener("animationend", (e) => e.target === ghost && drop());
        setTimeout(drop, 400); // in case no animation runs
      }
    });
    obs.observe(document.body, { childList: true });
    return () => obs.disconnect();
  }, []);
}
