import type { Terminal } from "@xterm/xterm";
import { api } from "./api";
import { isApp, isMac, isWindows } from "./platform";

// Copy and paste in terminals on Windows and Linux. On macOS ⌘C and ⌘V are the
// system's and work by themselves; elsewhere the terminal takes Ctrl+C and
// Ctrl+V as control keys, so nothing would ever copy or paste.

export type TermOs = "mac" | "windows" | "linux";
export const termOs: TermOs = isMac ? "mac" : isWindows ? "windows" : "linux";

/**
 * What a key press means for the clipboard, as Windows Terminal and Linux
 * terminals do it. Keys are matched by their place on the keyboard (`code`),
 * so they work with a Russian or other non-Latin layout too. Pure; tested.
 */
export function clipboardKey(e: Pick<KeyboardEvent, "code" | "ctrlKey" | "shiftKey" | "altKey" | "metaKey">, os: TermOs, selected: boolean): "copy" | "paste" | null {
  if (os === "mac" || e.altKey || e.metaKey) return null;
  if (e.code === "Insert") return e.ctrlKey && !e.shiftKey ? "copy" : e.shiftKey && !e.ctrlKey ? "paste" : null;
  if (!e.ctrlKey) return null;
  // Ctrl+C with nothing selected still interrupts the running command.
  if (e.code === "KeyC") return e.shiftKey || selected ? "copy" : null;
  // On Linux, Ctrl+V stays the shell's (and vim's) own key.
  if (e.code === "KeyV") return e.shiftKey || os === "windows" ? "paste" : null;
  return null;
}

/** Copies text: the system clipboard first (the web view's can refuse silently), then the web view's. True when one took it. */
export async function copyText(text: string): Promise<boolean> {
  if (isApp) {
    try { if (await api.clipboardWrite(text)) return true; } catch { /* fall back */ }
  }
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

export function copySelection(term: Terminal) {
  const text = term.getSelection();
  if (!text) return;
  // The selection stays when nothing could be copied, so the user sees it didn't work.
  void copyText(text).then((ok) => { if (ok) term.clearSelection(); });
}

/** The app reads the clipboard itself: the web view would ask for permission first. */
export async function pasteInto(term: Terminal) {
  let text: string | null = null;
  try {
    text = isApp ? await api.clipboardText() : null;
    text ??= (await navigator.clipboard?.readText()) ?? null;
  } catch {
    return;
  }
  if (text) term.paste(text);
  term.focus();
}

/**
 * What Alt (Option) with an arrow sends: the keys shells know for moving by a
 * word. xterm.js did this itself until version 6. Pure; tested.
 */
export function altArrow(e: Pick<KeyboardEvent, "key" | "ctrlKey" | "shiftKey" | "altKey" | "metaKey">, os: TermOs): string | null {
  if (!e.altKey || e.ctrlKey || e.shiftKey || e.metaKey) return null;
  if (os === "mac") return e.key === "ArrowLeft" ? "\x1bb" : e.key === "ArrowRight" ? "\x1bf" : null;
  const end = ({ ArrowLeft: "D", ArrowRight: "C", ArrowUp: "A", ArrowDown: "B" } as Record<string, string>)[e.key];
  return end ? `\x1b[1;5${end}` : null;
}

/** Handles Alt with an arrow. True when it was one: the terminal must then ignore it. */
export function handleAltArrow(term: Terminal, e: KeyboardEvent): boolean {
  const keys = altArrow(e, termOs);
  if (!keys) return false;
  e.preventDefault();
  if (e.type === "keydown") term.input(keys);
  return true;
}

/** Handles a copy or paste key. True when it was one: the terminal must then ignore it. */
export function handleClipboardKey(term: Terminal, e: KeyboardEvent): boolean {
  const act = clipboardKey(e, termOs, term.hasSelection());
  if (!act) return false;
  // Otherwise the web view would paste a second time, or open its own tools.
  e.preventDefault();
  if (e.type === "keydown") {
    if (act === "copy") copySelection(term);
    else void pasteInto(term);
  }
  return true;
}
