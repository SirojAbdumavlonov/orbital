import { describe, expect, it } from "vitest";
import { archiveName, byFile, isArchive, splitMatch, unpackFolder } from "./archives";

describe("archives", () => {
  it("knows an archive by its ending", () => {
    expect(["a.tar.gz", "A.ZIP", "log.gz", "x.tgz"].every(isArchive)).toBe(true);
    expect(["a.txt", ".zip", "gz", "a.zip.bak"].some(isArchive)).toBe(false);
  });
  it("unpacks into a folder that isn't there yet", () => {
    expect(unpackFolder("site.tar.gz", [])).toBe("site");
    expect(unpackFolder("site.v2.zip", ["site.v2"])).toBe("site.v2 copy");
  });
  it("never proposes a name that's taken", () => {
    expect(archiveName("site", ".tar.gz", [])).toBe("site.tar.gz");
    expect(archiveName("site", ".zip", ["site.zip", "site copy.zip"])).toBe("site copy 2.zip");
  });
});

describe("text matches", () => {
  it("splits a line around the match", () => {
    expect(splitMatch("  Listen 80;", "listen", false)).toEqual(["  ", "Listen", " 80;"]);
    expect(splitMatch("Listen 80;", "listen", true)).toBeNull();
    expect(splitMatch("x".repeat(100) + "needle", "needle", true)![0]).toBe("…" + "x".repeat(40));
  });
  it("groups by file", () => {
    expect(byFile([{ path: "/a", l: 1 }, { path: "/b", l: 1 }, { path: "/a", l: 2 }]).map(([p, l]) => [p, l.length])).toEqual([["/a", 2], ["/b", 1]]);
  });
});
