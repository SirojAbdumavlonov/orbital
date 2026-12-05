import { describe, expect, it } from "vitest";
import { labelStyle } from "./labelColour";

describe("labelStyle", () => {
  it("passes the colour and a see-through copy for the glow", () => {
    expect(labelStyle("#4fbf8b")).toEqual({ "--label": "#4fbf8b", "--label-soft": "#4fbf8b38" });
  });
  it("leaves the default look without a usable colour", () => {
    for (const c of [null, undefined, "", "red", "#fff", "#4fbf8b; x"]) expect(labelStyle(c)).toBeUndefined();
  });
});
