import { describe, expect, it } from "vitest";
import { dragState, DRAG_START, TEAR_DISTANCE } from "./tearOff";

const row = { left: 200, top: 40, right: 900, bottom: 76 };
const view = { width: 1200, height: 800 };
const start = { x: 300, y: 58 };

describe("tearing a tab off", () => {
  it("is a click until the pointer moves", () => {
    expect(dragState(start, { x: start.x + DRAG_START - 1, y: start.y }, row, view)).toBe("none");
  });
  it("drags along the row without tearing", () => {
    expect(dragState(start, { x: 700, y: 60 }, row, view)).toBe("drag");
    expect(dragState(start, { x: 700, y: row.bottom + TEAR_DISTANCE - 1 }, row, view)).toBe("drag");
  });
  it("tears off far enough from the row, or outside the window", () => {
    expect(dragState(start, { x: 300, y: row.bottom + TEAR_DISTANCE }, row, view)).toBe("tear");
    expect(dragState(start, { x: 300, y: -5 }, row, view)).toBe("tear");
    expect(dragState(start, { x: 1300, y: 60 }, row, view)).toBe("tear");
  });
  it("measures sideways for a vertical list", () => {
    const list = { left: 0, top: 100, right: 240, bottom: 700 };
    expect(dragState({ x: 100, y: 200 }, { x: 100, y: 600 }, list, view, "x")).toBe("drag");
    expect(dragState({ x: 100, y: 200 }, { x: 240 + TEAR_DISTANCE, y: 200 }, list, view, "x")).toBe("tear");
  });
});
