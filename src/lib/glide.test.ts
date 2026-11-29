import { describe, expect, it } from "vitest";
import { glideBox } from "./glide";

describe("sliding indicator", () => {
  it("sits under the selected item", () => {
    expect(glideBox({ offsetLeft: 83, offsetWidth: 60 })).toEqual({ x: 83, w: 60 });
  });
  it("hides when nothing is selected or it isn't laid out", () => {
    expect(glideBox(null)).toBeNull();
    expect(glideBox({ offsetLeft: 0, offsetWidth: 0 })).toBeNull();
  });
});
