import { create } from "zustand";

/** Terminal full screen: sidebar and server header out of the way, only the terminal and its tab bar. In memory only. */
export const useTermFull = create<{ on: boolean; set: (on: boolean) => void }>((set) => ({ on: false, set: (on) => set({ on }) }));

/** ⇧⌘Enter (Ctrl+Shift+Enter elsewhere), as Warp maximises a pane. */
export const isTermFullKey = (e: KeyboardEvent, mac: boolean) =>
  e.key === "Enter" && e.shiftKey && !e.altKey && (mac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey);
