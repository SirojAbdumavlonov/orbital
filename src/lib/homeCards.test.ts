import { describe, expect, it } from "vitest";
import { HOME_CARDS, orderedCards, readCards } from "./homeCards";

describe("Home cards", () => {
  it("reads what was saved and drops what it doesn't know", () => {
    expect(readCards('{"order":["changes","gone","uptime"],"hidden":["updates",3]}')).toEqual({ order: ["changes", "uptime"], hidden: ["updates"] });
    for (const bad of [null, "null", "{", '{"order":5}']) expect(readCards(bad)).toEqual({ order: [], hidden: [] });
  });
  it("lists every card, the ones never moved last", () => {
    expect(orderedCards([])).toEqual([...HOME_CARDS]);
    expect(orderedCards(["changes"])).toEqual(["changes", "attention", "updates", "certificates", "uptime"]);
  });
});
