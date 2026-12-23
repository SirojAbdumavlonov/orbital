import { useEffect, useLayoutEffect, useRef } from "react";
import { reducedMotion, useSettings } from "./settings";

// Folding the sidebar changes the layout once; what moves is drawn with transform and clip-path.
// The panel's left edge slides while its right edge stays on the window's, and the sidebar is
// clipped to whatever is left of it. Measuring from where things are now lets a second click
// turn the movement around mid-way.

const ROUND = "round 16px";

/** Everything the movement needs, from where the panel's left edge is and will be. Pure; tested. */
export function foldPlan(fromLeft: number, toLeft: number, sidebarLeft: number, right: number, gap = 8) {
  const d = fromLeft - toLeft;
  const sideFrom = fromLeft - sidebarLeft - gap;
  const sideTo = toLeft - sidebarLeft - gap;
  const sideWidth = Math.max(sideFrom, sideTo);
  const clip = (cut: number) => `inset(0px ${cut}px 0px 0px ${ROUND})`;
  return {
    // Opening: the panel keeps its wider size until the end, so it reflows once, after moving.
    holdWidth: d < 0 ? right - fromLeft : null,
    main: [
      { transform: `translateX(${d}px)`, clipPath: clip(Math.max(0, d)) },
      { transform: "translateX(0px)", clipPath: clip(Math.max(0, -d)) },
    ],
    sideWidth,
    side: [{ clipPath: clip(sideWidth - sideFrom) }, { clipPath: clip(sideWidth - sideTo) }],
  };
}

/** Once in App: plays the fold whenever `sidebarHidden` changes. */
export function useSidebarFold(hidden: boolean) {
  const from = useRef<number | null>(null);
  const stop = useRef<() => void>(() => {});
  // The store tells its listeners before React draws, while the old layout is still on screen.
  useEffect(
    () =>
      useSettings.subscribe((s, prev) => {
        if (s.sidebarHidden !== prev.sidebarHidden) from.current = shownMain()?.getBoundingClientRect().left ?? null;
      }),
    [],
  );
  useLayoutEffect(() => {
    const fromLeft = from.current;
    from.current = null;
    stop.current();
    const main = shownMain();
    const app = main?.parentElement;
    const side = app?.querySelector<HTMLElement>(":scope > .sidebar");
    if (fromLeft === null || !main || !app || !side || reducedMotion()) return;
    const right = app.getBoundingClientRect().right - parseFloat(getComputedStyle(app).paddingRight);
    const plan = foldPlan(fromLeft, main.getBoundingClientRect().left, side.getBoundingClientRect().left, right);
    const style = getComputedStyle(document.documentElement);
    const timing = { duration: parseFloat(style.getPropertyValue("--dur-slow")) || 250, easing: style.getPropertyValue("--ease-out").trim() || "ease-out" };
    if (plan.holdWidth !== null) main.style.width = `${plan.holdWidth}px`;
    side.style.width = `${plan.sideWidth}px`;
    const moves = [main.animate(plan.main, timing), side.animate(plan.side, timing)];
    const done = () => {
      main.style.width = "";
      side.style.width = "";
    };
    stop.current = () => {
      moves.forEach((m) => m.cancel());
      done();
    };
    moves[0].onfinish = done;
  }, [hidden]);
}

/** The panel on screen (hidden pages have their own). */
function shownMain(): HTMLElement | undefined {
  return [...document.querySelectorAll<HTMLElement>(".app > .main")].find((m) => m.offsetWidth > 0);
}
