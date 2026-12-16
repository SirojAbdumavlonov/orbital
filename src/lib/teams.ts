import type { Profile, Snippet, TeamItem, TeamRole } from "./api";

const RANK: Record<TeamRole, number> = { viewer: 0, member: 1, admin: 2, owner: 3 };
export const ROLE_LABEL: Record<TeamRole, string> = { viewer: "Viewer", member: "Member", admin: "Admin", owner: "Owner" };

/** May someone with role `me` invite people, or manage a person whose role is `them`? The team server decides; this only hides buttons it would refuse. */
export function canManage(me: TeamRole, them?: TeamRole): boolean {
  if (RANK[me] < RANK.admin) return false;
  return !them || me === "owner" || RANK[them] < RANK[me];
}

/** The roles `me` can give to someone. */
export function rolesFor(me: TeamRole): TeamRole[] {
  return (Object.keys(RANK) as TeamRole[]).filter((r) => me === "owner" || RANK[r] < RANK[me]);
}

/** What waits for the user's decision, and what is settled or only theirs to send. */
export function splitItems(items: TeamItem[]) {
  const needs = (i: TeamItem) => i.status === "new" || i.status === "changed" || i.status === "removed";
  return { review: items.filter(needs), shared: items.filter((i) => !needs(i)) };
}

export interface Shareable { key: string; kind: "server" | "snippet"; id: string; name: string; detail: string }

/** Saved SSH servers and snippets that aren't linked to anything in this team yet. */
export function shareable(profiles: Profile[], snippets: Snippet[], items: TeamItem[]): Shareable[] {
  const linked = new Set(items.filter((i) => i.localId && i.status !== "removed").map((i) => `${i.kind}:${i.localId}`));
  const all: Shareable[] = [
    ...profiles.filter((p) => (p.protocol ?? "sftp") === "sftp").map((p) => ({ key: `server:${p.id}`, kind: "server" as const, id: p.id, name: p.name, detail: `${p.username}@${p.host}:${p.port}` })),
    ...snippets.map((s) => ({ key: `snippet:${s.id}`, kind: "snippet" as const, id: s.id, name: s.name, detail: s.command.split("\n")[0] })),
  ];
  return all.filter((o) => !linked.has(o.key));
}
