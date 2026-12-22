import { expect, it } from "vitest";
import { groupTree } from "./groups";
import { crumbs, findGroup } from "./groupPage";

const tree = groupTree([], ["orbital/dev/env", "other"]);

it("finds a group at any depth", () => {
  expect(findGroup(tree, "orbital/dev")?.name).toBe("dev");
  expect(findGroup(tree, "")).toBeNull();
});

it("falls back to what is left above a group that is gone", () => {
  expect(findGroup(tree, "orbital/dev/old")?.path).toBe("orbital/dev");
  expect(findGroup(tree, "nothing/here")).toBeNull();
});

it("lists the way there", () => {
  expect(crumbs("a/b")).toEqual([{ name: "a", path: "a" }, { name: "b", path: "a/b" }]);
  expect(crumbs("")).toEqual([]);
});
