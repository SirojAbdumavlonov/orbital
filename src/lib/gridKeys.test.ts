import { describe, expect, it } from "vitest";
import { moveInGrid } from "./gridKeys";

// Three columns, then a section with only one card.
const boxes = [
  { top: 0, left: 0 }, { top: 0, left: 100 }, { top: 0, left: 200 },
  { top: 50, left: 0 }, { top: 50, left: 100 },
  { top: 120, left: 0 },
];

describe("moveInGrid", () => {
  it("goes along the row and on to the next", () => {
    expect(moveInGrid(boxes, 0, "ArrowRight")).toBe(1);
    expect(moveInGrid(boxes, 2, "ArrowRight")).toBe(3);
    expect(moveInGrid(boxes, 0, "ArrowLeft")).toBeNull();
    expect(moveInGrid(boxes, 5, "ArrowRight")).toBeNull();
  });
  it("goes up and down to the nearest column, across shorter rows", () => {
    expect(moveInGrid(boxes, 1, "ArrowDown")).toBe(4);
    expect(moveInGrid(boxes, 2, "ArrowDown")).toBe(4);
    expect(moveInGrid(boxes, 4, "ArrowDown")).toBe(5);
    expect(moveInGrid(boxes, 5, "ArrowUp")).toBe(3);
    expect(moveInGrid(boxes, 1, "ArrowUp")).toBeNull();
    expect(moveInGrid(boxes, 5, "ArrowDown")).toBeNull();
  });
  it("reads boxes whose values are getters, as the browser's are", () => {
    class Rect { constructor(private t: number, private l: number) {} get top() { return this.t; } get left() { return this.l; } }
    expect(moveInGrid(boxes.map((b) => new Rect(b.top, b.left)), 1, "ArrowDown")).toBe(4);
  });
  it("ignores other keys", () => {
    expect(moveInGrid(boxes, 0, "Enter")).toBeNull();
  });
});
