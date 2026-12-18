import { describe, expect, it } from "vitest";
import page from "../views/SettingsView.tsx?raw";
import { SETTINGS, settingMatches } from "./settingsSearch";

/** Section and title of each row in the page's source, in order. */
function rowsOnPage(): string[] {
  const out: string[] = [];
  let section = "";
  for (const m of page.matchAll(/settings-title">([^<{]+)<|<Row\s+title=(?:"([^"]+)"|\{isMac \? "([^"]+)")|<b>(Also send alerts to|Shared credentials|Your own highlight words)<\/b>/g)) {
    if (m[1]) section = m[1];
    else out.push(`${section}: ${m[2] ?? m[3] ?? m[4]}`);
  }
  return out;
}

describe("finding a setting", () => {
  it("lists every setting on the page for ⌘K", () => {
    const listed = SETTINGS.map((s) => `${s.section}: ${s.title}`);
    expect(new Set(listed).size).toBe(listed.length);
    expect([...listed].sort()).toEqual(rowsOnPage().sort());
  });
  it("finds by name, explanation, section and other words", () => {
    const row = (q: string) => settingMatches(q, "Terminal", "Show typing at once What you type appears immediately");
    expect(row("typing")).toBe(true);
    expect(row("IMMEDIATELY once")).toBe(true);
    expect(row("terminal typing")).toBe(true);
    expect(row("lag")).toBe(true);
    expect(row("typing minimap")).toBe(false);
    expect(row("  ")).toBe(true);
  });
  it("leads to AI setup when there is no model to choose yet", () => {
    expect(settingMatches("ai explanations model", "AI explanations", "AI provider Set up")).toBe(true);
  });
  it("tells the two font sizes apart", () => {
    expect(settingMatches("editor font size", "Editor", "Font size Or ⌘+ in the editor")).toBe(true);
    expect(settingMatches("editor font size", "Terminal", "Font size Or ⌘+ in a terminal")).toBe(false);
  });
});
