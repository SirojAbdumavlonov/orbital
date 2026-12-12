import { create } from "zustand";
import { api, asApiError } from "./api";
import { runJob } from "./jobs";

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
  patch(t.id, { status: "running", error: undefined });
  const done = (n: number) => `${t.kind === "upload" ? "Uploaded" : "Downloaded"} ${t.name} (${size(n)})`;
  try {
    await runJob(
      (p) =>
        t.kind === "upload" ? api.upload(t.sid, t.local, t.remote, p)
        : t.kind === "folder" ? api.downloadFolder(t.sid, t.remote, t.local, p)
        : api.download(t.sid, t.remote, t.local, p),
      { key: `transfer:${t.id}`, title: transferTitle(t), sid: t.sid, quietHere: false, done },
    );
    drop(t.id);
    t.onDone?.();
  } catch (e) {
    const err = asApiError(e);
    // A transfer the user stopped isn't kept; a failed one can be tried again.
    if (err.kind === "Cancelled") drop(t.id);
    else patch(t.id, { status: "failed", error: err.message });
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

/** Try a failed transfer again. */
export function retryTransfer(id: string) {
  patch(id, { status: "waiting", error: undefined });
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
