import { create } from "zustand";

/** Terminal full screen: sidebar and server header out of the way, only the terminal and its tab bar. In memory only. */
export const useTermFull = create<{ on: boolean; set: (on: boolean) => void }>((set) => ({ on: false, set: (on) => set({ on }) }));
