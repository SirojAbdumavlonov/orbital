import { useEffect } from "react";
import { create } from "zustand";
import { api, StatsState } from "./api";
import { returnErrors, takeErrors } from "./errorCounts";
import { Settings, useSettings } from "./settings";
import { countUse, returnUsage, setCounting, takeUsage } from "./usageCounts";
import { useStore } from "../store";

/** What anonymous usage statistics send; shown in Settings. */
export const STATS_WHAT =
  "When Orbital opens and every few hours while it's open: the app version, your system and its version, language and theme, how long Orbital was open, how many servers are connected and saved and of which connection types, which pages and features were used and how often, a few settings, and counts of errors and crashes (what failed, never the message). A random install id, tied to nothing, counts people. Never server names, addresses, user names, files, commands, AI questions or anything you type.";

const TICK_MS = 5 * 60 * 1000;
const MINUTES = "orbital.statsMinutes";
/** Minutes this run has been open; the next run reports it as a range. */
const RUN = "orbital.statsRun";

const readNumber = (key: string) => {
  try { return Number(localStorage.getItem(key)) || 0; } catch { return 0; }
};
const writeNumber = (key: string, n: number) => {
  try { localStorage.setItem(key, String(n)); } catch { /* not counted */ }
};

/** How long a run was, as one of the engine's ranges (SESSION_BANDS). Pure; tested. */
export const sessionBand = (minutes: number) =>
  minutes < 5 ? "under5m" : minutes < 30 ? "5to30m" : minutes < 120 ? "30mto2h" : minutes < 480 ? "2to8h" : "over8h";

/** The counted settings that are on (the engine's SETTINGS). Pure; tested. */
export const settingsOn = (s: Settings): string[] =>
  Object.entries({
    auto_updates: s.autoUpdates, restore_session: s.restoreSession, terminal_tmux: s.terminalTmux, record_terminals: s.recordTerminals,
    health_alerts: s.healthAlerts, keep_running: s.keepRunning, auto_lock: s.autoLockMinutes > 0, compact: s.density === "compact",
  }).filter(([, on]) => on).map(([id]) => id);

/** The run before this one, until a report with it has arrived. */
let lastSession: string | undefined;
function startRun() {
  let before: string | null = null;
  try { before = localStorage.getItem(RUN); } catch { /* unknown */ }
  if (before !== null) lastSession = sessionBand(Number(before) || 0);
  writeNumber(RUN, 0);
}

async function send(event: "opened" | "active") {
  const minutes = readNumber(MINUTES), errors = takeErrors(), counts = takeUsage(), session = lastSession;
  writeNumber(MINUTES, 0);
  const st = useSettings.getState();
  const arrived = await api
    .statsPing(event, minutes, errors, { ...counts, lastSession: session, language: st.language, theme: st.theme, settings: settingsOn(st) })
    .catch(() => false);
  if (arrived) {
    lastSession = undefined;
    return;
  }
  writeNumber(MINUTES, readNumber(MINUTES) + minutes);
  returnErrors(errors);
  returnUsage(counts);
}

const PAGES = {
  activity: "activity_log", knownHosts: "security", settings: "settings", domains: "domains", uptime: "uptime", snippets: "snippets",
  changes: "changes", help: "help", handbook: "handbook", feedback: "feedback", recordings: "recordings", tls: "tls",
} as const;

type Shown = Pick<ReturnType<typeof useStore.getState>, "globalView" | "wsShown" | "active" | "sessions">;
/** The page on screen, by our own name for it: never which server it shows. Pure; tested. */
export function viewId(s: Shown): string {
  if (s.wsShown) return "workspace";
  if (s.globalView) return PAGES[s.globalView];
  const tab = s.active ? s.sessions[s.active]?.tab : undefined;
  return tab ? tab.replace(/^tool:/, "") : "home";
}

/** Counts each page opened in this window (also the same page on another server). */
export function useViewCounts() {
  useEffect(() => {
    let last = "";
    const look = () => {
      const s = useStore.getState();
      const id = viewId(s);
      const place = `${id} ${s.wsShown ?? (s.globalView ? "" : s.active ?? "")}`;
      if (place === last) return;
      last = place;
      countUse("views", id);
    };
    look();
    return useStore.subscribe(look);
  }, []);
}

interface Stats {
  state: StatsState | null;
  load(): Promise<void>;
  set(on: boolean): Promise<void>;
}

export const useStats = create<Stats>((set) => ({
  state: null,
  async load() {
    try {
      const state = await api.statsState();
      setCounting(state.available && state.enabled);
      set({ state });
    } catch {
      set({ state: { available: false, enabled: false, details: false, name: "" } });
    }
  },
  // Statistics never bother the user: a failure to save the choice or to send
  // anything is silent (the choice then lasts until Orbital closes).
  async set(on) {
    setCounting(on);
    try {
      set({ state: await api.setStats(on) });
    } catch {
      set((s) => ({ state: { details: false, name: "", ...s.state, available: s.state?.available ?? true, enabled: on } }));
    }
  },
}));

/** Mounted once in App: loads the choice, then reports while statistics are on. */
export function useStatsPings() {
  const enabled = useStats((s) => !!s.state?.available && s.state.enabled);
  const hours = useSettings((s) => s.statsHours);
  useEffect(() => { void useStats.getState().load(); }, []);
  useEffect(() => {
    if (!enabled) return;
    startRun();
    void send("opened");
  }, [enabled]);
  useEffect(() => {
    if (!enabled) return;
    let since = Date.now();
    const t = setInterval(() => {
      for (const key of [MINUTES, RUN]) writeNumber(key, readNumber(key) + TICK_MS / 60_000);
      if (Date.now() - since >= hours * 3_600_000) {
        since = Date.now();
        void send("active");
      }
    }, TICK_MS);
    return () => clearInterval(t);
  }, [enabled, hours]);
}
