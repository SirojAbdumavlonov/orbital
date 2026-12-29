import { describe, expect, it } from "vitest";
import { exportSettings, lookFor, parseSettingsFile, useSettings } from "./settings";

describe("preferences file", () => {
  it("loads back exactly what was exported", () => {
    const st = { ...useSettings.getState(), theme: "dark" as const, terminalCursor: "bar" as const, editorTabSize: 2, motion: "reduce" as const };
    const { values, skipped } = parseSettingsFile(exportSettings(st, "1.19.0"));
    expect(skipped).toBe(0);
    expect(values).toMatchObject({ theme: "dark", terminalCursor: "bar", editorTabSize: 2, motion: "reduce" });
    expect(values).not.toHaveProperty("set");
  });
  it("leaves out unknown names, wrong types and values outside a choice or range", () => {
    const file = JSON.stringify({ kind: "orbital-settings", settings: {
      theme: "purple", editorTabSize: 3, uiZoom: 9, terminalFontSize: "13", accent: "nope", futureThing: true,
      thresholds: { diskWarn: -1 }, density: "compact", editorFontSize: 15,
    } });
    const { values, skipped } = parseSettingsFile(file);
    expect(values).toEqual({ density: "compact", editorFontSize: 15 });
    expect(skipped).toBe(7);
  });
  it("refuses a file that isn't one", () => {
    expect(() => parseSettingsFile("not json")).toThrow(/isn't JSON/);
    expect(() => parseSettingsFile('{"theme":"dark"}')).toThrow(/isn't an Orbital preferences file/);
  });
});

describe("the look for preferences saved before Mono", () => {
  it("is Mono, unless a dark style was picked by hand", () => {
    expect(useSettings.getState().look).toBe("mono");
    expect(lookFor({ darkStyle: "orbital" })).toEqual({});
    expect(lookFor({})).toEqual({});
    expect(lookFor({ darkStyle: "nord" })).toEqual({ look: "orbital" });
    expect(lookFor({ darkStyle: "nord", look: "mono" })).toEqual({});
  });
});
