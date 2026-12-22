// The two-finger Back/Forward swipe, as a pure function of the gesture's events. `dx`/`dy` are
// signed like a web wheel event: a swipe to the right (Back) has a negative `dx`. Coasting after
// the fingers lift is never passed in. Tested.

/** Travel at which letting go navigates. */
export const FIRE = 140;
/** The chip follows the fingers 1:1 up to here, then resists. */
const FREE = 100;
/** Travel before a gesture's direction is judged. */
const DECIDE = 8;

export interface SwipeEvent {
  phase: "began" | "changed" | "ended" | "cancelled";
  dx: number;
  dy: number;
}

export interface Swipe {
  x: number;
  y: number;
  /** -1 Back, 1 Forward, 0 not yet known. */
  side: -1 | 0 | 1;
  /** It began by scrolling up or down, or over something that scrolls sideways: never navigates. */
  dead: boolean;
}

export interface Can { back: boolean; forward: boolean }

export interface Chip {
  side: -1 | 1;
  /** How far in from the window's edge, in px. */
  offset: number;
  /** Letting go now navigates. */
  armed: boolean;
}

export function chipOf(s: Swipe | null, can: Can): Chip | null {
  if (!s || s.dead || !s.side) return null;
  const travel = Math.max(0, s.x * s.side);
  const allowed = s.side < 0 ? can.back : can.forward;
  // With nowhere to go it gives a little and stops; otherwise 1:1, then ever harder.
  const offset = !allowed ? Math.min(36, travel * 0.25) : travel <= FREE ? travel : FREE + 60 * (1 - Math.exp(-(travel - FREE) / 60));
  return { side: s.side, offset, armed: allowed && travel >= FIRE };
}

/** One event of the gesture. `blocked`: the pointer is over something that keeps sideways swipes. */
export function swipeStep(prev: Swipe | null, e: SwipeEvent, can: Can, blocked: boolean): { swipe: Swipe | null; go: -1 | 0 | 1 } {
  if (e.phase === "cancelled") return { swipe: null, go: 0 };
  let s: Swipe | null = e.phase === "began" ? { x: 0, y: 0, side: 0, dead: false } : prev;
  if (!s) return { swipe: null, go: 0 };
  s = { ...s, x: s.x + e.dx, y: s.y + e.dy, dead: s.dead || blocked };
  if (!s.side && !s.dead && Math.abs(s.x) + Math.abs(s.y) >= DECIDE) {
    if (Math.abs(s.x) > Math.abs(s.y)) s.side = s.x < 0 ? -1 : 1;
    else s.dead = true;
  }
  if (e.phase !== "ended") return { swipe: s, go: 0 };
  const chip = chipOf(s, can);
  return { swipe: null, go: chip?.armed ? chip.side : 0 };
}
