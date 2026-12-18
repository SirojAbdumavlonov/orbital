import { api, asApiError, type Profile } from "./api";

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


/** The saved servers an action can run on: the ones reached over SSH. */
export const accessServers = (profiles: Profile[]) => profiles.filter((p) => (p.protocol ?? "sftp") === "sftp");
