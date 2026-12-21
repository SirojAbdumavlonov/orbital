import { describe, expect, it } from "vitest";
import { dock, edgeAt, keysOf, pane, place, prune, remove, setRatio } from "./termLayout";

describe("terminal layout", () => {
  it("docks a terminal at any edge of another", () => {
    const right = dock(null, "b", "a", "right")!;
    expect(right).toMatchObject({ k: "split", dir: "row", a: { key: "a" }, b: { key: "b" } });
    const top = dock(null, "b", "a", "top")!;
    expect(top).toMatchObject({ dir: "column", a: { key: "b" }, b: { key: "a" } });
    const left = dock(null, "b", "a", "left")!;
    expect(left).toMatchObject({ dir: "row", a: { key: "b" } });
  });
  it("nests: dock a third at the bottom of one half", () => {
    const two = dock(null, "b", "a", "right");
    const three = dock(two, "c", "b", "bottom")!;
    expect(keysOf(three).sort()).toEqual(["a", "b", "c"]);
    const { panes } = place(three);
    expect(panes.get("a")).toEqual({ x: 0, y: 0, w: 0.5, h: 1 });
    expect(panes.get("b")).toEqual({ x: 0.5, y: 0, w: 0.5, h: 0.5 });
    expect(panes.get("c")).toEqual({ x: 0.5, y: 0.5, w: 0.5, h: 0.5 });
  });
  it("moving a pane takes it from its old place and the sibling grows", () => {
    const three = dock(dock(null, "b", "a", "right"), "c", "b", "bottom");
    const moved = dock(three, "c", "a", "top")!;
    expect(keysOf(moved).sort()).toEqual(["a", "b", "c"]);
    const { panes } = place(moved);
    expect(panes.get("b")).toEqual({ x: 0.5, y: 0, w: 0.5, h: 1 });
    expect(panes.get("c")!.h).toBe(0.5);
  });
  it("swaps in the middle and brings in one that isn't shown", () => {
    const two = dock(null, "b", "a", "right");
    const swapped = dock(two, "b", "a", "center")!;
    expect(swapped).toMatchObject({ a: { key: "b" }, b: { key: "a" } });
    const replaced = dock(two, "z", "b", "center")!;
    expect(keysOf(replaced).sort()).toEqual(["a", "z"]);
  });
  it("prunes closed terminals; one left means no layout", () => {
    const three = dock(dock(null, "b", "a", "right"), "c", "b", "bottom");
    expect(keysOf(prune(three, ["a", "b", "c"]))).toHaveLength(3);
    expect(keysOf(prune(three, ["a", "c"])).sort()).toEqual(["a", "c"]);
    expect(prune(three, ["a"])).toBeNull();
    expect(remove(pane("a"), "a")).toBeNull();
  });
  it("resizes one split and keeps it off the edges", () => {
    const two = dock(null, "b", "a", "right")!;
    const wide = setRatio(two, "", 0.7);
    expect(place(wide).panes.get("a")!.w).toBeCloseTo(0.7);
    expect((setRatio(two, "", 0) as { ratio: number }).ratio).toBe(0.12);
    expect((setRatio(two, "", 5) as { ratio: number }).ratio).toBe(0.88);
    expect(place(two).dividers).toHaveLength(1);
  });
  it("tells the edge from the point", () => {
    expect(edgeAt(0.05, 0.5)).toBe("left");
    expect(edgeAt(0.95, 0.5)).toBe("right");
    expect(edgeAt(0.5, 0.05)).toBe("top");
    expect(edgeAt(0.5, 0.95)).toBe("bottom");
    expect(edgeAt(0.5, 0.5)).toBe("center");
  });
});
