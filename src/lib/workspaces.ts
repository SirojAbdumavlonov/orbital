import { create } from "zustand";
import { tmuxWindow } from "./restore";
import type { TermLaunch } from "./api";
import { dock, keysOf, prune, type Layout } from "./termLayout";

// Workspaces: one place holding terminals from several servers, arranged the way you left
// them. A workspace remembers which server each terminal belongs to, its folder, whether it
// runs as root, what it runs (shell, tmux, container) and a start command, plus the split
// layout. Kept on this computer (localStorage `orbital.workspaces`); what the terminals
// showed is not kept. The functions below are pure and tested.

export interface WsTerm {
  key: string;
  /** The saved server (profile) this terminal belongs to. */
  profileId: string;
  title: string;
  cwd: string | null;
  root: boolean;
  launch?: TermLaunch;
  /** Typed into the shell once it is open. */
  startCmd?: string;
}

export interface Workspace {
  id: string;
  name: string;
  terms: WsTerm[];
  layout: Layout | null;
  active: string | null;
}

export const MAX_WORKSPACES = 30;
export const MAX_TERMS = 24;
export const MAX_NAME = 40;

export function cleanName(s: string): string {
  // eslint-disable-next-line no-control-regex
  return s.replace(/[\u0000-\u001f\u007f]/g, " ").trim().slice(0, MAX_NAME);
}

let seq = 0;
export const newKey = () => `w${Date.now().toString(36)}${(seq++).toString(36)}${Math.random().toString(36).slice(2, 5)}`;

/** Adds a terminal beside the one you are in (the first goes alone; the second to its right, later ones below it). */
export function addTerm(ws: Workspace, term: WsTerm): Workspace {
  if (ws.terms.length >= MAX_TERMS) return ws;
  const terms = [...ws.terms, term];
  const focus = ws.active && ws.terms.some((t) => t.key === ws.active) ? ws.active : ws.terms[ws.terms.length - 1]?.key ?? null;
  if (!focus) return { ...ws, terms, layout: null, active: term.key };
  const base = prune(ws.layout, ws.terms.map((t) => t.key));
  const shown = keysOf(base ?? { k: "pane", key: focus });
  const edge = shown.length < 2 ? "right" : "bottom";
  const layout = dock(base, term.key, shown.includes(focus) ? focus : shown[0], edge);
  return { ...ws, terms, layout, active: focus };
}

/** Takes a terminal out; what it covered goes to its neighbour. */
export function removeTerm(ws: Workspace, key: string): Workspace {
  const terms = ws.terms.filter((t) => t.key !== key);
  let layout = prune(ws.layout, terms.map((t) => t.key));
  if (layout && keysOf(layout).length < 2) layout = null;
  const shown = layout ? keysOf(layout) : [];
  const active = ws.active === key || !terms.some((t) => t.key === ws.active) ? (shown[0] ?? terms[terms.length - 1]?.key ?? null) : ws.active;
  return { ...ws, terms, layout, active };
}

export function renameTerm(ws: Workspace, key: string, title: string): Workspace {
  const t = cleanName(title);
  return t ? { ...ws, terms: ws.terms.map((x) => (x.key === key ? { ...x, title: t } : x)) } : ws;
}

/** The servers a workspace needs, once each, in the order they first appear. */
export function profilesOf(ws: Workspace): string[] {
  return [...new Set(ws.terms.map((t) => t.profileId))];
}

function okLayout(l: unknown, keys: Set<string>, depth = 0): l is Layout {
  if (!l || typeof l !== "object" || depth > 8) return false;
  const x = l as Record<string, unknown>;
  if (x.k === "pane") return typeof x.key === "string" && keys.has(x.key);
  return x.k === "split" && (x.dir === "row" || x.dir === "column") && typeof x.ratio === "number" && x.ratio > 0 && x.ratio < 1 && okLayout(x.a, keys, depth + 1) && okLayout(x.b, keys, depth + 1);
}

function okLaunch(l: unknown): TermLaunch | undefined {
  if (!l || typeof l !== "object") return undefined;
  const x = l as Record<string, unknown>;
  if (x.kind === "shell" || x.kind === "mosh") return { kind: x.kind };
  if (x.kind === "tmux" && typeof x.session === "string" && /^[\w.-]{1,60}$/.test(x.session)) return { kind: "tmux", session: x.session, ...tmuxWindow(x) };
  if (x.kind === "container" && typeof x.id === "string" && /^[\w.-]{1,128}$/.test(x.id)) return { kind: "container", id: x.id };
  return undefined;
}

/** Reads what localStorage held, keeping only well-formed workspaces (a damaged file never breaks the app). */
export function parseWorkspaces(raw: unknown): Workspace[] {
  if (!Array.isArray(raw)) return [];
  const out: Workspace[] = [];
  for (const r of raw) {
    const x = r as Record<string, unknown>;
    if (!x || typeof x.id !== "string" || typeof x.name !== "string" || !Array.isArray(x.terms)) continue;
    const terms: WsTerm[] = [];
    const seen = new Set<string>();
    for (const t of x.terms as Record<string, unknown>[]) {
      if (!t || typeof t.key !== "string" || typeof t.profileId !== "string" || typeof t.title !== "string" || seen.has(t.key)) continue;
      seen.add(t.key);
      const launch = okLaunch(t.launch);
      // eslint-disable-next-line no-control-regex
      const start = typeof t.startCmd === "string" ? t.startCmd.replace(/[\u0000-\u001f\u007f]/g, " ").trim().slice(0, 300) : "";
      terms.push({ key: t.key, profileId: t.profileId, title: t.title.slice(0, MAX_NAME), cwd: typeof t.cwd === "string" ? t.cwd : null, root: t.root === true, ...(launch ? { launch } : {}), ...(start ? { startCmd: start } : {}) });
      if (terms.length >= MAX_TERMS) break;
    }
    const keys = new Set(terms.map((t) => t.key));
    const layout = okLayout(x.layout, keys) && keysOf(x.layout as Layout).length >= 2 ? (x.layout as Layout) : null;
    const active = typeof x.active === "string" && keys.has(x.active) ? x.active : terms[0]?.key ?? null;
    out.push({ id: x.id, name: cleanName(x.name) || "Workspace", terms, layout: layout ? prune(layout, [...keys]) : null, active });
  }
  return out.slice(0, MAX_WORKSPACES);
}

const KEY = "orbital.workspaces";

function load(): Workspace[] {
  try { return parseWorkspaces(JSON.parse(localStorage.getItem(KEY) ?? "[]")); } catch { return []; }
}

interface State {
  list: Workspace[];
  /** Workspaces opened in this window: their terminals are running (in memory only). */
  opened: string[];
  open(id: string): void;
  create(name: string): string;
  rename(id: string, name: string): void;
  remove(id: string): void;
  /** Changes one workspace and keeps it. */
  update(id: string, f: (w: Workspace) => Workspace): void;
}

export const useWorkspaces = create<State>((set, get) => {
  const keep = (list: Workspace[]) => {
    try { localStorage.setItem(KEY, JSON.stringify(list)); } catch { /* private mode */ }
    set({ list });
  };
  return {
    list: load(),
    opened: [],
    open(id) {
      if (!get().opened.includes(id)) set({ opened: [...get().opened, id] });
    },
    create(name) {
      const id = `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;
      keep([...get().list, { id, name: cleanName(name) || "Workspace", terms: [], layout: null, active: null }].slice(-MAX_WORKSPACES));
      return id;
    },
    rename(id, name) {
      const n = cleanName(name);
      if (n) keep(get().list.map((w) => (w.id === id ? { ...w, name: n } : w)));
    },
    remove(id) {
      set({ opened: get().opened.filter((x) => x !== id) });
      keep(get().list.filter((w) => w.id !== id));
    },
    update(id, f) {
      keep(get().list.map((w) => (w.id === id ? f(w) : w)));
    },
  };
});
