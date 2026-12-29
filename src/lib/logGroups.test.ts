import { describe, expect, it } from "vitest";
import { groupLines, shapeOf } from "./logGroups";

describe("similar log lines", () => {
  it("ignores times, numbers, ids and addresses", () => {
    expect(shapeOf("2026-12-29T10:00:01.123Z GET /a 200 12ms")).toBe(shapeOf("2026-12-29T11:22:33Z GET /a 200 9ms"));
    expect(shapeOf("Dec 29 10:00:01 web sshd[812]: Failed password from 203.0.113.7 port 4711")).toBe(shapeOf("Dec 30 01:02:03 web sshd[9]: Failed password from 198.51.100.20 port 5"));
    expect(shapeOf("request 3f2a9c1b7d done")).toBe(shapeOf("request 90ab12cd34 done"));
  });
  it("keeps what tells messages apart", () => {
    expect(shapeOf("web1 is down")).not.toBe(shapeOf("web2 is down"));
    expect(shapeOf("GET /a")).not.toBe(shapeOf("GET /b"));
    expect(shapeOf("deadbeef facade")).toBe("deadbeef facade");
  });
  it("counts, keeps the newest, most frequent first", () => {
    const g = groupLines(["error 1", "ok", "error 2", "", "error 3", "bye"]);
    expect(g.map((x) => [x.count, x.last])).toEqual([[3, "error 3"], [1, "bye"], [1, "ok"]]);
    expect(g[0].level).toBe("error");
  });
});
