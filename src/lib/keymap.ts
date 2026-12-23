import { create } from "zustand";
import { isMac } from "./os";

// Keyboard shortcuts and the user's changes to them. A combination is written
// "Mod+Shift+K": Mod is ⌘ on macOS and Ctrl elsewhere; Ctrl exists on its own only
// on macOS. The changes are kept on this computer. Reading and writing
// combinations is pure and tested.

export type ShortcutId =
  | "commandMenu" | "newServer" | "back" | "forward" | "sidebar" | "pane" | "shortcuts" | "gotoFolder"
  | "newTerminal" | "termFull" | "commands" | "prevCommand" | "nextCommand";

interface Shortcut { id: ShortcutId; title: string; mac: string; other: string }

export const SHORTCUTS: Shortcut[] = [
  { id: "commandMenu", title: "Command menu", mac: "Mod+K", other: "Mod+K" },
  { id: "newServer", title: "Add a server", mac: "Mod+N", other: "Mod+N" },
  { id: "back", title: "Back", mac: "Mod+[", other: "Alt+ArrowLeft" },
  { id: "forward", title: "Forward", mac: "Mod+]", other: "Alt+ArrowRight" },
  { id: "sidebar", title: "Show or hide the sidebar", mac: "Mod+Ctrl+S", other: "Mod+Shift+S" },
  { id: "pane", title: "Show or hide the right-hand pane", mac: "Mod+\\", other: "Mod+\\" },
  { id: "gotoFolder", title: "Files: go to a folder", mac: "Mod+Shift+G", other: "Mod+Shift+G" },
  { id: "newTerminal", title: "New terminal on this server", mac: "Mod+T", other: "Mod+Shift+T" },
  { id: "termFull", title: "Terminal: full screen", mac: "Mod+Shift+Enter", other: "Mod+Shift+Enter" },
  { id: "commands", title: "Terminal: commands that ran", mac: "Mod+Shift+H", other: "Mod+Shift+H" },
  { id: "prevCommand", title: "Terminal: previous command", mac: "Mod+ArrowUp", other: "Mod+Shift+ArrowUp" },
  { id: "nextCommand", title: "Terminal: next command", mac: "Mod+ArrowDown", other: "Mod+Shift+ArrowDown" },
  { id: "shortcuts", title: "List of shortcuts", mac: "Mod+/", other: "Mod+/" },
];

const CODES: Record<string, string> = { BracketLeft: "[", BracketRight: "]", Backslash: "\\", Slash: "/", Period: ".", Comma: ",", Semicolon: ";", Quote: "'", Backquote: "`", Minus: "-", Equal: "=", Space: "Space" };
type Keys = Pick<KeyboardEvent, "key" | "code" | "metaKey" | "ctrlKey" | "altKey" | "shiftKey">;

/** The key pressed, whatever the keyboard's language: on a Russian layout ⌘K arrives as ⌘Л. */
function keyName(e: Keys): string | null {
  if (["Meta", "Control", "Alt", "Shift", "AltGraph", "CapsLock", "Dead", "Unidentified"].includes(e.key) && !e.code) return null;
  if (["Meta", "Control", "Alt", "Shift", "AltGraph", "CapsLock"].includes(e.key)) return null;
  const plain = /^[!-~]$/.test(e.key);
  if (plain && !e.altKey && (/[a-z]/i.test(e.key) || !e.shiftKey)) return e.key.toUpperCase();
  const c = e.code ?? "";
  if (/^Key[A-Z]$/.test(c)) return c.slice(3);
  if (/^Digit\d$/.test(c)) return c.slice(5);
  if (CODES[c]) return CODES[c];
  return e.key.length > 1 ? e.key : plain ? e.key.toUpperCase() : null;
}

/** The combination an event holds, or null for a modifier on its own. */
export function comboOf(e: Keys, mac = isMac): string | null {
  const k = keyName(e);
  if (!k) return null;
  const parts = mac ? [e.metaKey && "Mod", e.ctrlKey && "Ctrl"] : [e.ctrlKey && "Mod", e.metaKey && "Meta"];
  return [...parts, e.altKey && "Alt", e.shiftKey && "Shift", k].filter(Boolean).join("+");
}

const norm = (c: string) => { const p = c.split("+"); return [...["Mod", "Ctrl", "Meta", "Alt", "Shift"].filter((m) => p.slice(0, -1).includes(m)), p[p.length - 1]].join("+"); };

const ARROWS: Record<string, string> = { ArrowUp: "↑", ArrowDown: "↓", ArrowLeft: "←", ArrowRight: "→" };
/** As the platform writes it: ⇧⌘K, Ctrl+Shift+K. */
export function comboLabel(combo: string, mac = isMac): string {
  const p = combo.split("+");
  const key = ARROWS[p[p.length - 1]] ?? p[p.length - 1];
  const has = (m: string) => p.slice(0, -1).includes(m);
  if (mac) return `${has("Ctrl") ? "⌃" : ""}${has("Alt") ? "⌥" : ""}${has("Shift") ? "⇧" : ""}${has("Mod") ? "⌘" : ""}${key}`;
  return [has("Mod") && "Ctrl", has("Meta") && "Win", has("Alt") && "Alt", has("Shift") && "Shift", key].filter(Boolean).join("+");
}

/** Taken by the system, the editor or text fields, so a shortcut there would break something. */
const RESERVED = ["A", "C", "V", "X", "Z", "Q", "W", "F", "S", "0", "=", "-"].map((k) => `Mod+${k}`).concat("Mod+Shift+Z", "Mod+H", "Mod+M", "Mod+,");

/** Why a combination can't be used for `id`; null when it can. */
export function comboProblem(id: ShortcutId, combo: string, now: Record<ShortcutId, string>, mac = isMac): string | null {
  const p = combo.split("+");
  const mods = p.slice(0, -1);
  if (!mods.some((m) => m === "Mod" || m === "Ctrl" || m === "Alt")) return `Hold ${mac ? "⌘, ⌃ or ⌥" : "Ctrl or Alt"} with it.`;
  if (RESERVED.includes(combo) || (!mac && (combo === "Mod+Shift+C" || combo === "Mod+Shift+V" || combo === "Mod+Shift+F"))) return `${comboLabel(combo, mac)} already does something else everywhere.`;
  const other = SHORTCUTS.find((s) => s.id !== id && now[s.id] === combo);
  return other ? `${comboLabel(combo, mac)} is “${other.title}”. Change that one first.` : null;
}

/** Defaults with the saved changes over them; anything unknown or malformed is dropped. */
export function readKeymap(raw: string | null, mac = isMac): Record<ShortcutId, string> {
  const map = Object.fromEntries(SHORTCUTS.map((s) => [s.id, norm(mac ? s.mac : s.other)])) as Record<ShortcutId, string>;
  try {
    const saved = JSON.parse(raw ?? "{}") as Record<string, unknown>;
    for (const s of SHORTCUTS) {
      const c = saved?.[s.id];
      if (typeof c === "string" && /^((Mod|Ctrl|Meta|Alt|Shift)\+)+([!-~]|[A-Z][A-Za-z0-9]{1,15})$/.test(c)) map[s.id] = norm(c);
    }
  } catch { /* the defaults */ }
  return map;
}

const STORE = "orbital.shortcuts";
function load(): Record<ShortcutId, string> {
  try { return readKeymap(localStorage.getItem(STORE)); } catch { return readKeymap(null); }
}

export const useKeymap = create<{ map: Record<ShortcutId, string>; set(id: ShortcutId, combo: string | null): void; reset(): void }>((set, get) => ({
  map: load(),
  // `null` goes back to the default.
  set(id, combo) {
    const map = { ...get().map, [id]: combo ?? readKeymap(null)[id] };
    const plain = readKeymap(null);
    localStorage.setItem(STORE, JSON.stringify(Object.fromEntries(SHORTCUTS.filter((s) => map[s.id] !== plain[s.id]).map((s) => [s.id, map[s.id]]))));
    set({ map });
  },
  reset() {
    localStorage.removeItem(STORE);
    set({ map: readKeymap(null) });
  },
}));
// Another window changed them.
if (typeof window !== "undefined" && typeof window.addEventListener === "function") window.addEventListener("storage", (e) => { if (e.key === STORE) useKeymap.setState({ map: load() }); });

/** While Settings waits for a new combination, no shortcut runs. */
export const capture = { on: false };

export const isShortcut = (e: Keys, id: ShortcutId): boolean => !capture.on && comboOf(e) === useKeymap.getState().map[id];
export const shortcutLabel = (id: ShortcutId): string => comboLabel(useKeymap.getState().map[id]);

/** Keys the shell needs: with a terminal focused only ⌘ combinations, or Ctrl+Shift ones elsewhere, are Orbital's. */
export const shellKey = (e: Keys & { target: EventTarget | null }): boolean =>
  !!(e.target as Element | null)?.closest?.(".xterm") && !(isMac ? e.metaKey : e.ctrlKey && e.shiftKey);
