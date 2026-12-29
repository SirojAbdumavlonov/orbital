// macOS or Windows (or Linux): shortcuts, wording and window chrome differ.

import { isShortcut, shortcutLabel } from "./keymap";
import { isMac, isWindows } from "./os";

export { isMac, isWindows };

/** The command key is down: ⌘ on macOS, Ctrl elsewhere. */
export const mod = (e: { metaKey: boolean; ctrlKey: boolean }) => (isMac ? e.metaKey : e.ctrlKey);

const fixed = isMac
  ? { delete: "⌘⌫", copy: "⌘C", paste: "⌘V", zoomIn: "⌘+", zoomOut: "⌘−", zoomReset: "⌘0", moveHere: "⌥⌘V", duplicate: "⌘D" }
  : { delete: "Delete", copy: "Ctrl+C", paste: "Ctrl+V", zoomIn: "Ctrl++", zoomOut: "Ctrl+−", zoomReset: "Ctrl+0", moveHere: "Ctrl+Alt+V", duplicate: "Ctrl+D" };

/** Shortcut labels as each platform writes them, with the user's changes (Settings → Shortcuts). */
export const KEYS = {
  ...fixed,
  get commandMenu() { return shortcutLabel("commandMenu"); },
  get back() { return shortcutLabel("back"); },
  get forward() { return shortcutLabel("forward"); },
  get newServer() { return shortcutLabel("newServer"); },
  get sidebar() { return shortcutLabel("sidebar"); },
  get pane() { return shortcutLabel("pane"); },
  get shortcuts() { return shortcutLabel("shortcuts"); },
  get gotoFolder() { return shortcutLabel("gotoFolder"); },
  get newTerminal() { return shortcutLabel("newTerminal"); },
  get termFull() { return shortcutLabel("termFull"); },
  get commands() { return shortcutLabel("commands"); },
  get prevCommand() { return shortcutLabel("prevCommand"); },
  get nextCommand() { return shortcutLabel("nextCommand"); },
};

/** Back (-1) or forward (1); 0 for anything else. */
export const navKey = (e: KeyboardEvent): -1 | 0 | 1 => (isShortcut(e, "back") ? -1 : isShortcut(e, "forward") ? 1 : 0);

/** Running as the desktop app (Tauri), not in a plain browser (`npm run demo`). */
export const isApp = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window && !import.meta.env.VITE_DEMO;

/** The public browser demo (`npm run demo:build`): no app prompts, and a note that the servers are made up. */
export const isDemoSite = !!import.meta.env.VITE_DEMO && import.meta.env.PROD;

/**
 * Set once at startup so the stylesheet can follow the platform (window buttons, title bar).
 * In a browser there are no window buttons to leave room for, whatever the computer.
 */
export function markPlatform() {
  document.documentElement.dataset.platform = !isApp ? "web" : isMac ? "mac" : isWindows ? "windows" : "linux";
}
