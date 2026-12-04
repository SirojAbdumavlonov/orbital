import { describe, expect, it } from "vitest";
import { collectLocal, localToWrite } from "./dataTransfer";

const storage = (v: Record<string, string>) => ({
  getItem: (k: string) => v[k] ?? null,
  setItem: () => {},
  key: (i: number) => Object.keys(v)[i] ?? null,
  length: Object.keys(v).length,
});

describe("moving window data between computers", () => {
  const all = storage({ "orbital.settings": "{}", "orbital.layout": "L", "orbital.bookmarks.p1": "B", "orbital.favourites.p2": "F", "orbital.lastSession": "x" });
  it("takes only what was asked for", () => {
    expect(collectLocal(all, true, ["p1"])).toEqual({ "orbital.settings": "{}", "orbital.layout": "L", "orbital.bookmarks.p1": "B" });
    expect(collectLocal(all, false, [])).toEqual({});
  });
  it("moves server data to the new ids and keeps what's here", () => {
    const local = { "orbital.settings": "{}", "orbital.layout": "L", "orbital.bookmarks.old": "B", "orbital.favourites.gone": "F", "orbital.evil": "x" };
    expect(localToWrite(local, { old: "new" }, () => false)).toEqual([["orbital.layout", "L"], ["orbital.bookmarks.new", "B"]]);
    expect(localToWrite(local, { old: "new" }, (k) => k === "orbital.bookmarks.new")).toEqual([["orbital.layout", "L"]]);
  });
});
