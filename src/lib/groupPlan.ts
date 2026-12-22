import type { Profile } from "./api";
import { groupPath, parentPath } from "./groups";

/**
 * Which servers move when a group's members are chosen: the ticked ones go in, the ones
 * unticked that were in it go one level up. Servers elsewhere stay. Pure; tested.
 */
export function groupChanges(profiles: Pick<Profile, "id" | "groupName">[], group: string, ticked: Set<string>): [string, string][] {
  const out: [string, string][] = [];
  for (const p of profiles) {
    const now = groupPath(p.groupName);
    if (ticked.has(p.id) && now !== group) out.push([p.id, group]);
    else if (!ticked.has(p.id) && now === group) out.push([p.id, parentPath(group)]);
  }
  return out;
}
