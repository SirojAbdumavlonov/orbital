import type { Profile } from "./api";

/** The name servers without a group are listed under (the sidebar uses the same). */
export const UNGROUPED = "Servers";

/** Servers by group: groups in name order with the ungrouped ones last, each keeping the order it was given. Pure; tested. */
export function groupProfiles(list: Profile[]): [string, Profile[]][] {
  const g = new Map<string, Profile[]>();
  for (const p of list) {
    const k = groupPath(p.groupName) || UNGROUPED;
    g.set(k, [...(g.get(k) ?? []), p]);
  }
  const named = [...g.entries()].filter(([k]) => k !== UNGROUPED).sort((a, b) => a[0].localeCompare(b[0]));
  return g.has(UNGROUPED) ? [...named, [UNGROUPED, g.get(UNGROUPED)!]] : named;
}

// Groups nest like folders: a server's group is a path such as "orbital/development".

/** The path tidied: parts trimmed, empty ones dropped. "" means no group. */
export function groupPath(name: string | null | undefined): string {
  return (name ?? "").split("/").map((x) => x.trim()).filter(Boolean).join("/");
}

export interface GroupNode {
  /** The last part of the path. */
  name: string;
  path: string;
  servers: Profile[];
  children: GroupNode[];
}

/** The groups as a tree, in name order, the ungrouped servers last. `folders` are groups made on purpose, shown even when empty. */
export function groupTree(list: Profile[], folders: string[]): GroupNode[] {
  const roots: GroupNode[] = [];
  const byPath = new Map<string, GroupNode>();
  const node = (path: string): GroupNode => {
    const got = byPath.get(path);
    if (got) return got;
    const cut = path.lastIndexOf("/");
    const made: GroupNode = { name: path.slice(cut + 1), path, servers: [], children: [] };
    byPath.set(path, made);
    (cut < 0 ? roots : node(path.slice(0, cut)).children).push(made);
    return made;
  };
  for (const f of folders) if (groupPath(f)) node(groupPath(f));
  const loose: Profile[] = [];
  for (const p of list) {
    const k = groupPath(p.groupName);
    if (k) node(k).servers.push(p);
    else loose.push(p);
  }
  const sort = (l: GroupNode[]) => { l.sort((a, b) => a.name.localeCompare(b.name)); l.forEach((n) => sort(n.children)); };
  sort(roots);
  if (loose.length) roots.push({ name: UNGROUPED, path: "", servers: loose, children: [] });
  return roots;
}

/** Every server in a group and in the groups inside it. */
export function serversUnder(n: GroupNode): Profile[] {
  return [...n.servers, ...n.children.flatMap(serversUnder)];
}

/** `path` after the group `from` (and all inside it) became `to`. `to` "" moves the contents up to the top. */
export function movedPath(path: string, from: string, to: string): string {
  if (path !== from && !path.startsWith(`${from}/`)) return path;
  return groupPath(`${to}/${path.slice(from.length)}`);
}

/** The group a group is inside; "" at the top. */
export function parentPath(path: string): string {
  return path.includes("/") ? path.slice(0, path.lastIndexOf("/")) : "";
}
