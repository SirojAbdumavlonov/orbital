import { describe, expect, it } from "vitest";
import { comboLabel, comboOf, comboProblem, readKeymap, SHORTCUTS } from "./keymap";

const ev = (k: Partial<KeyboardEvent>) => ({ metaKey: false, ctrlKey: false, altKey: false, shiftKey: false, key: "", code: "", ...k }) as KeyboardEvent;

describe("shortcuts", () => {
  it("reads a combination whatever the keyboard's language", () => {
    expect(comboOf(ev({ metaKey: true, key: "k", code: "KeyK" }), true)).toBe("Mod+K");
    expect(comboOf(ev({ metaKey: true, key: "л", code: "KeyK" }), true)).toBe("Mod+K");
    expect(comboOf(ev({ ctrlKey: true, shiftKey: true, key: "S", code: "KeyS" }), false)).toBe("Mod+Shift+S");
    expect(comboOf(ev({ metaKey: true, ctrlKey: true, key: "s", code: "KeyS" }), true)).toBe("Mod+Ctrl+S");
    expect(comboOf(ev({ altKey: true, key: "ArrowLeft", code: "ArrowLeft" }), false)).toBe("Alt+ArrowLeft");
    expect(comboOf(ev({ altKey: true, key: "˚", code: "KeyK" }), true)).toBe("Alt+K");
    expect(comboOf(ev({ metaKey: true, key: "Meta", code: "MetaLeft" }), true)).toBeNull();
  });
  it("writes it as the platform does", () => {
    expect(comboLabel("Mod+Ctrl+S", true)).toBe("⌃⌘S");
    expect(comboLabel("Mod+Shift+ArrowUp", false)).toBe("Ctrl+Shift+↑");
  });
  it("has no two defaults alike, none of them taken", () => {
    for (const mac of [true, false]) {
      const map = readKeymap(null, mac);
      for (const s of SHORTCUTS) expect(comboProblem(s.id, map[s.id], map, mac), s.id).toBeNull();
    }
  });
  it("refuses a bare key, a taken one and a duplicate", () => {
    const map = readKeymap(null, true);
    expect(comboProblem("pane", "Shift+K", map, true)).toMatch(/Hold/);
    expect(comboProblem("pane", "Mod+C", map, true)).toMatch(/already/);
    expect(comboProblem("pane", "Mod+K", map, true)).toMatch(/Command menu/);
    expect(comboProblem("pane", "Mod+J", map, true)).toBeNull();
  });
  it("keeps changes and drops nonsense", () => {
    const map = readKeymap('{"pane":"Mod+J","sidebar":"J","nope":"Mod+J","back":5}', true);
    expect(map.pane).toBe("Mod+J");
    expect(map.sidebar).toBe("Mod+Ctrl+S");
    expect(map.back).toBe("Mod+[");
    expect(readKeymap("{", true).pane).toBe("Mod+\\");
  });
});
