import { expect, it } from "vitest";
import { foldPlan } from "./sidebarFold";

// A 1200px window, 8px padding and gap: the panel starts at 266 with a 250px sidebar, 82 as a rail.
const cut = (clipPath: string) => Number(clipPath.split(" ")[1].replace("px", ""));

it("folding slides the panel left and clips it to the window's edge", () => {
  const p = foldPlan(266, 82, 8, 1192);
  expect(p.holdWidth).toBeNull();
  expect(p.main[0].transform).toBe("translateX(184px)");
  expect(p.main.map((f) => cut(f.clipPath))).toEqual([184, 0]);
  expect(p.sideWidth).toBe(250);
  expect(p.side.map((f) => cut(f.clipPath))).toEqual([0, 184]);
});

it("opening holds the panel's width so it reflows once, at the end", () => {
  const p = foldPlan(82, 266, 8, 1192);
  expect(p.holdWidth).toBe(1110);
  expect(p.main[0].transform).toBe("translateX(-184px)");
  expect(p.main.map((f) => cut(f.clipPath))).toEqual([0, 184]);
  expect(p.side.map((f) => cut(f.clipPath))).toEqual([184, 0]);
});

it("turns around from wherever the movement is", () => {
  const p = foldPlan(150, 266, 8, 1192);
  expect(p.main[0].transform).toBe("translateX(-116px)");
  expect(p.side.map((f) => cut(f.clipPath))).toEqual([116, 0]);
});
