import { useEffect } from "react";
import { create } from "zustand";
import { useStore } from "../store";

/** What the getting-started guide has seen the user do. */
export interface GuideState {
  connected: boolean;
  health: boolean;
  tool: boolean;
  /** Closed by the user, or never shown (they used Orbital before the guide existed). */
  hidden: boolean;
}

const KEY = "orbital.guide";
const EMPTY: GuideState = { connected: false, health: false, tool: false, hidden: false };

export interface GuideStep { id: "add" | "connect" | "health" | "tool" | "alerts"; title: string; hint: string; done: boolean }

/** The guide's steps, in order, with what's done. */
export function guideSteps(g: GuideState, servers: number, alerts = false): GuideStep[] {
  return [
    { id: "add", title: "Add a server", hint: "An address and a way to sign in: password, key or SSH agent. Or import them from ~/.ssh/config.", done: servers > 0 },
    { id: "connect", title: "Connect to it", hint: "Click it in the sidebar. The first time, compare its fingerprint with the one your provider shows.", done: g.connected },
    { id: "health", title: "See how it's doing", hint: "Open the Monitor tab, or Checkup from the + menu: what to fix first, in plain words.", done: g.health },
    { id: "tool", title: "Open a tool with +", hint: "Docker, websites, databases, firewall… Orbital suggests what fits this server.", done: g.tool },
    { id: "alerts", title: "Get alerts on your phone", hint: "A Telegram message when a server needs attention, even while Orbital is closed. Set up from the Server alerts tab in a few minutes.", done: alerts },
  ];
}

/**
 * Whether the guide starts hidden: it's for new users, so someone who already
 * has servers saved when it first runs never sees it.
 */
export function startsHidden(saved: GuideState | null, servers: number): boolean {
  return saved ? saved.hidden : servers > 0;
}

function load(): GuideState | null {
  try {
    const v = localStorage.getItem(KEY);
    return v ? { ...EMPTY, ...JSON.parse(v) } : null;
  } catch {
    return null;
  }
}

interface GuideStore extends GuideState {
  ready: boolean;
  set: (p: Partial<GuideState>) => void;
}

export const useGuide = create<GuideStore>((set, get) => ({
  ...EMPTY,
  hidden: true, // until the saved servers are known
  ready: false,
  set: (p) => {
    set({ ...p, ready: true });
    const { connected, health, tool, hidden } = get();
    try { localStorage.setItem(KEY, JSON.stringify({ connected, health, tool, hidden })); } catch { /* private mode */ }
  },
}));

/** Mounted once in the main window: decides whether to show the guide, then ticks its steps. */
export function useGuideTracking() {
  const profilesLoaded = useStore((s) => s.profilesLoaded);
  useEffect(() => {
    if (!profilesLoaded) return;
    const saved = load();
    const hidden = startsHidden(saved, useStore.getState().profiles.length);
    useGuide.getState().set({ ...(saved ?? EMPTY), hidden });
    if (hidden) return;
    const look = () => {
      const g = useGuide.getState();
      if (g.hidden) return;
      const sessions = Object.values(useStore.getState().sessions);
      const next: Partial<GuideState> = {};
      if (!g.connected && sessions.length > 0) next.connected = true;
      if (!g.health && sessions.some((s) => s.tab === "monitor" || s.tab === "tool:checkup")) next.health = true;
      // Viewing one, not just having one: a server with Docker opens that tab by itself.
      if (!g.tool && sessions.some((s) => s.tab.startsWith("tool:"))) next.tool = true;
      if (Object.keys(next).length) g.set(next);
    };
    look();
    return useStore.subscribe(look);
  }, [profilesLoaded]);
}
