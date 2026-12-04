// Arrow keys over a grid of cards whose columns depend on the window's width,
// so it works from where each card is drawn. Pure; tested.

export interface Box { top: number; left: number }

/** The card to go to, or null when there is none that way. */
export function moveInGrid(boxes: Box[], index: number, key: string): number | null {
  if (key === "ArrowRight") return index + 1 < boxes.length ? index + 1 : null;
  if (key === "ArrowLeft") return index > 0 ? index - 1 : null;
  if (key !== "ArrowDown" && key !== "ArrowUp") return null;
  const from = boxes[index];
  if (!from) return null;
  const down = key === "ArrowDown";
  // Named one by one: a DOMRect's values are getters, which spreading leaves behind.
  const beyond = boxes.map((b, i) => ({ top: b.top, left: b.left, i })).filter((b) => (down ? b.top > from.top + 1 : b.top < from.top - 1));
  if (!beyond.length) return null;
  const row = down ? Math.min(...beyond.map((b) => b.top)) : Math.max(...beyond.map((b) => b.top));
  const near = (b: Box) => Math.abs(b.left - from.left);
  return beyond.filter((b) => Math.abs(b.top - row) <= 1).sort((a, b) => near(a) - near(b))[0].i;
}
