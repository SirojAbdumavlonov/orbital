import { create } from "zustand";

// The right-hand pane of a tab (the editor in Files, the details panel in
// Services, Docker, Nginx…) starts closed and opens when a row is picked or
// its toggle is used. What was opened stays opened, per tab kind ("files",
// "services", "tool:docker"), on this computer.

const KEY = "orbital.shownPanes";

function load(): string[] {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? "[]");
    return Array.isArray(v) ? v.filter((x) => typeof x === "string") : [];
  } catch {
    return [];
  }
}

function save(shown: string[]) {
  try { localStorage.setItem(KEY, JSON.stringify(shown)); } catch { /* this run only */ }
}

interface Panes { shown: string[]; toggle(tab: string): void; show(tab: string): void }

/** True unless this tab's pane was opened. */
export const paneHidden = (p: { shown: string[] }, tab: string) => !p.shown.includes(tab);

export const usePanes = create<Panes>((set, get) => ({
  shown: load(),
  toggle(tab) {
    const s = get().shown;
    const shown = s.includes(tab) ? s.filter((x) => x !== tab) : [...s, tab];
    save(shown);
    set({ shown });
  },
  show(tab) {
    if (get().shown.includes(tab)) return;
    const shown = [...get().shown, tab];
    save(shown);
    set({ shown });
  },
}));

/** ⌘\ on macOS, Ctrl+\ elsewhere. */
export const isPaneKey = (e: KeyboardEvent, mac: boolean) =>
  e.key === "\\" && !e.altKey && !e.shiftKey && (mac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey);
