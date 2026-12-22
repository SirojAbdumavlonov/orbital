import { create } from "zustand";
import { parentPath, type GroupNode } from "./groups";

/** The group Home's Groups view is inside; "" at the top. Kept while the app runs. */
export const useGroupPage = create<{ path: string; open(path: string): void }>((set) => ({
  path: "",
  open: (path) => set({ path }),
}));

/** The group at `path`, or else the nearest one above it that still exists (null: the top). Pure; tested. */
export function findGroup(tree: GroupNode[], path: string): GroupNode | null {
  for (let at = path; at; at = parentPath(at)) {
    const walk = (l: GroupNode[]): GroupNode | null => {
      for (const n of l) {
        if (n.path === at) return n;
        const inner = walk(n.children);
        if (inner) return inner;
      }
      return null;
    };
    const found = walk(tree);
    if (found) return found;
  }
  return null;
}

/** The way to a group: each level's name and path. Pure; tested. */
export function crumbs(path: string): { name: string; path: string }[] {
  const parts = path ? path.split("/") : [];
  return parts.map((name, i) => ({ name, path: parts.slice(0, i + 1).join("/") }));
}
