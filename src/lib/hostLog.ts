import type { HostEvent, KeyAudit } from "./api";

// Activity → This server: what the server's own records say happened, whether
// or not Orbital did it. Filtering and naming only; nothing here is stored.

export type HostKind = HostEvent["kind"] | "all";

export const HOST_KINDS: { id: HostKind; label: string }[] = [
  { id: "all", label: "All" },
  { id: "signin", label: "Sign-ins" },
  { id: "failed", label: "Failed sign-ins" },
  { id: "sudo", label: "sudo" },
  { id: "su", label: "su" },
  { id: "account", label: "Accounts" },
  { id: "keys", label: "SSH key files" },
  { id: "cron", label: "Crontabs" },
];

export const HOST_HOURS = [
  { hours: 24, label: "Last 24 hours" },
  { hours: 72, label: "Last 3 days" },
  { hours: 168, label: "Last 7 days" },
  { hours: 336, label: "Last 14 days" },
] as const;

/** The events a filter keeps, newest first as given. Pure; tested. */
export function filterHost(events: HostEvent[], kind: HostKind, onlyBad: boolean, q: string): HostEvent[] {
  const n = q.trim().toLowerCase();
  return events.filter(
    (e) =>
      (kind === "all" || e.kind === kind) &&
      (!onlyBad || e.bad) &&
      (!n || [e.title, e.detail, e.user, e.address, e.key ?? ""].some((x) => x.toLowerCase().includes(n))),
  );
}

/** Fingerprint → who has the key now. A sign-in key missing here was used with a key that is no longer (or never was) allowed. Pure; tested. */
export function keyNames(audit: KeyAudit | null): Map<string, string> {
  const names = new Map<string, string>();
  for (const k of audit?.keys ?? []) {
    if (!k.fingerprint) continue;
    const label = `${k.user}${k.comment ? ` (${k.comment})` : ""}`;
    names.set(k.fingerprint, names.has(k.fingerprint) ? `${names.get(k.fingerprint)}, ${label}` : label);
  }
  return names;
}

/** What to show for the key a sign-in used. Pure; tested. */
export function keyText(key: string | null, names: Map<string, string>, known: boolean): { text: string; unknown: boolean } {
  if (!key) return { text: "", unknown: false };
  const name = names.get(key);
  if (name) return { text: name, unknown: false };
  return { text: key, unknown: known };
}

/** How many events a filter hides, for the "n more" hint. */
export function countBad(events: HostEvent[]): number {
  return events.filter((e) => e.bad).length;
}
