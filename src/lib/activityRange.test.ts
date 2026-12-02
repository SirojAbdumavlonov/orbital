import { describe, expect, it } from "vitest";
import { activityBounds } from "./activityRange";

const now = new Date("2026-12-03T10:30:00Z");

describe("activity time range", () => {
  it("quick choices count back from now", () => {
    expect(activityBounds("hour", "", "", now)).toEqual({ since: "2026-12-03T09:30:00.000Z" });
    expect(activityBounds("week", "", "", now).since).toBe("2026-11-26T10:30:00.000Z");
    expect(activityBounds("any", "", "", now)).toEqual({});
  });
  it("today starts at this computer's midnight", () => {
    const since = new Date(activityBounds("today", "", "", now).since!);
    expect(since.getHours()).toBe(0);
    expect(since.getTime()).toBeLessThanOrEqual(now.getTime());
  });
  it("custom dates and times are local, either end may be left out", () => {
    const b = activityBounds("custom", "2026-12-01T08:00", "2026-12-02T18:00", now);
    expect(new Date(b.since!).getTime()).toBe(new Date("2026-12-01T08:00").getTime());
    expect(new Date(b.until!).getTime()).toBe(new Date("2026-12-02T18:00").getTime());
    expect(activityBounds("custom", "", "2026-12-02T18:00", now).since).toBeUndefined();
    expect(activityBounds("custom", "nonsense", "", now)).toEqual({ since: undefined, until: undefined });
  });
});
