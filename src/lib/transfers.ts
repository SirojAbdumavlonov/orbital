import { create } from "zustand";
import { api, asApiError, currentSession, whenReconnected } from "./api";
import { runJob, useJobs } from "./jobs";

// The transfer queue: uploads and downloads wait here and run two at a time,
// whichever tab the user is on. Each running one is a job (progress, Stop,
// the "done" toast); one that fails stays in the list with Retry.

export type TransferKind = "upload" | "download" | "folder";

export interface Transfer {
  id: string;
  kind: TransferKind;
  sid: string;
  /** File or folder name, for the list. */
  name: string;
  /** Path on the server. */
  remote: string;
  /** Path on this computer. */
  local: string;
  status: "waiting" | "running" | "failed";
  error?: string;
  /** It failed because the server's connection went away: it goes on by itself once that's back. */
  lost?: boolean;
  /** Called when it finishes (a folder listing reloads itself). Not saved. */
  onDone?: () => void;
}

/** How many run at once: more would only share the same connection's bandwidth. */
export const MAX_RUNNING = 2;

/** The waiting transfers that may start now, oldest first. Pure; tested. */
export function startable(items: Pick<Transfer, "id" | "status">[], max = MAX_RUNNING): string[] {
  const running = items.filter((t) => t.status === "running").length;
  return items.filter((t) => t.status === "waiting").slice(0, Math.max(0, max - running)).map((t) => t.id);
}

/** Drops in a row without a byte moving before it gives up (each one already waited for a reconnect). */
const MAX_STALLS = 2;

/**
 * Repeat a transfer that loses its connection for as long as each try gets further than the
 * one before; the engine goes on from what is already there. `moved`: bytes so far. Tested.
 */
export async function keepGoing<T>(run: () => Promise<T>, moved: () => number): Promise<T> {
  let best = 0;
  for (let stalls = 0; ; ) {
    try {
      return await run();
    } catch (e) {
      if (asApiError(e).kind !== "NotConnected") throw e;
      const now = moved();
      stalls = now > best ? 0 : stalls + 1;
      best = Math.max(best, now);
      if (stalls >= MAX_STALLS) throw e;
    }
  }
}

/** Bytes the running job with this key has moved. */
export const movedBy = (key: string) => useJobs.getState().jobs.find((j) => j.key === key && j.status === "running")?.transfer?.bytes ?? 0;

/** "Uploading a.txt", "Downloading b.iso". Pure. */
export function transferTitle(t: Pick<Transfer, "kind" | "name">): string {
  return `${t.kind === "upload" ? "Uploading" : "Downloading"} ${t.name}`;
}

interface TransferState {
  items: Transfer[];
}

export const useTransfers = create<TransferState>(() => ({ items: [] }));

let seq = 0;
const patch = (id: string, p: Partial<Transfer>) =>
  useTransfers.setState((s) => ({ items: s.items.map((t) => (t.id === id ? { ...t, ...p } : t)) }));
const drop = (id: string) => useTransfers.setState((s) => ({ items: s.items.filter((t) => t.id !== id) }));

const size = (n: number) => (n > 1048576 ? `${(n / 1048576).toFixed(1)} MB` : `${Math.max(1, Math.round(n / 1024))} KB`);

async function run(t: Transfer) {
  patch(t.id, { status: "running", error: undefined, lost: false });
  const key = `transfer:${t.id}`;
  const done = (n: number) => `${t.kind === "upload" ? "Uploaded" : "Downloaded"} ${t.name} (${size(n)})`;
  try {
    await runJob(
      (p) =>
        t.kind === "folder" ? api.downloadFolder(t.sid, t.remote, t.local, p)
        : keepGoing(() => (t.kind === "upload" ? api.upload(t.sid, t.local, t.remote, p) : api.download(t.sid, t.remote, t.local, p)), () => movedBy(key)),
      { key, title: transferTitle(t), sid: t.sid, quietHere: false, done },
    );
    drop(t.id);
    t.onDone?.();
  } catch (e) {
    const err = asApiError(e);
    // A transfer the user stopped isn't kept; a failed one can be tried again.
    if (err.kind === "Cancelled") drop(t.id);
    else patch(t.id, { status: "failed", error: err.message, lost: err.kind === "NotConnected" });
    t.onDone?.();
  }
  pump();
}

function pump() {
  const items = useTransfers.getState().items;
  for (const id of startable(items)) {
    const t = items.find((x) => x.id === id);
    if (t) void run(t);
  }
}

/** Put a transfer in the queue; it starts when fewer than two are running. */
export function enqueue(t: Omit<Transfer, "id" | "status" | "error">): string {
  const id = `t${Date.now().toString(36)}${++seq}`;
  useTransfers.setState((s) => ({ items: [...s.items, { ...t, id, status: "waiting" }] }));
  pump();
  return id;
}

// A server is back: the transfers that lost it go on where they stopped.
whenReconnected(() => {
  for (const t of useTransfers.getState().items) if (t.lost && t.status === "failed" && currentSession(t.sid) !== t.sid) retryTransfer(t.id);
});

/** Try a failed transfer again. */
export function retryTransfer(id: string) {
  const t = useTransfers.getState().items.find((x) => x.id === id);
  if (!t) return;
  patch(id, { sid: currentSession(t.sid), status: "waiting", error: undefined, lost: false });
  pump();
}

/** Remove a waiting or failed transfer from the list. */
export function dismissTransfer(id: string) {
  const t = useTransfers.getState().items.find((x) => x.id === id);
  if (t && t.status !== "running") drop(id);
}

/** The queue entry a job belongs to, when it came from here. */
export function transferOfKey(key: string): Transfer | undefined {
  return key.startsWith("transfer:") ? useTransfers.getState().items.find((t) => `transfer:${t.id}` === key) : undefined;
}
