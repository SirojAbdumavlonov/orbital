import type { CloudflareAccount, DnsRecord, DnsRecordInput, DnsZone } from "./api";

export type NameChange = { name: string; state: "create" | "change"; id: string | null; from: string | null; proxied: boolean; input: DnsRecordInput };
/** What New website has to do so one name leads to the server. */
export type NamePlan =
  | { name: string; state: "ok" }
  | NameChange
  | { name: string; state: "blocked"; why: string };

/** The domain at Cloudflare a name belongs to: the longest one that matches. */
export function coveringZone(name: string, all: { account: CloudflareAccount; zone: DnsZone }[]) {
  return all
    .filter(({ zone }) => name === zone.name || name.endsWith(`.${zone.name}`))
    .sort((a, b) => b.zone.name.length - a.zone.name.length || Number(b.zone.status === "active") - Number(a.zone.status === "active"))[0] ?? null;
}

/**
 * Compare a domain's records with what the site needs: every name answers with
 * `address` (`own` are all of the server's addresses), without Cloudflare's
 * proxy, so Let's Encrypt reaches the server. Records that say something else
 * on purpose (an alias, several addresses) are left to the person.
 */
export function planNames(names: string[], records: DnsRecord[], address: string, own: string[]): NamePlan[] {
  return names.map((name): NamePlan => {
    const at = (type: string) => records.filter((r) => r.name.toLowerCase() === name && r.type === type);
    const cname = at("CNAME")[0];
    if (cname) {
      const target = cname.content.toLowerCase().replace(/\.$/, "");
      if (!names.includes(target)) return { name, state: "blocked", why: `is an alias of ${cname.content}; change or delete it on the Domains page first` };
      if (!cname.proxied) return { name, state: "ok" };
      return { name, state: "change", id: cname.id, from: cname.content, proxied: true, input: { type: "CNAME", name, content: cname.content, ttl: 1, proxied: false, priority: null } };
    }
    const v6 = at("AAAA").find((r) => !own.includes(r.content));
    if (v6) return { name, state: "blocked", why: `also has an IPv6 address that isn't this server's (${v6.content}); delete that record on the Domains page first` };
    const a = at("A");
    if (a.length > 1) return { name, state: "blocked", why: `points at ${a.length} addresses; leave the right one on the Domains page first` };
    const input: DnsRecordInput = { type: "A", name, content: address, ttl: 1, proxied: false, priority: null };
    if (!a[0]) return { name, state: "create", id: null, from: null, proxied: false, input };
    if (a[0].content === address && !a[0].proxied) return { name, state: "ok" };
    return { name, state: "change", id: a[0].id, from: a[0].content, proxied: a[0].proxied, input };
  });
}
