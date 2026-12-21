import { api } from "./api";

// Several Orbital windows: the main one, and ones opened for a server or a
// tab (`open_window` in commands.rs). They share the engine, so a window
// "attached" to a server uses the same connection. What should happen once
// for the whole app (alerts, update checks, saving the open servers for next
// launch) runs only in the main window. Pure parts are tested.

export interface WindowStart {
  /** An open session to show (its id). */
  attach: string | null;
  /** A saved server to connect to (its profile id). */
  connect: string | null;
  /** The tab to start on. */
  tab: string | null;
  /** A page that is not a server's (Settings, Activity log, …) to open on. */
  page: GlobalPage | null;
}

/** The pages that can open in a window of their own. */
export const PAGES = ["activity", "knownHosts", "settings", "domains", "uptime", "snippets", "changes", "help", "handbook", "feedback", "recordings", "tls"] as const;
export type GlobalPage = (typeof PAGES)[number];

const ID = /^[A-Za-z0-9-]{1,64}$/;
const TAB = /^[A-Za-z0-9_:-]{1,64}$/;

/** What this window was opened for, from its address (`?attach=…&tab=…`). */
export function parseStart(search: string): WindowStart {
  const p = new URLSearchParams(search);
  const id = (k: string) => { const v = p.get(k); return v && ID.test(v) ? v : null; };
  const tab = p.get("tab");
  const page = p.get("page");
  return { attach: id("attach"), connect: id("connect"), tab: tab && TAB.test(tab) ? tab : null, page: (PAGES as readonly string[]).includes(page ?? "") ? (page as GlobalPage) : null };
}

export const start: WindowStart = typeof location === "undefined" ? { attach: null, connect: null, tab: null, page: null } : parseStart(location.search);

/** The first window: the one that runs alerts, update checks and session restore. */
export const isMainWindow = !start.attach && !start.connect && !start.page && !(typeof location !== "undefined" && new URLSearchParams(location.search).has("window"));

/** Opens this server (and tab) in a window of its own, on the same connection. */
export function openServerWindow(sessionId: string, tab: string | null, title: string, at?: { x: number; y: number }) {
  return api.openWindow({ attach: sessionId, tab, title: `${title} — Orbital`, at });
}

/** Opens a saved server in a new window, connecting there. */
export function openProfileWindow(profileId: string, title: string, at?: { x: number; y: number }) {
  return api.openWindow({ connect: profileId, title: `${title} — Orbital`, at });
}

/** Opens a page that is not a server's (Settings, Activity log, …) in a window of its own. */
export function openPageWindow(page: GlobalPage, title: string, at?: { x: number; y: number }) {
  return api.openWindow({ page, title: `${title} — Orbital`, at });
}

/** Opens a new, empty Orbital window: pick any server there, like a new browser window. */
export function openBlankWindow() {
  return api.openWindow({ title: "Orbital" });
}
