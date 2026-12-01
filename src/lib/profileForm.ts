import type { AuthMethod, LocalKey, ProfileInput } from "./api";

/** The key to suggest for a new server: the usual names first. */
export function suggestKey(keys: LocalKey[]): LocalKey | null {
  for (const name of ["id_ed25519", "id_ecdsa", "id_rsa"]) {
    const k = keys.find((x) => x.name === name);
    if (k) return k;
  }
  return keys[0] ?? null;
}

/** How a new server signs in until the user chooses: with a key if this computer has one. */
export function defaultSignIn(keys: LocalKey[]): { authMethod: AuthMethod; keyPath: string | null } {
  const k = suggestKey(keys);
  return k ? { authMethod: "key", keyPath: k.path } : { authMethod: "password", keyPath: null };
}

/** Whether the form now points to another server or account, so its saved passwords won't be used (profiles.rs `same_account`). */
export function accountChanged(saved: ProfileInput, f: ProfileInput): boolean {
  return (saved.protocol ?? "sftp") !== (f.protocol ?? "sftp")
    || saved.host.toLowerCase() !== f.host.trim().toLowerCase()
    || (saved.port ?? null) !== (f.port ?? null)
    || saved.username !== f.username.trim();
}

const SUDO: Record<string, string> = { password: "sudo with password", noPassword: "sudo without password", never: "no admin access" };

/** What's set under Advanced, for its closed heading; only what differs from the usual. */
export function advancedSummary(f: ProfileInput, usualPort: number, jump: string | null): string[] {
  const ssh = (f.protocol ?? "sftp") === "sftp";
  return [
    f.name ? `named ${f.name}` : "",
    ssh && f.port && f.port !== usualPort ? `port ${f.port}` : "",
    ssh && jump ? `through ${jump}` : "",
    ssh ? SUDO[f.sudoMode ?? "auto"] ?? "" : "",
    ssh && f.initialPath ? `opens ${f.initialPath}` : "",
    f.groupName ? `in ${f.groupName}` : "",
  ].filter(Boolean);
}
