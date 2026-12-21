import { describe, expect, it } from "vitest";
import { groupProfiles } from "./groups";
import type { Profile } from "./api";

const p = (name: string, groupName: string | null) => ({ id: name, name, groupName }) as Profile;

describe("servers by group", () => {
  it("lists groups by name with ungrouped servers last, keeping each group's order", () => {
    const g = groupProfiles([p("web", "Production"), p("lone", null), p("stage", "Staging"), p("db", "Production"), p("blank", "  ")]);
    expect(g.map(([k, l]) => [k, l.map((x) => x.name)])).toEqual([["Production", ["web", "db"]], ["Staging", ["stage"]], ["Servers", ["lone", "blank"]]]);
  });
  it("has nothing for no servers", () => {
    expect(groupProfiles([])).toEqual([]);
  });
});

import { groupPath, groupTree, movedPath, parentPath, serversUnder } from "./groups";

describe("nested groups", () => {
  const p = (id: string, groupName: string | null) => ({ id, name: id, groupName }) as Profile;

  it("tidies a path", () => {
    expect(groupPath(" orbital // development / ")).toBe("orbital/development");
    expect(groupPath(" / ")).toBe("");
    expect(groupPath(null)).toBe("");
  });

  it("builds folders inside folders, empty ones included, loose servers last", () => {
    const tree = groupTree([p("a", "orbital/development/env"), p("b", null), p("c", "orbital")], ["orbital/empty"]);
    expect(tree.map((n) => n.path)).toEqual(["orbital", ""]);
    expect(tree[0].servers.map((x) => x.id)).toEqual(["c"]);
    expect(tree[0].children.map((n) => n.name)).toEqual(["development", "empty"]);
    expect(serversUnder(tree[0]).map((x) => x.id).sort()).toEqual(["a", "c"]);
  });

  it("moves a group with what is inside it, and nothing that only looks alike", () => {
    expect(movedPath("a/b/c", "a/b", "x")).toBe("x/c");
    expect(movedPath("a/bee", "a/b", "x")).toBe("a/bee");
    expect(movedPath("a/b", "a/b", "")).toBe("");
    expect(movedPath("a/b/c", "a/b", "a")).toBe("a/c");
    expect(parentPath("a/b/c")).toBe("a/b");
    expect(parentPath("a")).toBe("");
  });
});
