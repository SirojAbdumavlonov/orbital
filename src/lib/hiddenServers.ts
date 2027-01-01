import { create } from "zustand";
import type { Profile } from "./api";
import { groupPath, movedPath } from "./groups";

/** Groups and single servers kept out of the sidebar, on this computer only. Home and ⌘K still have them. */
const KEY = "orbital.hiddenServers";

export interface Hidden {
  /** Group paths; the groups inside them are hidden too. */
  groups: string[];
  /** Profile ids. */
  servers: string[];
}

/** Whether a group is hidden, itself or through one it is inside. Pure; tested. */
export function groupHidden(path: string, groups: string[]): boolean {
  return groups.some((g) => path === g || path.startsWith(`${g}/`));
}

/** Whether a server is hidden, itself or through its group. Pure; tested. */
export function serverHidden(p: Pick<Profile, "id" | "groupName">, h: Hidden): boolean {
  return h.servers.includes(p.id) || groupHidden(groupPath(p.groupName), h.groups);
}

/** `groups` once the group at `path` shows again: the groups it is inside have to show as well. Pure; tested. */
export function withGroupShown(groups: string[], path: string): string[] {
  return groups.filter((g) => path !== g && !path.startsWith(`${g}/`));
}

/** `groups` after the group `from` became `to`, or was deleted (its contents then moved to `to`). Pure; tested. */
export function hiddenAfterMove(groups: string[], from: string, to: string, deleted = false): string[] {
  return [...new Set(groups.filter((g) => !(deleted && g === from)).map((g) => movedPath(g, from, to)).filter(Boolean))];
}

/** What was saved, or nothing hidden when it can't be read. Pure; tested. */
export function parseHidden(text: string | null): Hidden {
  const strings = (v: unknown) => (Array.isArray(v) ? v.filter((x): x is string => typeof x === "string" && x !== "") : []);
  try {
    const v = JSON.parse(text ?? "{}");
    return { groups: strings(v?.groups), servers: strings(v?.servers) };
  } catch {
    return { groups: [], servers: [] };
  }
}

function load(): Hidden {
  try { return parseHidden(localStorage.getItem(KEY)); } catch { return parseHidden(null); }
}

export const useHiddenServers = create<Hidden & { save(h: Partial<Hidden>): void }>((set, get) => ({
  ...load(),
  save(h) {
    set(h);
    const { groups, servers } = get();
    try { localStorage.setItem(KEY, JSON.stringify({ groups, servers })); } catch { /* private mode */ }
  },
}));
