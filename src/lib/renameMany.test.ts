import { describe, expect, it } from "vitest";
import { newNames, NO_RULE, renameSteps } from "./renameMany";

describe("renaming several files", () => {
  it("replaces, adds and counts, keeping the ending", () => {
    const r = newNames(["IMG_1.jpg", "IMG_2.jpg"], { ...NO_RULE, find: "IMG_", replace: "trip-" }, []);
    expect(r.map((x) => x.to)).toEqual(["trip-1.jpg", "trip-2.jpg"]);
    expect(newNames(["a.tar.gz", ".env", "b"], { ...NO_RULE, after: "-old" }, []).map((x) => x.to)).toEqual(["a-old.tar.gz", ".env-old", "b-old"]);
    expect(newNames(Array(10).fill(0).map((_, i) => `x${i}`), { ...NO_RULE, before: "{n}-" }, [])[0].to).toBe("01-x0");
  });
  it("sees names that clash", () => {
    const r = newNames(["a1", "a2"], { ...NO_RULE, find: "1", replace: "2" }, ["a1", "a2"]);
    expect(r[0].problem).toBe("Two files would get this name");
    expect(newNames(["a"], { ...NO_RULE, after: "b" }, ["a", "ab"])[0].problem).toBe("Already in this folder");
    expect(newNames(["a"], { ...NO_RULE, find: "a", replace: "x/y" }, [])[0].problem).toBe("A name can't contain /");
    expect(newNames(["a"], { ...NO_RULE, find: "a" }, [])[0].problem).toBe("Empty name");
    // A name another one of them is giving up is free.
    expect(newNames(["1", "11"], { ...NO_RULE, before: "1" }, ["1", "11"]).every((x) => !x.problem)).toBe(true);
  });
  it("never renames onto a name still in use", () => {
    const run = (list: { from: string; to: string }[]) => {
      const files = new Map(list.map((l) => [l.from, l.from]));
      for (const [a, b] of renameSteps(list, [...files.keys()])) {
        expect(files.has(b)).toBe(false);
        files.set(b, files.get(a)!);
        files.delete(a);
      }
      for (const l of list) expect(files.get(l.to)).toBe(l.from);
    };
    run([{ from: "a", to: "b" }, { from: "b", to: "c" }, { from: "c", to: "d" }]);
    run([{ from: "a", to: "b" }, { from: "b", to: "a" }, { from: "c", to: "c" }]);
    run([{ from: "a", to: "b" }, { from: "b", to: "c" }, { from: "c", to: "a" }, { from: "x", to: "y" }]);
  });
});
