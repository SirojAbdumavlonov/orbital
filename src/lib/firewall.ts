import { api, type FirewalldItem, type FirewalldStatus, type FirewalldZone } from "./api";

/** The server's firewall in one shape, whichever program it is. */
export interface FirewallState {
  tool: "ufw" | "firewalld";
  active: boolean;
  rules: number;
  /** What happens to incoming traffic no rule matches. */
  incoming: string | null;
}

const zoneRules = (z?: FirewalldZone) => (z ? z.services.length + z.ports.length + z.richRules.length : 0);

/** What a zone does with traffic no rule matches. */
export const zoneDefault = (z: FirewalldZone): string => (z.target === "ACCEPT" ? "allow" : z.target === "DROP" ? "deny" : "reject");

/** Read the firewall that is on, or else the installed one; "absent" when there is none. */
export async function readFirewall(sid: string, has: (id: string) => boolean): Promise<FirewallState | "absent"> {
  const ufw = has("ufw") ? await api.ufwStatus(sid) : null;
  if (ufw && (ufw.active || !has("firewalld"))) return { tool: "ufw", active: ufw.active, rules: ufw.rules.length, incoming: ufw.defaultIncoming };
  if (!has("firewalld")) return "absent";
  const st = await api.firewalldStatus(sid);
  const zone = st.zones.find((z) => z.name === st.outsideZone);
  return { tool: "firewalld", active: st.active, rules: zoneRules(zone), incoming: zone ? zoneDefault(zone) : null };
}

/** Zones worth showing: in use, or with something in them, the one this connection uses first. */
export function shownZones(st: FirewalldStatus): FirewalldZone[] {
  const used = st.zones.filter((z) => z.name === st.zone || z.name === st.defaultZone || z.interfaces.length > 0 || z.sources.length > 0);
  return used.sort((a, b) => Number(b.name === st.zone) - Number(a.name === st.zone) || a.name.localeCompare(b.name));
}

export interface FirewalldRow {
  item: FirewalldItem;
  what: string;
  action: "Allow" | "Drop" | "Reject" | "Rule";
  from: string;
}

/** One row per entry of a zone; a rich rule is read as far as it can be, otherwise shown as it is. */
export function zoneRows(z: FirewalldZone, servicePorts: Record<string, string[]>): FirewalldRow[] {
  const named = (s: string) => (servicePorts[s]?.length ? `${s} (${servicePorts[s].join(", ")})` : s);
  return [
    ...z.services.map((s): FirewalldRow => ({ item: { kind: "service", value: s }, what: named(s), action: "Allow", from: "Anywhere" })),
    ...z.ports.map((p): FirewalldRow => ({ item: { kind: "port", value: p }, what: p, action: "Allow", from: "Anywhere" })),
    ...z.richRules.map((r): FirewalldRow => {
      const item: FirewalldItem = { kind: "rich", value: r };
      const m = r.match(/^rule(?: priority="-?\d+")?(?: family="ipv[46]")?(?: source( NOT)? address="([^"]+)")?(?: (?:port port="([\d-]+)" protocol="(\w+)"|service name="([^"]+)"))? (accept|drop|reject)$/);
      if (!m) return { item, what: r, action: "Rule", from: "" };
      const [, not, address, port, proto, service, act] = m;
      return {
        item,
        what: port ? `${port}/${proto}` : service ? named(service) : "Everything",
        action: act === "accept" ? "Allow" : act === "drop" ? "Drop" : "Reject",
        from: address ? `${not ? "Everyone but " : ""}${address}` : "Anywhere",
      };
    }),
  ];
}
