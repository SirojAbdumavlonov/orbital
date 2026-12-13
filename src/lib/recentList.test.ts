import { describe, expect, it } from "vitest";
import { remember } from "./recentList";

describe("recent list", () => {
  it("puts the newest first without repeats and keeps a fixed size", () => {
    expect(remember(["b", "a"], "c")).toEqual(["c", "b", "a"]);
    expect(remember(["b", "A", "c"], " a ")).toEqual(["a", "b", "c"]);
    expect(remember(["x"], "  ")).toEqual(["x"]);
    expect(remember(["1", "2", "3"], "4", 3)).toEqual(["4", "1", "2"]);
  });
});
