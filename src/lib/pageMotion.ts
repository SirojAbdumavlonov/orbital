// How the next page arrives: Back from the left, Forward from the right, a tab picked with the
// keyboard at once, anything else the usual fade up (styles.css reads `data-nav` on <html>).

export type PageMotion = "back" | "forward" | "instant" | null;

type Place = { sid: string; tab: string; cwd?: string } | { global: string } | null;

/** Which page a place is; a folder inside Files is the same page. */
const page = (l: Place) => (!l ? "home" : "global" in l ? `g:${l.global}` : `s:${l.sid}:${l.tab}`);

/**
 * The motion for a move, or `undefined` to leave things as they are (the page didn't change,
 * and changing the animation now would replay it). Pure; tested.
 */
export function pageMotion(from: Place, to: Place, how: "back" | "forward" | "key" | "pointer"): PageMotion | undefined {
  if (page(from) === page(to)) return undefined;
  if (how === "back" || how === "forward") return how;
  const tabSwitch = !!from && !!to && "sid" in from && "sid" in to && from.sid === to.sid;
  return how === "key" && tabSwitch ? "instant" : null;
}

let input: "key" | "pointer" = "pointer";
if (typeof window !== "undefined") {
  window.addEventListener("keydown", () => (input = "key"), true);
  window.addEventListener("pointerdown", () => (input = "pointer"), true);
}

export function movePage(from: Place, to: Place, history?: "back" | "forward") {
  const motion = pageMotion(from, to, history ?? input);
  if (motion === undefined || typeof document === "undefined") return;
  if (motion) document.documentElement.dataset.nav = motion;
  else delete document.documentElement.dataset.nav;
}
