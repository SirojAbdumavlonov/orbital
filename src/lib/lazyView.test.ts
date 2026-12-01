import { describe, expect, it } from "vitest";
import { renewOnFailure } from "./lazyView";

describe("loading again after a failure", () => {
  it("keeps the same value until it fails, then uses a new one each time", () => {
    const fails: (() => void)[] = [];
    let n = 0;
    const current = renewOnFailure((failed) => { fails.push(failed); return ++n; });
    expect([current(), current()]).toEqual([1, 1]);
    fails[0]();
    expect([current(), current()]).toEqual([2, 2]);
    fails[1]();
    expect(current()).toBe(3);
  });
});
