// Groups made on purpose, so that an empty one still shows, and moving servers and whole groups.
import { create } from "zustand";
import { api, asApiError, type Profile, type ProfileInput } from "./api";
import { groupPath, movedPath, parentPath } from "./groups";
import { hiddenAfterMove, useHiddenServers } from "./hiddenServers";
import { useStore } from "../store";

const KEY = "orbital.groups";

function load(): string[] {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? "[]");
    return Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : [];
  } catch {
    return [];
  }
}

export const useGroupFolders = create<{ folders: string[]; set(f: string[]): void }>((set) => ({
  folders: load(),
  set(f) {
    const folders = [...new Set(f.map(groupPath).filter(Boolean))];
    set({ folders });
    try { localStorage.setItem(KEY, JSON.stringify(folders)); } catch { /* private mode */ }
  },
}));

export function addGroup(path: string) {
  const { folders, set } = useGroupFolders.getState();
  set([...folders, path]);
}

function inputOf(p: Profile, groupName: string | null): ProfileInput {
  const { id: _id, createdAt: _c, lastConnectedAt: _l, ...rest } = p;
  return { ...rest, groupName };
}

async function regroup(changes: [Profile, string][]) {
  try {
    for (const [p, path] of changes) await api.updateProfile(p.id, inputOf(p, path || null));
  } catch (e) {
    useStore.getState().toast({ kind: "error", title: "Couldn't move", body: asApiError(e).message });
  }
  await useStore.getState().loadProfiles();
}

export async function moveServer(id: string, path: string) {
  const p = useStore.getState().profiles.find((x) => x.id === id);
  if (p && groupPath(p.groupName) !== path) {
    // The group it leaves stays, even if it is empty now.
    const old = groupPath(p.groupName);
    if (old) addGroup(old);
    await regroup([[p, path]]);
  }
}

/** Several servers at once: [profile id, group path]. */
export async function moveServers(changes: [string, string][]) {
  const all = useStore.getState().profiles;
  const found = changes.flatMap(([id, path]) => {
    const p = all.find((x) => x.id === id);
    return p ? [[p, path] as [Profile, string]] : [];
  });
  // Groups they leave stay, even if empty now.
  for (const [p] of found) {
    const old = groupPath(p.groupName);
    if (old) addGroup(old);
  }
  if (found.length) await regroup(found);
}

/** Renames or moves a group with everything inside it. */
export async function moveGroup(from: string, to: string) {
  const { folders, set } = useGroupFolders.getState();
  set(folders.map((f) => movedPath(f, from, to)).concat(to));
  const hidden = useHiddenServers.getState();
  hidden.save({ groups: hiddenAfterMove(hidden.groups, from, to) });
  const inside = useStore.getState().profiles.filter((p) => movedPath(groupPath(p.groupName), from, to) !== groupPath(p.groupName));
  await regroup(inside.map((p) => [p, movedPath(groupPath(p.groupName), from, to)]));
}

/** Removes a group; what was inside moves one level up. */
export async function deleteGroup(path: string) {
  const up = parentPath(path);
  const { folders, set } = useGroupFolders.getState();
  set(folders.filter((f) => f !== path).map((f) => movedPath(f, path, up)));
  const hidden = useHiddenServers.getState();
  hidden.save({ groups: hiddenAfterMove(hidden.groups, path, up, true) });
  const inside = useStore.getState().profiles.filter((p) => movedPath(groupPath(p.groupName), path, up) !== groupPath(p.groupName));
  await regroup(inside.map((p) => [p, movedPath(groupPath(p.groupName), path, up)]));
}
