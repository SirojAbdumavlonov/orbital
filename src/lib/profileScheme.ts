import { create } from "zustand";
import { TERM_THEME_NAMES, type TermThemeName } from "./termThemes";

// A terminal colour scheme chosen for one server, over the one in Settings.
// Kept per server in localStorage (`orbital.profileScheme.<profile id>`), so it
// travels with the server in an export. Nothing secret.

const KEY = "orbital.profileScheme.";

/** Whether `v` names a scheme. Pure; tested. */
export function validScheme(v: unknown): v is TermThemeName {
  return typeof v === "string" && (TERM_THEME_NAMES as string[]).includes(v);
}

export function schemeFor(profileId: string): TermThemeName | null {
  try {
    const v = localStorage.getItem(KEY + profileId);
    return validScheme(v) ? v : null;
  } catch {
    return null;
  }
}

const useRev = create<{ rev: number }>(() => ({ rev: 0 }));

/** Sets or (with null) clears a server's scheme; open terminals follow at once. */
export function setSchemeFor(profileId: string, name: TermThemeName | null) {
  try {
    if (name) localStorage.setItem(KEY + profileId, name);
    else localStorage.removeItem(KEY + profileId);
  } catch { /* not remembered */ }
  useRev.setState((s) => ({ rev: s.rev + 1 }));
}

/** The scheme to draw a server's terminals in: its own when set, else the Settings one. */
export function useTerminalScheme(profileId: string | undefined, general: TermThemeName): TermThemeName {
  useRev((s) => s.rev);
  return (profileId && schemeFor(profileId)) || general;
}
