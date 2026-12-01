import { describe, expect, it } from "vitest";
import { nextRow, tabStop } from "./rowKeys";

describe("moving between rows", () => {
  it("moves and stops at the ends", () => {
    expect(nextRow("ArrowDown", 0, 3)).toBe(1);
    expect(nextRow("ArrowDown", 2, 3)).toBe(2);
    expect(nextRow("ArrowUp", 0, 3)).toBe(0);
    expect(nextRow("Home", 2, 3)).toBe(0);
    expect(nextRow("End", 0, 3)).toBe(2);
  });
  it("leaves other keys alone", () => {
    expect(nextRow("a", 0, 3)).toBeNull();
    expect(nextRow("ArrowLeft", 0, 3)).toBeNull();
    expect(nextRow("ArrowDown", 0, 0)).toBeNull();
  });
  it("Tab stops at the row in use, then the selected one, then the first", () => {
    const r = (focused = false, selected = false) => ({ focused, selected });
    expect(tabStop([r(), r(false, true), r(true)])).toBe(2);
    expect(tabStop([r(), r(false, true)])).toBe(1);
    expect(tabStop([r(), r()])).toBe(0);
  });
});
