import { expect, it } from "vitest";
import { groupChanges } from "./groupPlan";

const list = [
  { id: "a", groupName: "prod" },
  { id: "b", groupName: "prod/web" },
  { id: "c", groupName: null },
];

it("moves ticked servers in and unticked members one level up", () => {
  expect(groupChanges(list, "prod/web", new Set(["a", "c"]))).toEqual([["a", "prod/web"], ["b", "prod"], ["c", "prod/web"]]);
});

it("leaves everything else alone", () => {
  expect(groupChanges(list, "new", new Set())).toEqual([]);
  expect(groupChanges(list, "prod", new Set(["a"]))).toEqual([]);
});
