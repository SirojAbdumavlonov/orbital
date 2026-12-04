import { useEffect } from "react";
import { api, asApiError, WatchThresholds } from "./api";
import { useWatched } from "./serverWatch";
import { useSettings } from "./settings";
import { isSsh, useStore } from "../store";

// Limits changed in Settings → Monitoring reach the watchers already on
// servers: at once for connected ones, on the next connect for the others.
// Only the limits are written; nothing is reinstalled.

const KEY = "orbital.watchPending";

function read(): Record<string, boolean> {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? "{}");
    return v && typeof v === "object" ? v : {};
  } catch {
    return {};
  }
}

function write(v: Record<string, boolean>) {
  try {
    localStorage.setItem(KEY, JSON.stringify(v));
  } catch {
    /* this run only */
  }
}

/** Which servers still need the new limits after one more change. Pure; tested. */
export function markPending(pending: Record<string, boolean>, watched: string[]): Record<string, boolean> {
  return { ...pending, ...Object.fromEntries(watched.map((id) => [id, true])) };
}

const sending = new Set<string>();

async function flush(limits: WatchThresholds) {
  const { sessions } = useStore.getState();
  for (const s of Object.values(sessions)) {
    const id = s.profile.id;
    if (s.lost || !isSsh(s) || !read()[id] || sending.has(id)) continue;
    sending.add(id);
    try {
      await api.watchSetLimits(s.info.id, limits);
      const left = read();
      delete left[id];
      write(left);
      useStore.getState().toast({ kind: "success", title: `Server alerts on ${s.profile.name} use the new limits` });
    } catch (e) {
      // Most often a watcher from an older Orbital: its tab offers the update.
      useStore.getState().toast({ kind: "error", title: `Server alerts on ${s.profile.name} kept their old limits`, body: `${asApiError(e).message} Open the Server alerts tab and update the watcher.` });
      const left = read();
      delete left[id];
      write(left);
    } finally {
      sending.delete(id);
    }
  }
}

export function useWatchSync() {
  useEffect(() => {
    let timer = 0;
    let last = JSON.stringify(useSettings.getState().thresholds);
    const soon = () => {
      clearTimeout(timer);
      // Wait for typing in the number fields to finish.
      timer = window.setTimeout(() => void flush(useSettings.getState().thresholds), 2500);
    };
    const offSettings = useSettings.subscribe((st) => {
      const now = JSON.stringify(st.thresholds);
      if (now === last) return;
      last = now;
      write(markPending(read(), Object.keys(useWatched.getState().byProfile)));
      soon();
    });
    const offStore = useStore.subscribe((st, before) => {
      if (st.order !== before.order && Object.keys(read()).length) soon();
    });
    soon();
    return () => {
      clearTimeout(timer);
      offSettings();
      offStore();
    };
  }, []);
}
