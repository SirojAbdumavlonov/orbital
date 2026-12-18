import type { Profile } from "./api";

/** The name servers without a group are listed under (the sidebar uses the same). */
export const UNGROUPED = "Servers";

/** Servers by group: groups in name order with the ungrouped ones last, each keeping the order it was given. Pure; tested. */
export function groupProfiles(list: Profile[]): [string, Profile[]][] {
  const g = new Map<string, Profile[]>();
  for (const p of list) {
    const k = p.groupName?.trim() || UNGROUPED;
    g.set(k, [...(g.get(k) ?? []), p]);
  }
  const named = [...g.entries()].filter(([k]) => k !== UNGROUPED).sort((a, b) => a[0].localeCompare(b[0]));
  return g.has(UNGROUPED) ? [...named, [UNGROUPED, g.get(UNGROUPED)!]] : named;
}
