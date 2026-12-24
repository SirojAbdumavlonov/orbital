import { describe, expect, it } from "vitest";
import { FIXED_TABS, mergeOrder, orderTabs, readOrder, tabsOver } from "./tabStrip";

describe("tabsOver", () => {
  const w = [100, 100, 100, 100];
  it("keeps every tab when they fit, with no room lost to the menu", () => {
    expect(tabsOver(w, 406, 50, 2, 0)).toEqual([]);
  });
  it("moves the last ones into the menu", () => {
    expect(tabsOver(w, 405, 50, 2, 0)).toEqual([3]);
    expect(tabsOver(w, 260, 50, 2, 0)).toEqual([2, 3]);
  });
  it("always shows the selected tab, in place of the last that fitted", () => {
    expect(tabsOver(w, 405, 50, 2, 3)).toEqual([2]);
    expect(tabsOver(w, 260, 50, 2, 3)).toEqual([1, 2]);
    expect(tabsOver(w, 10, 50, 2, 2)).toEqual([0, 1, 3]);
  });
  it("copes with no tabs and with none selected", () => {
    expect(tabsOver([], 100, 50, 2, -1)).toEqual([]);
    expect(tabsOver(w, 10, 50, 2, -1)).toEqual([1, 2, 3]);
  });
});

describe("tab order", () => {
  it("keeps the tabs only other servers have beside the one they followed", () => {
    expect(mergeOrder(["files", "tool:docker", "terminal"], ["terminal", "files"])).toEqual(["terminal", "files", "tool:docker"]);
    expect(mergeOrder(["tool:x", "files"], ["files"])).toEqual(["tool:x", "files"]);
  });
  it("knows where Services goes although this server has none", () => {
    expect(mergeOrder(FIXED_TABS, ["terminal", "files", "monitor", "activity"])).toEqual(["terminal", "services", "files", "monitor", "activity"]);
  });
  it("puts tabs that were never moved last", () => {
    expect(orderTabs(["files", "terminal", "tool:new"], ["terminal", "files"])).toEqual(["terminal", "files", "tool:new"]);
    expect(orderTabs(["files", "terminal"], [])).toEqual(["files", "terminal"]);
  });
  it("reads anything saved", () => {
    expect(readOrder('["a",1]')).toEqual(["a"]);
    expect(readOrder("{")).toEqual([]);
    expect(readOrder(null)).toEqual([]);
  });
});
