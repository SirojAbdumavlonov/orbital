import { useEffect } from "react";
import { shellKey } from "./keymap";
import { isApp, isMac, navKey } from "./platform";
import { chipOf, swipeStep, type Swipe, type SwipeEvent } from "./swipe";
import { reachable, useStore } from "../store";

/** Tells SwipeChip where to draw the swipe's arrow (`Chip`), or to let it go (null). */
export const SWIPE_CHIP = "orbital:swipe-chip";
const drawChip = (detail: ReturnType<typeof chipOf>) => window.dispatchEvent(new CustomEvent(SWIPE_CHIP, { detail }));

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
    // In the macOS app the swipe comes from the system with its phase (see below); web wheel
    // events then only say what the pointer is over. Elsewhere they are all there is.
    const native = isApp && isMac;
    let over: Element | null = null;
    const keeps = (t: Element) => !!(t.closest?.(OWN_INPUT) || t.closest?.(".modal") || inSidewaysScroller(t));
    const onPointer = (e: PointerEvent) => { over = e.target as Element; };
    const step = (dx: number) => {
      sum += dx;
      if (sum < -140) { fired = true; useStore.getState().goBack(); }
      else if (sum > 140) { fired = true; useStore.getState().goForward(); }
    };
    const onWheel = (e: WheelEvent) => {
      over = e.target as Element;
      if (native || e.ctrlKey) return;
      const t = e.target as Element;
      const horizontal = Math.abs(e.deltaX) > Math.abs(e.deltaY);
      window.clearTimeout(idle);
      // One gesture triggers one step; it ends when the wheel events stop.
      idle = window.setTimeout(() => { sum = 0; fired = false; scrolling = false; }, 250);
      if (keeps(t)) scrolling = true;
      if (!horizontal || scrolling || fired) return;
      step(e.deltaX);
    };
    let swipe: Swipe | null = null;
    // What keeps swipes to itself is looked up once per element, not on every movement.
    let judged: Element | null = null;
    let kept = false;
    const onSwipe = (e: SwipeEvent | { phase: "wheel"; dx: number; dy: number }) => {
      if (over !== judged) { judged = over; kept = !!over && keeps(over); }
      // A tilting mouse wheel has no start or end: it keeps the plain threshold.
      if (e.phase === "wheel") {
        window.clearTimeout(idle);
        idle = window.setTimeout(() => { sum = 0; fired = false; }, 250);
        if (!kept && !fired && Math.abs(e.dx) > Math.abs(e.dy)) step(e.dx);
        return;
      }
      const { navBack, navFwd } = useStore.getState();
      const can = { back: navBack.some(reachable), forward: navFwd.some(reachable) };
      const next = swipeStep(swipe, e as SwipeEvent, can, kept);
      swipe = next.swipe;
      drawChip(chipOf(swipe, can));
      if (next.go < 0) useStore.getState().goBack();
      if (next.go > 0) useStore.getState().goForward();
    };
    const onKey = (e: KeyboardEvent) => {
      const dir = navKey(e);
      if (!dir) return;
      const t = e.target as Element;
      if (t.closest?.(OWN_INPUT) && (shellKey(e) || !t.closest(".xterm"))) return;
      e.preventDefault();
      if (dir < 0) useStore.getState().goBack();
      else useStore.getState().goForward();
    };
    const onMouse = (e: MouseEvent) => {
      if (e.button === 3) useStore.getState().goBack();
      if (e.button === 4) useStore.getState().goForward();
    };
    window.addEventListener("wheel", onWheel, { passive: true });
    window.addEventListener("pointermove", onPointer, { passive: true });
    window.addEventListener("keydown", onKey);
    window.addEventListener("mouseup", onMouse);
    // On macOS the app catches the mouse's side buttons and the swipe's phase itself (WKWebView
    // passes neither) and sends them to the window they happened in.
    const unlisten: (() => void)[] = [];
    let gone = false;
    if (isApp) {
      void import("@tauri-apps/api/webviewWindow").then(async ({ getCurrentWebviewWindow }) => {
        const here = getCurrentWebviewWindow();
        const all = await Promise.all([
          here.listen<number>("mouse-nav", (e) => (e.payload < 0 ? useStore.getState().goBack() : useStore.getState().goForward())),
          here.listen<SwipeEvent>("swipe", (e) => onSwipe(e.payload)),
        ]);
        for (const u of all) {
          if (gone) u();
          else unlisten.push(u);
        }
      });
    }
    return () => {
      gone = true;
      unlisten.forEach((u) => u());
      window.removeEventListener("wheel", onWheel);
      window.removeEventListener("pointermove", onPointer);
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("mouseup", onMouse);
    };
  }, []);
}
