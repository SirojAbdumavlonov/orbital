import { useEffect } from "react";
import { create } from "zustand";
import { api, ApiError, asApiError } from "./api";
import { anyAutoConnect, autoConnectFor, wantsAutoConnect } from "./autoConnect";
import { runJob } from "./jobs";
import { useSettings } from "./settings";
import { useWatched, watchedChannel } from "./serverWatch";
import { compareVersions } from "./whatsNew";
import { isSsh, useStore } from "../store";

// When Orbital is updated and its server-alerts watcher changed, the servers
// running the old one get the new one: at once on servers already connected
// (and on any server when it connects), and Orbital opens a connection itself
// to the others that had it, when that needs nobody (no typed password, no
// host key to confirm, no Touch ID), then closes it again. Each update is one
// line in the Activity log ("Opened connection to update the alert script …").
// Servers it couldn't reach get a warning that stays until they're updated or
// the warning is closed.

const KNOWN_KEY = "orbital.watcherServers";
const NOTICE_KEY = "orbital.watcherNotices";
const CLOSED_KEY = "orbital.watcherNoticeClosed";

export interface WatcherNotice {
  name: string;
  /** Why it wasn't updated, in words. */
  reason: string;
}

function load<T>(key: string, fallback: T): T {
  try {
    const v = JSON.parse(localStorage.getItem(key) ?? "null");
    return v && typeof v === "object" && !Array.isArray(v) ? v : fallback;
  } catch {
    return fallback;
  }
}

function save(key: string, v: unknown) {
  try {
    localStorage.setItem(key, typeof v === "string" ? v : JSON.stringify(v));
  } catch {
    /* this run only */
  }
}

/** Which notices the closed warning covered: it comes back when another server is added. Pure; tested. */
export function noticeSignature(notices: Record<string, WatcherNotice>, version: string): string {
  return `${version}|${Object.keys(notices).sort().join(",")}`;
}

/** Servers worth a connection: their watcher was last seen at another version. Pure; tested. */
export function needsVisit(known: Record<string, string>, latest: string, connected: Set<string>): string[] {
  return Object.entries(known)
    .filter(([id, v]) => (!/^\d/.test(v) || compareVersions(v, latest) < 0) && !connected.has(id))
    .map(([id]) => id);
}

/** Why a quiet connection didn't happen, in words. Pure; tested. */
export function missReason(kind: ApiError["kind"] | string, message: string): string {
  switch (kind) {
    case "CredentialsRequired":
      return "it needs a password or passphrase typed in";
    case "UnknownHostKey":
    case "HostKeyMismatch":
      return "its host key needs your confirmation";
    case "AuthFailed":
      return "the server refused the saved sign-in";
    case "PresenceRequired":
      return "saved sign-ins are behind Touch ID";
    default:
      return message.replace(/^[A-Z][A-Za-z]+: /, "").slice(0, 200) || "it couldn't be reached";
  }
}

interface State {
  /** profile id → the watcher version last seen there. */
  known: Record<string, string>;
  /** profile id → why it still runs an older watcher. */
  notices: Record<string, WatcherNotice>;
  closed: string;
  latest: string | null;
  seen(profileId: string, version: string | null): void;
  notice(profileId: string, n: WatcherNotice | null): void;
  close(): void;
}

export const useWatcherUpdates = create<State>((set, get) => ({
  known: load<Record<string, string>>(KNOWN_KEY, {}),
  notices: load<Record<string, WatcherNotice>>(NOTICE_KEY, {}),
  closed: (() => {
    try {
      return localStorage.getItem(CLOSED_KEY) ?? "";
    } catch {
      return "";
    }
  })(),
  latest: null,
  seen(profileId, version) {
    const known = { ...get().known };
    if (version) known[profileId] = version;
    else delete known[profileId];
    if (JSON.stringify(known) === JSON.stringify(get().known)) return;
    save(KNOWN_KEY, known);
    set({ known });
  },
  notice(profileId, n) {
    const notices = { ...get().notices };
    if (n) notices[profileId] = n;
    else if (!notices[profileId]) return;
    else delete notices[profileId];
    save(NOTICE_KEY, notices);
    set({ notices });
  },
  close() {
    const { notices, latest } = get();
    const closed = noticeSignature(notices, latest ?? "");
    save(CLOSED_KEY, closed);
    set({ closed });
  },
}));

/** The notices to show now: none once closed, until another server is added. */
export function useOpenNotices(): [string, WatcherNotice][] {
  const { notices, closed, latest } = useWatcherUpdates();
  if (!Object.keys(notices).length || closed === noticeSignature(notices, latest ?? "")) return [];
  return Object.entries(notices);
}

async function latestVersion(): Promise<string | null> {
  const st = useWatcherUpdates.getState();
  if (st.latest) return st.latest;
  try {
    const v = await api.watchLatestVersion();
    useWatcherUpdates.setState({ latest: v });
    return v;
  } catch {
    return null;
  }
}

const busy = new Set<string>();

/**
 * Brings the watcher on a connected server up to date, if it's there and
 * older. `opened`: Orbital opened this connection for it (the log says so).
 */
async function updateOn(sid: string, profileId: string, name: string, opened: boolean): Promise<void> {
  const w = useWatcherUpdates.getState();
  const st = await api.watchStatus(sid).catch(() => null);
  if (!st) {
    if (opened) w.notice(profileId, { name, reason: "its state couldn't be read" });
    return;
  }
  useWatcherUpdates.setState({ latest: st.latestVersion });
  // Also for a watcher set up from another computer: it says where it sends,
  // so this computer doesn't send the same alerts there.
  if (!st.broken) useWatched.getState().note(profileId, watchedChannel(st), st.chatId);
  if (!st.installed) {
    w.seen(profileId, null);
    w.notice(profileId, null);
    return;
  }
  if (!st.updateAvailable) {
    w.seen(profileId, st.version);
    w.notice(profileId, null);
    return;
  }
  try {
    const r = await runJob((p) => api.watchAutoUpdate(sid, opened, p), {
      key: `watch:${sid}`,
      title: `Updating server alerts on ${name}`,
      sid: opened ? undefined : sid,
      done: (x) => (x.error ? { failed: x.note ?? x.error } : x.note ?? "Server alerts are up to date"),
      quietHere: false,
    });
    if (r.updated) {
      w.seen(profileId, r.to);
      w.notice(profileId, null);
      const after = await api.watchStatus(sid).catch(() => null);
      if (after && !after.broken) useWatched.getState().note(profileId, watchedChannel(after), after.chatId);
    } else if (r.error) {
      w.notice(profileId, { name, reason: `the update failed: ${r.error}` });
    }
  } catch (e) {
    w.notice(profileId, { name, reason: asApiError(e).message });
  }
}

/**
 * The Telegram bot on a connected server, when it's running an older script:
 * what a release adds to the bot (its commands, its buttons) is only there
 * once the new script is. A bot that was stopped is left stopped.
 */
async function updateBotOn(sid: string, name: string) {
  const st = await api.agentStatus(sid).catch(() => null);
  if (!st?.installed || !st.running || !st.updateAvailable) return;
  await runJob((p) => api.agentUpdate(sid, p), {
    key: `agent:${sid}`,
    title: `Updating the Telegram bot on ${name}`,
    sid,
    done: () => `The Telegram bot on ${name} is up to date`,
    quietHere: false,
  }).catch(() => {
    /* the job says why; its tab keeps the Update button */
  });
}

async function checkConnected(sid: string, profileId: string, name: string) {
  if (busy.has(profileId)) return;
  busy.add(profileId);
  try {
    await updateOn(sid, profileId, name, false);
    await updateBotOn(sid, name);
  } finally {
    busy.delete(profileId);
  }
}

/** Servers that had the watcher and aren't connected: open a connection when that needs nobody. */
async function visitOthers() {
  const latest = await latestVersion();
  if (!latest) return;
  // The Server alerts tab notes servers it saw a watcher on; those count too.
  const w = useWatcherUpdates.getState();
  for (const id of Object.keys(useWatched.getState().byProfile)) if (!w.known[id]) w.seen(id, "unknown");
  const live = () => new Set(Object.values(useStore.getState().sessions).filter((s) => !s.lost).map((s) => s.profile.id));
  // A server's own choice (its settings) beats the default in Settings.
  const fallback = useSettings.getState().backgroundVisits;
  const todo = needsVisit(useWatcherUpdates.getState().known, latest, live()).filter((id) => wantsAutoConnect(autoConnectFor(id), fallback));
  if (!todo.length) return;
  const gate = await api.presenceStatus().then((p) => p.enabled).catch(() => false);
  for (const id of todo) {
    const profile = useStore.getState().profiles.find((p) => p.id === id);
    if (!profile) {
      w.seen(id, null);
      w.notice(id, null);
      continue;
    }
    if (live().has(id) || busy.has(id)) continue; // connected meanwhile: done there
    const miss = async (reason: string) => {
      w.notice(id, { name: profile.name, reason });
      await api.watchUpdateMissed(id, reason).catch(() => {});
    };
    if (gate) {
      await miss(missReason("PresenceRequired", ""));
      continue;
    }
    busy.add(id);
    try {
      let sid: string;
      try {
        sid = (await api.connect(id)).id;
      } catch (e) {
        const err = asApiError(e);
        await miss(missReason(err.kind, err.message));
        continue;
      }
      try {
        await updateOn(sid, id, profile.name, true);
      } finally {
        await api.disconnect(sid).catch(() => {});
      }
    } finally {
      busy.delete(id);
    }
  }
}

/** Runs once in the main window. */
export function useWatcherUpdateJobs() {
  const profilesLoaded = useStore((x) => x.profilesLoaded);
  useEffect(() => {
    // Every server as it connects (sessions restored at launch included).
    const looked = new Set<string>();
    const look = () => {
      for (const s of Object.values(useStore.getState().sessions)) {
        if (s.lost || s.attached || !isSsh(s) || looked.has(s.info.id)) continue;
        looked.add(s.info.id);
        void checkConnected(s.info.id, s.profile.id, s.profile.name);
      }
    };
    look();
    return useStore.subscribe((st, before) => {
      if (st.order !== before.order) look();
    });
  }, []);
  useEffect(() => {
    if (!profilesLoaded) return;
    // After the open servers came back (they're updated on the way), the others.
    const t = window.setTimeout(() => { if (useSettings.getState().backgroundVisits || anyAutoConnect(Object.keys(useWatcherUpdates.getState().known))) void visitOthers(); }, 15000);
    return () => clearTimeout(t);
  }, [profilesLoaded]);
}
