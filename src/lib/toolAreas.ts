/** Where each always-available tool belongs in the "+" menu. */
export type Area = "monitor" | "web" | "security" | "system" | "data" | "more";

export const AREAS: { id: Area; label: string }[] = [
  { id: "monitor", label: "Health & logs" },
  { id: "web", label: "Web & apps" },
  { id: "data", label: "Data & backups" },
  { id: "security", label: "Security & access" },
  { id: "system", label: "System" },
  { id: "more", label: "Notes & AI" },
];

export const TOOL_AREA: Record<string, Area> = {
  checkup: "monitor", setup: "security", timeline: "monitor", alerts: "monitor", logs: "monitor", logins: "security", processes: "monitor", disks: "monitor", network: "monitor",
  requests: "web", stacks: "web", deploy: "web", tunnels: "web", ports: "security",
  backups: "data", caches: "data",
  secaudit: "security", sshkeys: "security", users: "security", sudo: "security",
  whydown: "monitor", statuspage: "web", compare: "monitor", confighistory: "system", system: "system", updates: "system", packages: "system", kernel: "system", cleanup: "system",
  notes: "more", agent: "more", aisessions: "more",
};

/** Software found on a server: its detected category ("Web server", "Database", …) mapped to an area. */
export function areaOfCategory(category: string): Area {
  const c = category.toLowerCase();
  if (/web|proxy|load balancer|container|docker|runtime|process manager/.test(c)) return "web";
  if (/data|cache|queue|search/.test(c)) return "data";
  if (/secur|firewall|access|ssh|cert/.test(c)) return "security";
  if (/monitor|log|network/.test(c)) return "monitor";
  return "system";
}

export interface SuggestInput {
  open: string[];
  /** Software found on the server, by id. */
  found: string[];
  diskPct: number | null;
  memPct: number | null;
  /** Load per core. */
  load: number | null;
  failedServices: number;
}

export interface Suggestion { id: string; why: string }

/**
 * Up to four tabs worth opening on this server now, most useful first,
 * each with the reason in a few words. Tabs already open aren't suggested.
 */
export function suggestTools(x: SuggestInput): Suggestion[] {
  const out: Suggestion[] = [];
  const add = (id: string, why: string) => {
    if (!x.open.includes(id) && !out.some((s) => s.id === id)) out.push({ id, why });
  };
  if (x.failedServices > 0) add("checkup", `${x.failedServices} service${x.failedServices === 1 ? "" : "s"} failed`);
  if (x.diskPct != null && x.diskPct >= 85) {
    add("cleanup", `disk ${Math.round(x.diskPct)}% full`);
    if (x.found.includes("docker")) add("docker", "images may be taking the space");
  }
  if ((x.memPct != null && x.memPct >= 90) || (x.load != null && x.load >= 1.5)) add("processes", x.memPct != null && x.memPct >= 90 ? `memory ${Math.round(x.memPct)}% used` : "the server is busy");
  for (const [id, why] of [["docker", "containers run here"], ["nginx", "websites are served here"], ["postgresql", "a database runs here"], ["mysql", "a database runs here"]] as const) {
    if (x.found.includes(id)) add(id, why);
  }
  add("checkup", "what to look at first");
  add("updates", "keep it patched");
  return out.slice(0, 4);
}
