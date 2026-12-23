import { useEffect } from "react";
import { SavedPlace, useStore } from "../store";
import type { TermLaunch } from "./api";
import { autoConnectFor, placesToReopen } from "./autoConnect";
import { useSettings } from "./settings";

// Reopen the servers that were open when Orbital closed (Settings → Starting
// Orbital). Where you were in each (tab, folder, tool tabs) and which one was
// in front are kept on this computer; nothing secret is stored.

const KEY = "orbital.lastSession";

interface Saved {
  places: SavedPlace[];
  active: string | null;
}

/** What to remember: every connected server (in sidebar order of opening), and the one in front. */
export function snapshot(): Saved {
  const st = useStore.getState();
  const places = st.order
    .map((id) => st.sessions[id])
    .filter((s) => s && !s.lost)
    .map((s) => ({
      profileId: s.profile.id, tab: s.tab, cwd: s.cwd, toolTabs: s.toolTabs,
      terminals: s.terminals.slice(0, MAX_TERMINALS).map((t) => ({ cwd: t.cwd, root: t.root, launch: t.launch })),
      files: s.files.slice(0, MAX_FILES).map((f) => f.path),
      activeFile: s.activeFile,
    }));
  const active = st.active ? st.sessions[st.active]?.profile.id ?? null : null;
  return { places, active };
}

const MAX_TERMINALS = 8;
const MAX_FILES = 10;

/** The window part of a saved tmux terminal, if it is well formed. */
export const tmuxWindow = (l: { window?: unknown; name?: unknown }) =>
  Number.isInteger(l.window) && (l.window as number) >= 0 ? { window: l.window as number, ...(typeof l.name === "string" ? { name: l.name.slice(0, 80) } : {}) } : {};

/** What a saved place may hold when read back: wrong types are dropped, lists are capped. Pure; tested. */
export function cleanPlace(p: any): SavedPlace {
  const launch = (l: any): TermLaunch | undefined =>
    l?.kind === "shell" || l?.kind === "mosh" ? { kind: l.kind }
      : l?.kind === "tmux" && typeof l.session === "string" && /^[A-Za-z0-9_.-]{1,64}$/.test(l.session) ? { kind: "tmux", session: l.session, ...tmuxWindow(l) }
      : undefined; // container shells aren't reopened: the container may be gone
  const terminals = (Array.isArray(p.terminals) ? p.terminals : [])
    .filter((t: any) => t && t.launch?.kind !== "container")
    .slice(0, MAX_TERMINALS)
    .map((t: any) => ({ cwd: typeof t.cwd === "string" ? t.cwd : null, root: t.root === true, launch: launch(t.launch) }));
  const files = (Array.isArray(p.files) ? p.files : []).filter((f: unknown) => typeof f === "string" && f.startsWith("/")).slice(0, MAX_FILES);
  return {
    profileId: p.profileId, tab: p.tab, cwd: typeof p.cwd === "string" ? p.cwd : "", toolTabs: Array.isArray(p.toolTabs) ? p.toolTabs.filter((x: unknown) => typeof x === "string") : [],
    terminals, files, activeFile: typeof p.activeFile === "string" ? p.activeFile : null,
  };
}

export function readSaved(): Saved | null {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? "null");
    if (!v || !Array.isArray(v.places)) return null;
    const places = v.places.filter((p: any) => p && typeof p.profileId === "string" && typeof p.tab === "string");
    return { places: places.map(cleanPlace), active: typeof v.active === "string" ? v.active : null };
  } catch {
    return null;
  }
}

/**
 * Mounted once in App, after the server list has loaded: reopens the saved
 * servers (when the setting is on), then keeps the record up to date.
 * Saving starts only after the restore, so an empty start never wipes it.
 */
export function useSessionRestore(profilesLoaded: boolean) {
  useEffect(() => {
    if (!profilesLoaded) return;
    let unsub = () => {};
    let timer: number | undefined;
    const save = () => {
      clearTimeout(timer);
      timer = window.setTimeout(() => {
        try { localStorage.setItem(KEY, JSON.stringify(snapshot())); } catch { /* not remembered */ }
      }, 500);
    };
    void (async () => {
      const saved = readSaved();
      // Each server's own choice (its settings) beats the default in Settings.
      const reopen = saved ? placesToReopen(saved.places, autoConnectFor, useSettings.getState().restoreSession) : [];
      if (saved && reopen.length) {
        const skipped = await useStore.getState().restoreSessions(reopen, saved.active);
        if (skipped.length) {
          useStore.getState().toast({
            kind: "info",
            title: skipped.length === 1 ? `${skipped[0]} wasn't reopened` : `${skipped.length} servers weren't reopened`,
            body: `${skipped.join(", ")}: it needs you (a password or a new host key) or didn't answer. Click it in the sidebar to connect.`,
          });
        }
      }
      unsub = useStore.subscribe((st, prev) => {
        if (st.sessions !== prev.sessions || st.active !== prev.active || st.order !== prev.order) save();
      });
    })();
    return () => {
      unsub();
      clearTimeout(timer);
    };
  }, [profilesLoaded]);
}
