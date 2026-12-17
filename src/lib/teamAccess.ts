import { api, asApiError, type Profile, type TeamAccess } from "./api";

/** What is known about one server and one teammate. */
export type RowState =
  | { kind: "checking" }
  | { kind: "working" }
  | { kind: "none" | "current" | "old" | "expired"; user: string; until: string | null }
  | { kind: "error"; message: string };

export const fromAccess = (a: TeamAccess): RowState => ({ kind: a.state, user: a.user, until: a.until });

/** Can they sign in there, with any key that was theirs? */
export const hasAccess = (s: RowState | undefined) => s?.kind === "current" || s?.kind === "old";

/** Is there a line of theirs to take off the server? An expired one still is. */
export const hasKey = (s: RowState | undefined) => hasAccess(s) || s?.kind === "expired";

/** Why a server couldn't be looked at, in words for this dialog. */
export function whyNot(e: unknown): string {
  const err = asApiError(e);
  switch (err.kind) {
    case "CredentialsRequired":
    case "AuthFailed":
      return "It needs a password or passphrase that isn't saved. Connect to it once, then check again.";
    case "UnknownHostKey":
      return "You haven't confirmed this server's fingerprint yet. Connect to it once, then check again.";
    case "HostKeyMismatch":
      return "This server's fingerprint changed, so Orbital won't connect to it until you have looked into that.";
    default:
      return err.message.replace(/^Invalid input: /, "");
  }
}

/**
 * Runs `fn` on a session for the profile: the one that is already open, or a new one that is
 * closed again afterwards.
 */
export async function onServer<T>(
  profileId: string,
  open: () => string | null,
  fn: (sessionId: string) => Promise<T>,
  io: { connect: (id: string) => Promise<{ id: string }>; disconnect: (id: string) => Promise<unknown> } = api,
): Promise<T> {
  const have = open();
  if (have) return fn(have);
  const sid = (await io.connect(profileId)).id;
  try {
    return await fn(sid);
  } finally {
    await io.disconnect(sid).catch(() => {});
  }
}

/** Runs `fn` for every item, at most `size` at a time. */
export async function inBatches<T>(items: T[], size: number, fn: (item: T) => Promise<void>): Promise<void> {
  const queue = [...items];
  await Promise.all(
    Array.from({ length: Math.min(size, queue.length) }, async () => {
      for (let next = queue.shift(); next !== undefined; next = queue.shift()) await fn(next);
    }),
  );
}

/** The saved servers access can be given on. */
export const accessServers = (profiles: Profile[]) => profiles.filter((p) => (p.protocol ?? "sftp") === "sftp");

/** What a removal is about to do, from what the scan found. */
export function removalPlan(ids: string[], states: Record<string, RowState>) {
  return {
    checking: ids.some((id) => !states[id] || states[id].kind === "checking"),
    take: ids.filter((id) => hasKey(states[id])),
    unknown: ids.filter((id) => states[id]?.kind === "error"),
  };
}
