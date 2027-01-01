import type { FoundServer, Profile } from "./api";

/** The saved server this one already is, by any of its addresses or names. Guests behind a Proxmox server count only through it. */
export function savedAs(f: FoundServer, profiles: Profile[], via: string | null = null): Profile | null {
  const all = [f.host, ...f.also].filter((x): x is string => !!x).map((x) => x.toLowerCase());
  const same = profiles.filter((p) => p.protocol === "sftp" && all.includes(p.host.toLowerCase().replace(/\.$/, "")));
  // Private addresses repeat between networks: one reached another way may be another machine.
  return (via ? same.find((p) => p.jumpProfileId === via) ?? same.find((p) => !p.jumpProfileId) : same.find((p) => !p.jumpProfileId)) ?? null;
}
