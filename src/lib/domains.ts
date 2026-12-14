import type { DnsAccount, DnsZone, Domain } from "./api";

export const PROVIDER_NAME = { cloudflare: "Cloudflare", namecheap: "Namecheap" } as const;

/** One domain as the list shows it: what was saved and what a connected account knows. */
export interface DomainRow {
  name: string;
  saved: Domain | null;
  /** The connected account that manages its records, if any. */
  zone: { account: DnsAccount; zone: DnsZone } | null;
  registrar: string | null;
  expires: string | null;
  /** Who serves its DNS. */
  dnsAt: string | null;
}

/**
 * Saved domains and the domains of connected accounts, one row per name,
 * soonest expiry first. Typed details win over looked-up ones.
 */
export function domainRows(saved: Domain[], accounts: DnsAccount[], zones: Record<string, DnsZone[] | { error: string }>): DomainRow[] {
  const found = new Map<string, DomainRow["zone"]>();
  const expiry = new Map<string, { expires: string; provider: string }>();
  for (const account of accounts) {
    const list = zones[account.id];
    if (!Array.isArray(list)) continue;
    for (const zone of list) {
      const name = zone.name.toLowerCase();
      if (!found.has(name)) found.set(name, { account, zone });
      if (zone.expires) expiry.set(name, { expires: zone.expires, provider: PROVIDER_NAME[account.kind] });
    }
  }
  const names = new Set([...saved.map((d) => d.name), ...found.keys()]);
  const rows = [...names].map((name): DomainRow => {
    const d = saved.find((x) => x.name === name) ?? null;
    const zone = found.get(name) ?? null;
    const own = expiry.get(name);
    return {
      name,
      saved: d,
      zone,
      registrar: d?.registrar ?? own?.provider ?? d?.found.registrar ?? null,
      expires: d?.expires ?? own?.expires ?? d?.found.expires ?? null,
      dnsAt: d?.dnsHost ?? (zone && zone.zone.status === "active" ? PROVIDER_NAME[zone.account.kind] : null),
    };
  });
  return rows.sort((a, b) => (a.expires ?? "9999").localeCompare(b.expires ?? "9999") || a.name.localeCompare(b.name));
}

/** Whole days from today until `YYYY-MM-DD`; negative once it has passed. */
export function daysLeft(expires: string, now = new Date()): number {
  const today = Date.UTC(now.getFullYear(), now.getMonth(), now.getDate());
  return Math.round((Date.parse(`${expires}T00:00:00Z`) - today) / 86_400_000);
}

export type ExpiryLevel = "expired" | "urgent" | "soon" | "fine";
export const expiryLevel = (days: number): ExpiryLevel => (days < 0 ? "expired" : days <= 7 ? "urgent" : days <= 30 ? "soon" : "fine");

export function expiryText(days: number): string {
  if (days < 0) return "expired";
  if (days === 0) return "expires today";
  if (days === 1) return "expires tomorrow";
  return `in ${days} days`;
}

/** Which domains to warn about now: within 30 days (or past), each at most once a day. */
export function dueWarnings(rows: DomainRow[], warned: Record<string, string>, now = new Date()) {
  const today = now.toISOString().slice(0, 10);
  return rows.flatMap((r) => {
    if (!r.expires || warned[r.name] === today) return [];
    const days = daysLeft(r.expires, now);
    // Long gone: it was said when it happened.
    return days <= 30 && days > -30 ? [{ name: r.name, days, registrar: r.registrar }] : [];
  });
}
