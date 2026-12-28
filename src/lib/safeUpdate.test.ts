import { describe, expect, it } from "vitest";
import type { SafeUpdate, UpdateData } from "./api";
import { askSubject, canGoBack, copySize, firstSkips, lastOf, reasonOf, updateOutcome, versionName } from "./safeUpdate";

const data = (path: string, over: Partial<UpdateData> = {}): UpdateData => ({ path, label: path, bytes: 1024, problem: null, sharedWith: [], ...over });
const update = (over: Partial<SafeUpdate> = {}): SafeUpdate => ({
  id: "a", project: "shop", service: "web", image: "shop:1", from: "1", to: "2", at: 10, skipped: [], stage: "done", events: [], log: "", bytes: 0, ...over,
});

describe("safe updates", () => {
  it("leaves out what can't be copied or belongs to others too", () => {
    const d = [data("/a"), data("/b", { problem: "no" }), data("/c", { sharedWith: ["blog"] })];
    expect(firstSkips(d)).toEqual(["/b", "/c"]);
  });
  it("needs room for the copies and some to spare", () => {
    const d = [data("/a", { bytes: 2 ** 30 }), data("/b", { bytes: 2 ** 30 }), data("/c", { bytes: null, problem: "no" })];
    expect(copySize({ data: d, free: 2 ** 31 }, [])).toEqual({ need: 2 ** 31, fits: false });
    expect(copySize({ data: d, free: 2 ** 31 }, ["/a"])).toEqual({ need: 2 ** 30, fits: true });
  });
  it("names a version by its number, else by its day", () => {
    expect(versionName({ version: "1.2", created: null })).toBe("1.2");
    expect(versionName({ version: null, created: "2026-01-02T00:00:00Z" })).toBe("2026-01-02");
    expect(versionName(null)).toBe(null);
  });
  it("finds the project's newest update", () => {
    expect(lastOf([update(), update({ id: "b", at: 20 }), update({ id: "c", at: 30, project: "x" })], "shop")?.id).toBe("b");
    expect(lastOf(null, "shop")).toBe(null);
  });
  it("says how it ended and why", () => {
    const u = update({ stage: "undone", events: [{ at: 1, phase: "back", detail: "web stopped again (exit 1)" }, { at: 2, phase: "restore", detail: "" }, { at: 3, phase: "undone", detail: "" }] });
    expect(reasonOf(u)).toBe("web stopped again (exit 1)");
    expect(updateOutcome(u, "forward")).toHaveProperty("failed");
    expect(updateOutcome(u, "back")).toBe("The old version is back");
    expect(canGoBack(u)).toBe(false);
    expect(canGoBack(update({ stage: "interrupted" }))).toBe(true);
    expect(askSubject(u).facts).toContainEqual(["What happened", "An update failed: web stopped again (exit 1)"]);
  });
});
