import { useEffect } from "react";
import { navKey } from "./platform";
import { useStore } from "../store";

/** Places where horizontal scrolling or the keys belong to the content, not to navigation. */
const OWN_INPUT = ".monaco-editor, .xterm, input, textarea, select";

/** Tab strips and other rows that scroll sideways (even when they can't right now). */
const SIDEWAYS = ".tab-scroll, .tabs, .server-strip, .segmented";

/** Is `el` inside something that scrolls sideways at all? Then a swipe there is scrolling, never Back or Forward. */
export function inSidewaysScroller(el: Element | null): boolean {
  if (el?.closest?.(SIDEWAYS)) return true;
  for (let n = el; n && n !== document.body; n = n.parentElement) {
    const cs = getComputedStyle(n);
    if (/(auto|scroll)/.test(cs.overflowX) && n.scrollWidth > n.clientWidth) return true;
  }
  return false;
}

/**
 * Back and forward like other Mac apps: a two-finger swipe right on the
 * trackpad (left for forward), ⌘[ and ⌘], and the mouse's back and forward
 * buttons. Folders opened in Files are steps too, so back returns to the
 * previous folder.
 */
export function useNavigationGestures() {
  useEffect(() => {
    let sum = 0;
    let fired = false;
    // A swipe that touched a tab strip (or anything scrolling sideways) is
    // scrolling to its end, never Back: reaching the edge used to switch pages.
    let scrolling = false;
    let idle: number | undefined;
    const onWheel = (e: WheelEvent) => {
      if (e.ctrlKey) return;
      const t = e.target as Element;
      const horizontal = Math.abs(e.deltaX) > Math.abs(e.deltaY);
      window.clearTimeout(idle);
      // One gesture triggers one step; it ends when the wheel events stop.
      idle = window.setTimeout(() => { sum = 0; fired = false; scrolling = false; }, 250);
      if (t.closest?.(OWN_INPUT) || t.closest?.(".modal") || inSidewaysScroller(t)) scrolling = true;
      if (!horizontal || scrolling || fired) return;
      sum += e.deltaX;
      if (sum < -140) { fired = true; useStore.getState().goBack(); }
      else if (sum > 140) { fired = true; useStore.getState().goForward(); }
    };
    const onKey = (e: KeyboardEvent) => {
      const dir = navKey(e);
      if (!dir) return;
      if ((e.target as Element).closest?.(OWN_INPUT)) return;
      e.preventDefault();
      if (dir < 0) useStore.getState().goBack();
      else useStore.getState().goForward();
    };
    const onMouse = (e: MouseEvent) => {
      if (e.button === 3) useStore.getState().goBack();
      if (e.button === 4) useStore.getState().goForward();
    };
    window.addEventListener("wheel", onWheel, { passive: true });
    window.addEventListener("keydown", onKey);
    window.addEventListener("mouseup", onMouse);
    // On macOS the app catches the mouse's side buttons itself (WKWebView
    // doesn't pass them on reliably) and sends them here.
    let unlisten: (() => void) | undefined;
    let gone = false;
    if ("__TAURI_INTERNALS__" in window) {
      void import("@tauri-apps/api/event").then(({ listen }) =>
        listen<number>("mouse-nav", (e) => (e.payload < 0 ? useStore.getState().goBack() : useStore.getState().goForward())).then((u) => {
          if (gone) u();
          else unlisten = u;
        }),
      );
    }
    return () => {
      gone = true;
      unlisten?.();
      window.removeEventListener("wheel", onWheel);
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("mouseup", onMouse);
    };
  }, []);
}
