import { describe, expect, it } from "vitest";
import { clipboardKey } from "./termClipboard";

const key = (code: string, mods: string = "") => ({ code, ctrlKey: mods.includes("c"), shiftKey: mods.includes("s"), altKey: mods.includes("a"), metaKey: mods.includes("m") });

describe("terminal copy and paste keys", () => {
  it("leaves macOS to the system", () => {
    expect(clipboardKey(key("KeyC", "m"), "mac", true)).toBeNull();
    expect(clipboardKey(key("KeyV", "c"), "mac", false)).toBeNull();
  });
  it("copies with Ctrl+C only when something is selected", () => {
    expect(clipboardKey(key("KeyC", "c"), "windows", true)).toBe("copy");
    expect(clipboardKey(key("KeyC", "c"), "windows", false)).toBeNull();
    expect(clipboardKey(key("KeyC", "cs"), "linux", false)).toBe("copy");
  });
  it("pastes with Ctrl+V on Windows, Ctrl+Shift+V on both", () => {
    expect(clipboardKey(key("KeyV", "c"), "windows", false)).toBe("paste");
    expect(clipboardKey(key("KeyV", "c"), "linux", false)).toBeNull();
    expect(clipboardKey(key("KeyV", "cs"), "linux", false)).toBe("paste");
  });
  it("knows the Insert keys and leaves AltGr and plain typing alone", () => {
    expect(clipboardKey(key("Insert", "c"), "windows", true)).toBe("copy");
    expect(clipboardKey(key("Insert", "s"), "linux", false)).toBe("paste");
    expect(clipboardKey(key("KeyV", "ca"), "windows", false)).toBeNull();
    expect(clipboardKey(key("KeyC"), "windows", true)).toBeNull();
  });
});
