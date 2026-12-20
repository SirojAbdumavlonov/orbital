import { describe, expect, it } from "vitest";
import { palette256 } from "./palette";

describe("palette256", () => {
  it("has 256 valid colours with the xterm cube and greys", () => {
    const p = palette256();
    expect(p).toHaveLength(256);
    expect(p.every((c) => /^#[0-9a-f]{6}$/.test(c))).toBe(true);
    expect(p[16]).toBe("#000000");
    expect(p[21]).toBe("#0000ff");
    expect(p[231]).toBe("#ffffff");
    expect(p[232]).toBe("#080808");
    expect(p[255]).toBe("#eeeeee");
  });
});
