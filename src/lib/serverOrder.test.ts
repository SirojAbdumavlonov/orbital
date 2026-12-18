import { describe, expect, it } from "vitest";
import { applyOrder, moveWithin } from "./serverOrder";

const s = (...ids: string[]) => ids.map((id) => ({ id }));
const ids = (l: { id: string }[]) => l.map((x) => x.id);

describe("applyOrder", () => {
  it("puts ordered servers first and leaves new ones in the order given", () => {
    expect(ids(applyOrder(s("a", "b", "c", "d"), ["c", "a"]))).toEqual(["c", "a", "b", "d"]);
  });
  it("ignores ids that no longer exist and an empty order", () => {
    expect(ids(applyOrder(s("a", "b"), ["gone", "b"]))).toEqual(["b", "a"]);
    expect(ids(applyOrder(s("a", "b"), []))).toEqual(["a", "b"]);
  });
});

describe("moveWithin", () => {
  it("moves before or after another", () => {
    expect(moveWithin(["a", "b", "c", "d"], "d", "b", false)).toEqual(["a", "d", "b", "c"]);
    expect(moveWithin(["a", "b", "c", "d"], "a", "c", true)).toEqual(["b", "c", "a", "d"]);
  });
  it("does nothing for itself or unknown ids", () => {
    const l = ["a", "b"];
    expect(moveWithin(l, "a", "a", true)).toBe(l);
    expect(moveWithin(l, "x", "a", true)).toBe(l);
  });
});
