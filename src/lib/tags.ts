import { create } from "zustand";
import { api } from "./api";
import type { Profile } from "./api";

// Tags on servers (several per server, next to the group). The tags live in
// the engine; the filter you picked is kept in localStorage so it survives a restart.

const FILTER = "orbital.tagFilter";

/** Every tag in use, most used first, then by name. Pure; tested. */
export function allTags(byProfile: Record<string, string[]>): string[] {
  // "EU" and "eu" are one tag; the first spelling seen is shown.
  const n = new Map<string, { name: string; count: number }>();
  for (const tags of Object.values(byProfile)) {
    for (const t of tags) {
      const e = n.get(t.toLowerCase());
      if (e) e.count++;
      else n.set(t.toLowerCase(), { name: t, count: 1 });
    }
  }
  return [...n.values()].sort((a, b) => b.count - a.count || a.name.localeCompare(b.name)).map((e) => e.name);
}

/** The servers that carry every chosen tag (none chosen: all of them). Pure; tested. */
export function withTags<T extends Pick<Profile, "id">>(list: T[], byProfile: Record<string, string[]>, chosen: string[]): T[] {
  if (!chosen.length) return list;
  return list.filter((p) => chosen.every((t) => (byProfile[p.id] ?? []).some((x) => x.toLowerCase() === t.toLowerCase())));
}

/** "web, eu ,," → ["web","eu"]: what the tags field holds as a list. Pure; tested. */
export function parseTags(text: string): string[] {
  return text.split(",").map((t) => t.trim()).filter(Boolean);
}

interface TagState {
  byProfile: Record<string, string[]>;
  chosen: string[];
  load(): Promise<void>;
  save(profileId: string, tags: string[]): Promise<void>;
  toggle(tag: string): void;
  clear(): void;
}

function savedFilter(): string[] {
  try {
    const v = JSON.parse(localStorage.getItem(FILTER) ?? "[]");
    return Array.isArray(v) ? v.filter((x) => typeof x === "string") : [];
  } catch {
    return [];
  }
}
const keep = (chosen: string[]) => { try { localStorage.setItem(FILTER, JSON.stringify(chosen)); } catch { /* not remembered */ } };

export const useTags = create<TagState>((set, get) => ({
  byProfile: {},
  chosen: savedFilter(),
  async load() {
    const byProfile = await api.profileTags().catch(() => null);
    if (!byProfile) return;
    // A filter on a tag nobody has any more would hide every server.
    const have = new Set(allTags(byProfile).map((t) => t.toLowerCase()));
    const chosen = get().chosen.filter((t) => have.has(t.toLowerCase()));
    if (chosen.length !== get().chosen.length) keep(chosen);
    set({ byProfile, chosen });
  },
  async save(profileId, tags) {
    const kept = await api.setProfileTags(profileId, tags);
    set((s) => ({ byProfile: { ...s.byProfile, [profileId]: kept } }));
    await get().load();
  },
  toggle(tag) {
    const chosen = get().chosen.includes(tag) ? get().chosen.filter((t) => t !== tag) : [...get().chosen, tag];
    keep(chosen);
    set({ chosen });
  },
  clear() {
    keep([]);
    set({ chosen: [] });
  },
}));
