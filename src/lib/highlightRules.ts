import type { OutKind } from "./outputHighlight";

// Your own words to colour in command output, e.g. "OOM killed" as an error or
// "deployed" as done. Plain words, never patterns, so a rule can't hang the
// terminal; a rules file from someone else can only ever colour text.

export type RuleKind = "error" | "warn" | "ok";
export interface HighlightRule { kind: RuleKind; words: string[] }

export const MAX_RULES = 40;
export const MAX_WORDS = 20;
export const MAX_WORD = 60;
const KEY = "orbital.highlightRules";
const FILE_KIND = "orbital-highlight-rules";
const KINDS: RuleKind[] = ["error", "warn", "ok"];

/** Words as typed: split on commas or new lines, trimmed, no empties or repeats, bounded. */
export function parseWords(text: string): string[] {
  const out: string[] = [];
  for (const w of text.split(/[,\n]/)) {
    const t = w.trim().slice(0, MAX_WORD);
    if (t && !out.some((x) => x.toLowerCase() === t.toLowerCase())) out.push(t);
  }
  return out.slice(0, MAX_WORDS);
}

/** Only well-formed rules, bounded; anything else is dropped. */
export function cleanRules(raw: unknown): HighlightRule[] {
  if (!Array.isArray(raw)) return [];
  const out: HighlightRule[] = [];
  for (const r of raw) {
    const o = r as { kind?: unknown; words?: unknown } | null;
    if (!o || !KINDS.includes(o.kind as RuleKind) || !Array.isArray(o.words)) continue;
    const words = parseWords(o.words.filter((w): w is string => typeof w === "string").join("\n"));
    if (words.length) out.push({ kind: o.kind as RuleKind, words });
    if (out.length >= MAX_RULES) break;
  }
  return out;
}

const esc = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/** One matcher per rule, case-insensitive; a word made of letters and digits matches whole words only. */
export function compileRules(rules: HighlightRule[]): [OutKind, RegExp][] {
  return rules.map((r) => [
    r.kind,
    new RegExp(r.words.map((w) => (/^[\p{L}\p{N}_]/u.test(w) && /[\p{L}\p{N}_]$/u.test(w) ? `\\b${esc(w)}\\b` : esc(w))).join("|"), "giu"),
  ]);
}

let cache: [OutKind, RegExp][] | null = null;

export function loadRules(): HighlightRule[] {
  try { return cleanRules(JSON.parse(localStorage.getItem(KEY) ?? "[]")); } catch { return []; }
}

export function saveRules(rules: HighlightRule[]) {
  const clean = cleanRules(rules);
  localStorage.setItem(KEY, JSON.stringify(clean));
  cache = null;
}

/** The compiled rules, kept until they change. */
export function compiledRules(): [OutKind, RegExp][] {
  return (cache ??= compileRules(loadRules()));
}

export function rulesFile(rules: HighlightRule[]): string {
  return JSON.stringify({ kind: FILE_KIND, version: 1, rules: cleanRules(rules) }, null, 2);
}

export function readRulesFile(text: string): { ok: true; rules: HighlightRule[] } | { ok: false; why: string } {
  let v: unknown;
  try { v = JSON.parse(text); } catch { return { ok: false, why: "This isn't a highlight rules file." }; }
  const o = v as { kind?: unknown; rules?: unknown } | null;
  if (!o || typeof o !== "object" || o.kind !== FILE_KIND || !Array.isArray(o.rules)) return { ok: false, why: "This isn't a highlight rules file from Orbital." };
  const rules = cleanRules(o.rules);
  return rules.length ? { ok: true, rules } : { ok: false, why: "The file has no rules in it." };
}
