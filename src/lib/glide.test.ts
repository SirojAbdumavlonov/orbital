import { describe, expect, it } from "vitest";
import { glideBox, hiddenEdges } from "./glide";

describe("sliding indicator", () => {
  it("sits under the selected item", () => {
    expect(glideBox({ offsetLeft: 83, offsetWidth: 60 })).toEqual({ x: 83, w: 60 });
  });
  it("hides when nothing is selected or it isn't laid out", () => {
    expect(glideBox(null)).toBeNull();
    expect(glideBox({ offsetLeft: 0, offsetWidth: 0 })).toBeNull();
  });
});

describe("tab strip edges", () => {
  it("fades only the sides with tabs behind them", () => {
    expect(hiddenEdges(0, 500, 500)).toEqual({ left: false, right: false });
    expect(hiddenEdges(0, 500, 900)).toEqual({ left: false, right: true });
    expect(hiddenEdges(200, 500, 900)).toEqual({ left: true, right: true });
    expect(hiddenEdges(400, 500, 900)).toEqual({ left: true, right: false });
  });
});
