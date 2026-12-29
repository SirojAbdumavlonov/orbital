import { describe, expect, it } from "vitest";
import type { FileEntry } from "./api";
import { FolderCache, nextSort, pickOnClick, rowsInView, sortFiles, stepTo, typedMatch } from "./fileList";

const f = (name: string, size = 0, mtime = 0, kind = "file") => ({ name, path: `/x/${name}`, size, mtime, kind } as FileEntry);
const names = (l: FileEntry[]) => l.map((e) => e.name).join(" ");

describe("file list", () => {
  it("sorts by name, size and date with folders first", () => {
    const l = [f("b10", 5, 3), f("b2", 9, 1), f("dir", 4096, 2, "dir"), f("A", 9, 2)];
    expect(names(sortFiles(l, "name", false))).toBe("dir A b2 b10");
    expect(names(sortFiles(l, "name", true))).toBe("dir b10 b2 A");
    expect(names(sortFiles(l, "size", true))).toBe("dir A b2 b10");
    expect(names(sortFiles(l, "date", true))).toBe("dir b10 A b2");
  });
  it("uses measured folder sizes, never a folder's own few bytes", () => {
    const l = [f("a", 4096, 0, "dir"), f("b", 4096, 0, "dir"), f("c", 9999, 0, "dir")];
    expect(names(sortFiles(l, "size", true, new Map([["/x/b", 700], ["/x/a", 20]])))).toBe("b a c");
  });
  it("starts with the biggest or newest, then turns around", () => {
    expect(nextSort({ key: "name", desc: false }, "size")).toEqual({ key: "size", desc: true });
    expect(nextSort({ key: "size", desc: true }, "size")).toEqual({ key: "size", desc: false });
    expect(nextSort({ key: "size", desc: true }, "name")).toEqual({ key: "name", desc: false });
  });
  it("picks one, one more, and a range either way", () => {
    const o = ["a", "b", "c", "d"], none = { add: false, range: false };
    expect(pickOnClick(o, ["a", "b"], "a", "c", none)).toEqual(["c"]);
    expect(pickOnClick(o, ["a"], "a", "c", { add: true, range: false })).toEqual(["a", "c"]);
    expect(pickOnClick(o, ["a", "c"], "c", "c", { add: true, range: false })).toEqual(["a"]);
    expect(pickOnClick(o, ["c"], "c", "a", { add: false, range: true })).toEqual(["a", "b", "c"]);
    // The anchor went away with a filter.
    expect(pickOnClick(o, ["z"], "z", "b", { add: false, range: true })).toEqual(["b"]);
  });
  it("steps through rows and stops at the ends", () => {
    expect(stepTo(["a", "b"], null, 1)).toBe("a");
    expect(stepTo(["a", "b"], null, -1)).toBe("b");
    expect(stepTo(["a", "b"], "b", 1)).toBe("b");
    expect(stepTo([], null, 1)).toBeNull();
  });
  it("finds a name by its first letters", () => {
    const l = [f("apps"), f("backup.sh"), f("Bin")];
    expect(typedMatch(l, null, "b")).toBe("/x/backup.sh");
    expect(typedMatch(l, "/x/backup.sh", "b")).toBe("/x/Bin");
    expect(typedMatch(l, "/x/Bin", "b")).toBe("/x/backup.sh");
    expect(typedMatch(l, "/x/backup.sh", "ba")).toBe("/x/backup.sh");
    expect(typedMatch(l, null, "zz")).toBeNull();
  });
  it("draws only the rows in view of a long list", () => {
    expect(rowsInView(200, 33, 5000, 600)).toEqual({ from: 0, to: 200 });
    const r = rowsInView(10_000, 30, 3000, 600);
    expect(r).toEqual({ from: 88, to: 132 });
    expect(rowsInView(10_000, 0, 0, 600)).toEqual({ from: 0, to: 10_000 });
    // Scrolled far down in a folder that is shorter now.
    expect(rowsInView(400, 30, 90_000, 600).from).toBeLessThan(400);
  });
  it("keeps the folders seen last", () => {
    const c = new FolderCache(2);
    c.set("s", "/a", []); c.set("s", "/b", []); c.set("s", "/a", [f("n")]); c.set("s", "/c", []);
    expect(c.get("s", "/b")).toBeUndefined();
    expect(c.get("s", "/a")).toHaveLength(1);
    expect(c.get("t", "/a")).toBeUndefined();
  });
});
