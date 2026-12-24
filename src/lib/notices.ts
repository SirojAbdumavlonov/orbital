import { create } from "zustand";

// What was said in a notification, kept until Orbital closes, so one that went
// by unread can be found again behind the bell. Only in memory: nothing here is
// written to disk. The pure parts are tested.

export interface Notice {
  id: number;
  kind: "info" | "success" | "error";
  title: string;
  body?: string;
  action?: { label: string; run: () => void };
  /** When it was last said, in ms. */
  at: number;
  /** How often in a row. */
  times: number;
  /** On screen; gone by itself (missed); or closed by hand, acted on or seen in the list. */
  state: "shown" | "missed" | "seen";
}

export const MOST_NOTICES = 50;

/** `list` (newest first) with one more; the same words again move to the top and are counted instead. Pure; tested. */
export function addNotice(list: Notice[], n: Omit<Notice, "times" | "state">): Notice[] {
  const same = list.find((x) => x.kind === n.kind && x.title === n.title && x.body === n.body);
  const said: Notice = { ...n, times: (same?.times ?? 0) + 1, state: "shown" };
  return [said, ...list.filter((x) => x !== same)].slice(0, MOST_NOTICES);
}

/** How many are worth looking up: not the "done" ones, which only confirm what you just did. Pure; tested. */
export const missed = (list: Notice[]) => list.filter((n) => n.state === "missed" && n.kind !== "success").length;

/** It left the screen by itself: missed, unless it was seen in the list meanwhile. Pure; tested. */
export const leave = (list: Notice[], id: number) => list.map((n) => (n.id === id && n.state === "shown" ? { ...n, state: "missed" as const } : n));

interface State {
  list: Notice[];
  add: (n: Pick<Notice, "kind" | "title" | "body" | "action">) => number;
  seen: (id: number) => void;
  left: (id: number) => void;
  seenAll: () => void;
  clear: () => void;
}

let next = 1;

export const useNotices = create<State>((set, get) => ({
  list: [],
  add: (n) => {
    const id = next++;
    set({ list: addNotice(get().list, { ...n, id, at: Date.now() }) });
    return id;
  },
  seen: (id) => set({ list: get().list.map((n) => (n.id === id ? { ...n, state: "seen" } : n)) }),
  left: (id) => set({ list: leave(get().list, id) }),
  seenAll: () => { if (get().list.some((n) => n.state !== "seen")) set({ list: get().list.map((n) => (n.state === "seen" ? n : { ...n, state: "seen" })) }); },
  clear: () => set({ list: [] }),
}));
