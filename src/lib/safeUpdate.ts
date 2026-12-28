import type { ExplainSubject, SafeUpdate, UpdateData, UpdateLook } from "./api";

/** Days the copies stay on the server (`safeupdate::KEEP_DAYS`). */
export const KEEP_DAYS = 7;
/** Kept free after copying (`safeupdate::SPARE`). */
const SPARE = 512 * 1024 * 1024;

/** Folders left out at first: what can't be copied, and what other running apps write to as well. */
export const firstSkips = (data: UpdateData[]) => data.filter((d) => d.problem || d.sharedWith.length).map((d) => d.path);

/** What the copies need, and whether they fit. */
export function copySize(look: Pick<UpdateLook, "data" | "free">, skip: string[]) {
  const need = look.data.filter((d) => !d.problem && !skip.includes(d.path)).reduce((n, d) => n + (d.bytes ?? 0), 0);
  return { need, fits: need + SPARE <= look.free };
}

export const versionName = (v: { version: string | null; created: string | null } | null) =>
  v?.version ?? (v?.created ? v.created.slice(0, 10) : null);

/** The newest update of the project a container belongs to: only that one can be undone. */
export function lastOf(all: SafeUpdate[] | null, project: string | null | undefined): SafeUpdate | null {
  return all?.filter((u) => u.project === project).sort((a, b) => b.at - a.at)[0] ?? null;
}

/** Why it ended as it did: the script's last reason. */
export const reasonOf = (u: SafeUpdate) => [...u.events].reverse().find((e) => e.detail && ["back", "same", "stuck", "undone"].includes(e.phase))?.detail ?? "";

export const canGoBack = (u: SafeUpdate) => u.stage === "done" || u.stage === "stuck" || u.stage === "interrupted";

/** What a job says when the update ends. */
export function updateOutcome(u: SafeUpdate, going: "forward" | "back"): string | { failed: string } {
  if (u.stage === "done") return "Updated and healthy";
  if (going === "back" && (u.stage === "undone" || u.stage === "unchanged")) return "The old version is back";
  if (u.stage === "undone") return { failed: "The new version failed, so the old one is back" };
  if (u.stage === "unchanged") return { failed: "Nothing was updated, and the app runs again" };
  return { failed: "The app needs your help: it isn't running as it did before" };
}

export function askSubject(u: SafeUpdate): ExplainSubject {
  const facts: [string, string][] = [["Image", u.image], ["What happened", `An update failed: ${reasonOf(u)}`]];
  if (u.from) facts.push(["Old version", u.from]);
  if (u.to) facts.push(["New version", u.to]);
  facts.push(["Now", u.stage === "undone" ? "the old version runs again with its old data" : "not running as before"]);
  return { kind: "container", name: `${u.project} ${u.service}`, facts, log: u.log };
}
