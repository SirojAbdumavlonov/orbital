import { describe, expect, it } from "vitest";
import { GUIDES } from "./guides";
import { cardPlace, FINDERS } from "./tour";
import { TOOL_GUIDE } from "./toolHints";

describe("handbook guides", () => {
  it("have unique ids and steps that say something", () => {
    expect(new Set(GUIDES.map((g) => g.id)).size).toBe(GUIDES.length);
    for (const g of GUIDES) {
      expect(g.steps.length).toBeGreaterThanOrEqual(3);
      expect(g.summary.length).toBeGreaterThan(10);
      for (const s of g.steps) {
        expect(s.title.length).toBeGreaterThan(2);
        expect(s.body.length).toBeGreaterThan(20);
        expect(s.body.length).toBeLessThan(330); // fits the card
      }
    }
  });
  it("only ring controls we know how to find", () => {
    for (const g of GUIDES) for (const s of g.steps) if (s.target) expect(Object.keys(FINDERS), `${g.id}: ${s.title}`).toContain(s.target);
  });
  it("tool tips only point at guides that exist", () => {
    for (const id of Object.values(TOOL_GUIDE)) expect(GUIDES.map((g) => g.id)).toContain(id);
  });
});

describe("tour card placement", () => {
  const view = { w: 1000, h: 700 };
  it("goes below the control, above when there is no room, centred without one", () => {
    expect(cardPlace({ x: 100, y: 100, w: 80, h: 30 }, view).top).toBe(144);
    expect(cardPlace({ x: 100, y: 600, w: 80, h: 30 }, view).top).toBe(600 - 190 - 14);
    expect(cardPlace(null, view).centred).toBe(true);
  });
  it("stays on screen sideways", () => {
    expect(cardPlace({ x: 990, y: 100, w: 5, h: 5 }, view).left).toBe(1000 - 340 - 12);
    expect(cardPlace({ x: -50, y: 100, w: 5, h: 5 }, view).left).toBe(12);
  });
});
