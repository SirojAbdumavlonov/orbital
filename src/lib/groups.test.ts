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
