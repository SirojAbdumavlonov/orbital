import { describe, expect, it } from "vitest";
import type { Profile, Snippet, TeamItem, TeamItemStatus } from "./api";
import { canManage, rolesFor, shareable, splitItems } from "./teams";

const item = (status: TeamItemStatus, localId: string | null = null): TeamItem => ({ id: status, kind: "server", rev: 1, status, localId, name: "web", detail: "d", sudo: false, localDetail: null, by: null });

describe("teams", () => {
  it("lets admins manage only those below them", () => {
    expect(canManage("member")).toBe(false);
    expect(canManage("admin")).toBe(true);
    expect(canManage("admin", "member")).toBe(true);
    expect(canManage("admin", "admin")).toBe(false);
    expect(canManage("owner", "owner")).toBe(true);
    expect(rolesFor("admin")).toEqual(["viewer", "member"]);
    expect(rolesFor("owner")).toContain("owner");
  });
  it("separates what needs a decision", () => {
    const { review, shared } = splitItems(["new", "changed", "removed", "edited", "same"].map((s) => item(s as TeamItemStatus)));
    expect(review.map((i) => i.status)).toEqual(["new", "changed", "removed"]);
    expect(shared.map((i) => i.status)).toEqual(["edited", "same"]);
  });
  it("offers SSH servers and snippets that aren't shared yet", () => {
    const p = (id: string, protocol: string) => ({ id, name: id, username: "u", host: "example.com", port: 22, protocol }) as unknown as Profile;
    const s = { id: "s1", name: "Disk", command: "df -h\nuptime" } as unknown as Snippet;
    expect(shareable([p("a", "sftp"), p("b", "s3"), p("c", "sftp")], [s], [item("same", "c")]).map((o) => o.key)).toEqual(["server:a", "snippet:s1"]);
    expect(shareable([p("c", "sftp")], [], [item("removed", "c")]).map((o) => o.key)).toEqual(["server:c"]);
  });
});
