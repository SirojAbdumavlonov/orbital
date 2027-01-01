import { describe, expect, it } from "vitest";
import { altArrow, clipboardKey } from "./termClipboard";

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

describe("Alt with an arrow", () => {
  const press = (k: string, more = {}) => ({ key: k, altKey: true, ctrlKey: false, shiftKey: false, metaKey: false, ...more });
  it("moves by a word, as shells expect it on each system", () => {
    expect(altArrow(press("ArrowLeft"), "mac")).toBe("\x1bb");
    expect(altArrow(press("ArrowRight"), "mac")).toBe("\x1bf");
    expect(altArrow(press("ArrowUp"), "mac")).toBeNull();
    expect(altArrow(press("ArrowLeft"), "linux")).toBe("\x1b[1;5D");
    expect(altArrow(press("ArrowDown"), "windows")).toBe("\x1b[1;5B");
  });
  it("leaves every other combination to the terminal", () => {
    expect(altArrow(press("ArrowLeft", { altKey: false }), "mac")).toBeNull();
    expect(altArrow(press("ArrowLeft", { shiftKey: true }), "linux")).toBeNull();
    expect(altArrow(press("b"), "mac")).toBeNull();
  });
});
