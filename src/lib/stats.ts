import { useEffect } from "react";
import { create } from "zustand";
import { api, StatsState } from "./api";
import { takeErrors } from "./errorCounts";
import { useSettings } from "./settings";

/** What anonymous usage statistics send; shown in the notice and in Settings. */
export const STATS_WHAT =
  "When Orbital opens and every few hours while it's open: the app version, your OS, how long it was open, how many servers are connected and saved and of which connection types, and how often kinds of error happened (the action and the kind, never the message). A random install id, tied to nothing, counts people. Never server names, addresses, user names, files, commands or anything you type.";

const TICK_MS = 5 * 60 * 1000;
const MINUTES = "orbital.statsMinutes";

const minutes = () => {
  try { return Number(localStorage.getItem(MINUTES)) || 0; } catch { return 0; }
};
const setMinutes = (n: number) => {
  try { localStorage.setItem(MINUTES, String(n)); } catch { /* not counted */ }
};

function send(event: "opened" | "active") {
  const open = minutes();
  setMinutes(0);
  void api.statsPing(event, open, takeErrors()).catch(() => {});
}

/** Set once the current notice (what is sent now) has been shown and answered. */
const NOTICED_KEY = "orbital.statsNoticed";
const noticedBefore = () => {
  try { return localStorage.getItem(NOTICED_KEY) === "1"; } catch { return false; }
};

/** Whether to show the notice: statistics aren't off, and it hasn't been answered. Pure; tested. */
export const needsNotice = (state: StatsState | null, noticed: boolean) => !!state?.available && state.enabled !== false && !noticed;

interface Stats {
  state: StatsState | null;
  noticed: boolean;
  load(): Promise<void>;
  set(on: boolean): Promise<void>;
  /** The notice was answered. */
  acknowledge(): void;
}

export const useStats = create<Stats>((set) => ({
  state: null,
  noticed: noticedBefore(),
  acknowledge() {
    try { localStorage.setItem(NOTICED_KEY, "1"); } catch { /* shown again next time */ }
    set({ noticed: true });
  },
  async load() {
    try {
      set({ state: await api.statsState() });
    } catch {
      set({ state: { available: false, enabled: null, details: false, name: "" } });
    }
  },
  // Statistics never bother the user: a failure to save the choice or to send
  // anything is silent (the choice then lasts until Orbital closes).
  async set(on) {
    try {
      set({ state: await api.setStats(on) });
    } catch {
      set((s) => ({ state: { details: false, name: "", ...s.state, available: s.state?.available ?? true, enabled: on } }));
    }
  },
}));

/** Mounted once in App: loads the choice, then reports while statistics are on. */
export function useStatsPings() {
  // Nothing is sent before the notice about what is sent has been answered.
  const enabled = useStats((s) => s.noticed && s.state?.enabled === true && s.state.available);
  const hours = useSettings((s) => s.statsHours);
  useEffect(() => { void useStats.getState().load(); }, []);
  useEffect(() => {
    if (enabled) send("opened");
  }, [enabled]);
  useEffect(() => {
    if (!enabled) return;
    let since = Date.now();
    const t = setInterval(() => {
      setMinutes(minutes() + TICK_MS / 60_000);
      if (Date.now() - since >= hours * 3_600_000) {
        since = Date.now();
        send("active");
      }
    }, TICK_MS);
    return () => clearInterval(t);
  }, [enabled, hours]);
}
