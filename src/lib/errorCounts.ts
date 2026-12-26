// How often kinds of error happen, for the anonymous statistics: the command's
// name and the error's kind (both ours, from fixed lists), never a message.

import { addCounts, countingOff } from "./usageCounts";

const KEY = "orbital.errorCounts";
/** Answers that are part of normal use, not failures. */
const EXPECTED = new Set(["Cancelled", "PreflightFailed", "CredentialsRequired", "HostKeyUnknown", "PresenceRequired"]);

export function addCount(counts: Record<string, number>, cmd: string, kind: unknown): Record<string, number> {
  if (typeof kind !== "string" || EXPECTED.has(kind) || !/^[a-z0-9_]{1,48}$/.test(cmd) || !/^[A-Za-z]{1,32}$/.test(kind)) return counts;
  const key = `${cmd}:${kind}`;
  if (!(key in counts) && Object.keys(counts).length >= 50) return counts;
  return { ...counts, [key]: (counts[key] ?? 0) + 1 };
}

function read(): Record<string, number> {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? "{}");
    return v && typeof v === "object" ? v : {};
  } catch {
    return {};
  }
}

function write(v: Record<string, number>) {
  try {
    localStorage.setItem(KEY, JSON.stringify(v));
  } catch {
    /* not counted */
  }
}

export function countError(cmd: string, kind: unknown) {
  if (cmd.startsWith("stats_") || countingOff()) return;
  const before = read();
  const after = addCount(before, cmd, kind);
  if (after !== before) write(after);
}

/** The counts since the last report, which starts again from nothing. */
export function takeErrors(): Record<string, number> {
  const v = read();
  write({});
  return v;
}
/** A report didn't arrive: its counts go with the next one. */
export function returnErrors(v: Record<string, number>) {
  if (!countingOff()) write(addCounts(read(), v));
}
