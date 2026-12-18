import { describe, expect, it } from "vitest";
import { allTags, parseTags, withTags } from "./tags";

const by = { a: ["web", "eu"], b: ["web"], c: ["db", "EU"], d: [] as string[] };
const list = ["a", "b", "c", "d"].map((id) => ({ id }));

describe("tags", () => {
  it("lists the tags most used first", () => {
    expect(allTags(by)).toEqual(["eu", "web", "db"]);
    expect(allTags({})).toEqual([]);
  });
  it("narrows to servers with every chosen tag, ignoring case", () => {
    expect(withTags(list, by, []).length).toBe(4);
    expect(withTags(list, by, ["web"]).map((p) => p.id)).toEqual(["a", "b"]);
    expect(withTags(list, by, ["web", "eu"]).map((p) => p.id)).toEqual(["a"]);
    expect(withTags(list, by, ["eu"]).map((p) => p.id)).toEqual(["a", "c"]);
    expect(withTags(list, by, ["none"])).toEqual([]);
  });
  it("reads the tags field", () => {
    expect(parseTags("web, eu ,,  ")).toEqual(["web", "eu"]);
    expect(parseTags("")).toEqual([]);
  });
});
