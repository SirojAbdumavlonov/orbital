import { create } from "zustand";

// The right-hand pane of a tab (the editor in Files, the details panel in
// Services, Docker, Nginx…) is closed whenever a tab is opened and opens when
// a row is picked or its toggle is used. It is not remembered: leaving the tab
// (or the server, or the page) closes it again, so a page always opens at full
// width. Keys are tab kinds ("files", "services", "tool:docker", "page:x").

interface Panes { shown: string[]; toggle(tab: string): void; show(tab: string): void; hide(tab: string): void }

/** True unless this tab's pane was opened. */
export const paneHidden = (p: { shown: string[] }, tab: string) => !p.shown.includes(tab);

export const usePanes = create<Panes>((set, get) => ({
  shown: [],
  toggle(tab) {
    const s = get().shown;
    set({ shown: s.includes(tab) ? s.filter((x) => x !== tab) : [...s, tab] });
  },
  show(tab) {
    if (get().shown.includes(tab)) return;
    set({ shown: [...get().shown, tab] });
  },
  hide(tab) {
    if (!get().shown.includes(tab)) return;
    set({ shown: get().shown.filter((x) => x !== tab) });
  },
}));

/** ⌘\ on macOS, Ctrl+\ elsewhere. */
export const isPaneKey = (e: KeyboardEvent, mac: boolean) =>
  e.key === "\\" && !e.altKey && !e.shiftKey && (mac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey);
