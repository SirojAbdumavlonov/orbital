import { expect, it } from "vitest";
import { chipOf, FIRE, swipeStep, type Can, type Swipe, type SwipeEvent } from "./swipe";

const both: Can = { back: true, forward: true };

/** Feeds the moves and returns the gesture so far. */
function swipe(moves: [number, number?][], can = both, blocked = false): Swipe | null {
  let s = swipeStep(null, { phase: "began", dx: 0, dy: 0 }, can, blocked).swipe;
  for (const [dx, dy = 0] of moves) s = swipeStep(s, { phase: "changed", dx, dy }, can, blocked).swipe;
  return s;
}
const lift = (s: Swipe | null, can = both, phase: SwipeEvent["phase"] = "ended") => swipeStep(s, { phase, dx: 0, dy: 0 }, can, false);

it("navigates when let go past the threshold, not before", () => {
  expect(lift(swipe([[-80], [-70]])).go).toBe(-1);
  expect(lift(swipe([[80], [70]])).go).toBe(1);
  expect(lift(swipe([[-(FIRE - 1)]])).go).toBe(0);
});

it("follows the fingers 1:1, then resists, and fills only at the threshold", () => {
  expect(chipOf(swipe([[-60]]), both)).toEqual({ side: -1, offset: 60, armed: false });
  const far = chipOf(swipe([[-300]]), both)!;
  expect(far.armed).toBe(true);
  expect(far.offset).toBeGreaterThan(100);
  expect(far.offset).toBeLessThan(160);
});

it("swiping back before letting go calls it off", () => {
  const s = swipe([[-200], [150]]);
  expect(chipOf(s, both)).toEqual({ side: -1, offset: 50, armed: false });
  expect(lift(s).go).toBe(0);
});

it("with nowhere to go it resists and never fills", () => {
  const none: Can = { back: false, forward: false };
  expect(chipOf(swipe([[-500]], none), none)).toEqual({ side: -1, offset: 36, armed: false });
  expect(lift(swipe([[-500]], none), none).go).toBe(0);
});

it("a scroll up or down, or a swipe over something sideways, never navigates", () => {
  expect(lift(swipe([[-2, 40], [-400]])).go).toBe(0);
  expect(lift(swipe([[-400]], both, true)).go).toBe(0);
  expect(chipOf(swipe([[-400]], both, true), both)).toBeNull();
});

it("a cancelled gesture, or a move without a start, does nothing", () => {
  expect(lift(swipe([[-300]]), both, "cancelled")).toEqual({ swipe: null, go: 0 });
  expect(swipeStep(null, { phase: "changed", dx: -300, dy: 0 }, both, false)).toEqual({ swipe: null, go: 0 });
});
