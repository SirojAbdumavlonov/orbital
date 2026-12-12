import type { Snippet, SnippetInput } from "./api";

// Snippets travel between people as a small JSON file. Reading one is strict:
// only the four fields we know, as the right types, a bounded count. What the
// engine's own validation refuses (an empty name, a bad command) is refused
// again when each snippet is saved, so a file can never get past it.

const KIND = "orbital-snippets";
export const MAX_SNIPPETS = 200;

export function snippetFile(list: Pick<Snippet, "name" | "command" | "description" | "sudo">[]): string {
  return JSON.stringify(
    { kind: KIND, version: 1, snippets: list.map((s) => ({ name: s.name, command: s.command, description: s.description ?? null, sudo: s.sudo })) },
    null,
    2,
  );
}

/** The snippets in a file, or an error in plain words. */
export function readSnippetFile(text: string): { ok: true; snippets: SnippetInput[] } | { ok: false; why: string } {
  let v: unknown;
  try { v = JSON.parse(text); } catch { return { ok: false, why: "This isn't a snippets file." }; }
  const o = v as { kind?: unknown; snippets?: unknown } | null;
  if (!o || typeof o !== "object" || o.kind !== KIND || !Array.isArray(o.snippets)) return { ok: false, why: "This isn't a snippets file from Orbital." };
  if (o.snippets.length > MAX_SNIPPETS) return { ok: false, why: `Too many snippets (more than ${MAX_SNIPPETS}).` };
  const out: SnippetInput[] = [];
  for (const raw of o.snippets) {
    const s = raw as Record<string, unknown> | null;
    if (!s || typeof s.name !== "string" || typeof s.command !== "string") continue;
    out.push({
      name: s.name.slice(0, 200),
      command: s.command.slice(0, 20_000),
      description: typeof s.description === "string" ? s.description.slice(0, 2000) : null,
      sudo: s.sudo === true,
    });
  }
  return out.length ? { ok: true, snippets: out } : { ok: false, why: "The file has no snippets in it." };
}

/** A name not in `taken`: "Name" then "Name (2)", "Name (3)"… Case-insensitive. */
export function freeSnippetName(name: string, taken: Set<string>): string {
  const has = (n: string) => taken.has(n.toLowerCase());
  if (!has(name)) return name;
  for (let i = 2; ; i++) if (!has(`${name} (${i})`)) return `${name} (${i})`;
}
