import { describe, expect, it } from "vitest";
import { matchOffsets, step } from "./find";
import { searchBuffer } from "./termFind";

describe("find on page", () => {
  it("finds every place, whatever the case, without overlaps", () => {
    expect(matchOffsets("Nginx nginx NGINX", "nginx")).toEqual([0, 6, 12]);
    expect(matchOffsets("aaaa", "aa")).toEqual([0, 2]);
    expect(matchOffsets("abc", "")).toEqual([]);
    expect(matchOffsets("a.b", ".*")).toEqual([]);
  });
  it("steps around the ends", () => {
    expect(step(0, -1, 3)).toBe(2);
    expect(step(2, 1, 3)).toBe(0);
    expect(step(5, 1, 0)).toBe(0);
  });
});

describe("find in a terminal", () => {
  it("starts at the newest match and goes back through the scrollback", () => {
    const lines = ["error one", "ok", "error two"];
    const picked: number[][] = [];
    const term = {
      buffer: { active: { length: lines.length, getLine: (y: number) => ({ translateToString: () => lines[y] }) } },
      select: (x: number, y: number) => { picked.push([x, y]); },
      scrollToLine: () => {},
      clearSelection: () => {},
      rows: 10,
    };
    expect(searchBuffer(term, "error", 0)).toEqual({ count: 2, at: 0 });
    expect(searchBuffer(term, "error", 1)).toEqual({ count: 2, at: 1 });
    expect(picked).toEqual([[0, 2], [0, 0]]);
    expect(searchBuffer(term, "nothing", 0)).toEqual({ count: 0, at: 0 });
  });
});
