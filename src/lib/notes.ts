import { create } from "zustand";
import { api } from "./api";

// Notes per server (Notes tab): a runbook, what runs where, who to call. Kept
// on this computer, encrypted in Orbital's vault. Notes from earlier versions
// (plain, in localStorage `orbital.notes.<profile id>`) move there when read.

export interface Note {
  id: string;
  /** Optional: without one, the first line of the text names it. */
  title: string;
  text: string;
  /** Unix ms of the last change. */
  updated: number;
}

const key = (profileId: string) => `orbital.notes.${profileId}`;

/** What was stored, as a list. A single note from earlier versions becomes the first one. Pure; tested. */
export function parseNotes(raw: string | null): Note[] {
  try {
    const v = JSON.parse(raw ?? "null");
    if (Array.isArray(v?.notes)) {
      return v.notes
        .filter((n: Partial<Note>) => n && typeof n.id === "string" && typeof n.text === "string")
        .map((n: Note) => ({ id: n.id, title: String(n.title ?? ""), text: n.text, updated: Number(n.updated) || 0 }));
    }
    if (v && typeof v.text === "string") return [{ id: "first", title: "", text: v.text, updated: Number(v.updated) || 0 }];
  } catch { /* none */ }
  return [];
}

/** The first non-empty line, without markdown heading marks, for previews. */
export function noteTitle(text: string): string {
  const line = text.split("\n").map((l) => l.trim()).find((l) => l.length) ?? "";
  return line.replace(/^#+\s*/, "").slice(0, 80);
}

/** A note's name in the list. */
export const noteName = (n: Pick<Note, "title" | "text">) => n.title.trim() || noteTitle(n.text) || "Untitled note";

/** The notes with every word of `query` in their title or text. Pure; tested. */
export function findNotes(notes: Note[], query: string): Note[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  return notes.filter((n) => words.every((w) => `${n.title}\n${n.text}`.toLowerCase().includes(w)));
}

/** The stored notes, moving any plain ones from earlier versions into the vault. */
async function fetchNotes(profileId: string): Promise<Note[]> {
  const stored = await api.notesLoad(profileId);
  let old: string | null = null;
  try { old = localStorage.getItem(key(profileId)); } catch { /* none */ }
  if (stored !== null) return parseNotes(stored);
  if (old === null) return [];
  const notes = parseNotes(old);
  await api.notesSave(profileId, JSON.stringify({ v: 2, notes }));
  try { localStorage.removeItem(key(profileId)); } catch { /* kept */ }
  return notes;
}

interface NotesState {
  byProfile: Record<string, Note[]>;
  load(profileId: string): Promise<Note[]>;
  save(profileId: string, notes: Note[]): void;
}

export const useNotes = create<NotesState>((set, get) => ({
  byProfile: {},
  async load(profileId) {
    const have = get().byProfile[profileId];
    if (have) return have;
    const notes = await fetchNotes(profileId);
    set((s) => ({ byProfile: { ...s.byProfile, [profileId]: s.byProfile[profileId] ?? notes } }));
    return get().byProfile[profileId];
  },
  save(profileId, notes) {
    set((s) => ({ byProfile: { ...s.byProfile, [profileId]: notes } }));
    const empty = !notes.some((n) => n.title.trim() || n.text.trim());
    void api.notesSave(profileId, empty ? "" : JSON.stringify({ v: 2, notes })).catch(() => {});
  },
}));
