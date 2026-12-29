import { create } from "zustand";
import type { Container, ImageUpdate, SafeUpdate, UpdateLook, UpdateNotes } from "./api";
import { isOutdated, updateOf } from "./imageUpdates";
import { copySize, reasonOf, versionName } from "./safeUpdate";

// "Update all": safe updates of several Compose apps, one after another. Only updates that
// need no decision run by themselves; the others are left with the reason. Pure; tested.

export interface App { project: string; service: string; image: string }
export type AppState = "waiting" | "looking" | "updating" | "done" | "same" | "left" | "failed";
export interface AppResult { app: App; state: AppState; note?: string; from?: string | null; to?: string | null }

export const appKey = (a: App) => `${a.project}/${a.service}`;

/** The Compose services with a newer image, each once. */
export function outdatedApps(list: Container[], updates: ImageUpdate[] | null): App[] {
  const out = new Map<string, App>();
  for (const c of list) {
    if (!c.composeProject || !c.composeService || !isOutdated(updateOf(c, updates))) continue;
    const a = { project: c.composeProject, service: c.composeService, image: c.image };
    out.set(appKey(a), a);
  }
  return [...out.values()].sort((a, b) => appKey(a).localeCompare(appKey(b)));
}

/** Why this update needs a person, or null when it can run by itself. */
export function needsYou(look: UpdateLook, notes: UpdateNotes | null): string | null {
  if (look.blocked) return `It can't be updated here: ${look.blocked}`;
  if (look.warnings.length) return look.warnings[0];
  if (look.data.some((d) => d.problem || d.sharedWith.length)) return "Some of its data can't be copied by itself";
  if (look.next && !copySize(look, []).fits) return "There isn't enough free space for the copies";
  if (!notes) return look.next ? "What changed couldn't be read" : null;
  if (notes.major) return "A new major version: read what changed first";
  // No versions and no notes: a new major version would go unnoticed.
  if (!notes.notes.length && !(look.now.version && look.next?.version)) return "What changed couldn't be read";
  if (notes.breaking.length) return "The release notes mention something you may have to do";
  return null;
}

export interface Steps {
  look(a: App): Promise<UpdateLook>;
  download(a: App): Promise<UpdateLook>;
  notes(l: UpdateLook): Promise<UpdateNotes>;
  update(a: App): Promise<SafeUpdate>;
  say(e: unknown): string;
}

/** Goes through the apps in turn. An app that is down stops the rest: something may be wrong with the server. */
export async function updateInTurn(apps: App[], steps: Steps, on: (r: AppResult) => void, stopped: () => boolean): Promise<void> {
  let halt: string | null = null;
  for (const app of apps) {
    if (stopped()) halt ??= "Stopped before it";
    if (halt) { on({ app, state: "left", note: halt }); continue; }
    try {
      on({ app, state: "looking" });
      let look = await steps.look(app);
      let why = needsYou({ ...look, next: null }, null);
      if (!why && !stopped()) {
        look = await steps.download(app);
        if (!look.next) { on({ app, state: "same" }); continue; }
        // Notes that can't be found still say whether it's a new major version, from the names alone.
        why = needsYou(look, await steps.notes(look).catch(() => null));
      }
      if (!why && stopped()) why = "Stopped before it";
      const names = { from: versionName(look.now), to: versionName(look.next) };
      if (why) { on({ app, state: "left", note: why, ...names }); continue; }
      on({ app, state: "updating", ...names });
      const u = await steps.update(app);
      if (u.stage === "done") { on({ app, state: "done", ...names }); continue; }
      on({ app, state: "failed", note: reasonOf(u) || undefined, ...names });
      if (u.stage === "stuck" || u.stage === "interrupted") halt = `Not started, because ${appKey(app)} needs your help first`;
    } catch (e) {
      on({ app, state: "failed", note: steps.say(e) });
    }
  }
}

/** Goes on while its window is closed; one at a time per server. */
interface Run { results: AppResult[]; running: boolean; stop: boolean }
export const useUpdateAll = create<{ runs: Record<string, Run> }>(() => ({ runs: {} }));
const patch = (sid: string, f: (r: Run) => Partial<Run>) =>
  useUpdateAll.setState((s) => (s.runs[sid] ? { runs: { ...s.runs, [sid]: { ...s.runs[sid], ...f(s.runs[sid]) } } } : s));

export async function startUpdateAll(sid: string, apps: App[], steps: Steps): Promise<AppResult[]> {
  if (useUpdateAll.getState().runs[sid]?.running) return [];
  useUpdateAll.setState((s) => ({ runs: { ...s.runs, [sid]: { results: apps.map((app) => ({ app, state: "waiting" })), running: true, stop: false } } }));
  await updateInTurn(
    apps, steps,
    (r) => patch(sid, (run) => ({ results: run.results.map((x) => (appKey(x.app) === appKey(r.app) ? r : x)) })),
    () => !!useUpdateAll.getState().runs[sid]?.stop,
  );
  patch(sid, () => ({ running: false }));
  return useUpdateAll.getState().runs[sid]?.results ?? [];
}
export const stopUpdateAll = (sid: string) => patch(sid, () => ({ stop: true }));
export const clearUpdateAll = (sid: string) => useUpdateAll.setState((s) => { const { [sid]: _, ...runs } = s.runs; return { runs }; });
