import { describe, expect, it } from "vitest";
import { setClock, withClock } from "./timeFormat";

describe("clock setting", () => {
  it("adds the hour cycle only when the caller didn't choose one", () => {
    expect(withClock(undefined, "system")).toBeUndefined();
    expect(withClock({ hour: "2-digit" }, "24")).toEqual({ hour: "2-digit", hourCycle: "h23" });
    expect(withClock(undefined, "12")).toEqual({ hourCycle: "h12" });
    expect(withClock({ hour12: false }, "12")).toEqual({ hour12: false });
  });
  it("changes how times read", () => {
    const d = new Date(2026, 0, 2, 15, 4);
    setClock("24");
    expect(d.toLocaleTimeString("en-US", { hour: "2-digit", minute: "2-digit" })).toBe("15:04");
    setClock("12");
    expect(d.toLocaleTimeString("en-US", { hour: "2-digit", minute: "2-digit" })).toMatch(/03:04\sPM/);
    setClock("system");
    expect(d.toLocaleTimeString("en-US", { hour: "2-digit", minute: "2-digit" })).toMatch(/03:04\sPM/);
  });
});
