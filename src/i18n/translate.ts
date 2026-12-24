// Translation at render time. English is written in the code as usual; the
// other languages are dictionaries keyed by the English text, with {0}, {1}…
// where something changes (a name, a number, an element). With no dictionary
// (English) everything passes through untouched.

export type Dictionary = Record<string, string>;

interface Pattern { re: RegExp; to: string; order: number[]; weight: number }

// Kept on globalThis: the dev server pre-bundles the JSX runtime with its own
// copy of this file, and both copies must see the one dictionary.
const state: { exact: Dictionary | null; patterns: Pattern[]; cache: Map<string, string | null> } = ((globalThis as any).__orbitalI18n ??= {
  exact: null,
  patterns: [],
  cache: new Map(),
});
const CACHE_MAX = 4000;

/** The text a key is looked up by: single spaces, none at the ends. */
export const normal = (s: string) => s.replace(/\s+/g, " ").trim();

const escape = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

export function setDictionary(d: Dictionary | null) {
  state.exact = d;
  state.cache.clear();
  state.patterns = [];
  for (const [en, to] of Object.entries(d ?? {})) {
    if (!/\{\d\}/.test(en)) continue;
    const parts = en.split(/\{(\d)\}/);
    const literal = parts.filter((_, i) => i % 2 === 0);
    // Too little fixed text would match anything, a server's name included: such
    // short patterns apply only to our own sentences, which hold an element.
    const weight = literal.join("").replace(/[^A-Za-z]/g, "").length;
    if (weight < 2) continue;
    const order = parts.filter((_, i) => i % 2 === 1).map(Number);
    const re = new RegExp(`^${literal.map(escape).join("([\\s\\S]*?)")}$`);
    state.patterns.push({ re, to, order, weight });
  }
  state.patterns.sort((a, b) => b.weight - a.weight);
}

export const translating = () => state.exact !== null;

/** The translation of a whole normalised string, or null when there is none. */
export function lookup(key: string): string | null {
  const { exact, patterns, cache } = state;
  if (!exact || !key) return null;
  const direct = exact[key];
  if (direct !== undefined) return direct;
  const known = cache.get(key);
  if (known !== undefined) return known;
  let out: string | null = null;
  const ours = key.includes("\u0001");
  for (const p of patterns) {
    if (p.weight < 3 && !ours) continue;
    const m = p.re.exec(key);
    if (!m) continue;
    // A pattern with hardly any words of its own ("{0} updates") fills only with
    // single values or counts: "Automatic security updates" is a name, not a count.
    if (p.weight < 10 && !ours && m.slice(1).some((v) => /\s/.test(v.trim()) && !/^\d/.test(v.trim()))) continue;
    const values: Record<number, string> = {};
    p.order.forEach((n, i) => {
      const v = m[i + 1];
      // What was filled in may itself be a word of ours ("Save", "root").
      values[n] = exact[normal(v)] !== undefined ? v.replace(normal(v), exact[normal(v)]) : v;
    });
    out = p.to.replace(/\{(\d)\}/g, (_, n) => values[Number(n)] ?? "");
    break;
  }
  if (cache.size >= CACHE_MAX) cache.clear();
  cache.set(key, out);
  return out;
}

/** Translate a string, keeping the spaces around it. */
export function tr(s: string): string {
  if (!state.exact || !/[A-Za-z]/.test(s)) return s;
  const key = normal(s);
  const to = lookup(key);
  if (to === null) return s;
  return `${/^\s/.test(s) ? " " : ""}${to}${/\s$/.test(s) ? " " : ""}`;
}

const MARK = /\u0001(\d+)\u0001/;

/**
 * Translate the children of one element as a sentence: text and numbers are
 * read together, elements stay where the translation puts them.
 */
export function translateChildren(children: unknown): unknown {
  if (!state.exact) return children;
  if (typeof children === "string") return tr(children);
  if (!Array.isArray(children)) return children;
  const nodes: unknown[] = [];
  let flat = "";
  let words = false;
  for (const c of children) {
    if (typeof c === "string" || typeof c === "number") {
      flat += c;
      if (typeof c === "string" && /[A-Za-z]/.test(c)) words = true;
    } else if (c !== null && c !== undefined && typeof c !== "boolean") {
      flat += `\u0001${nodes.length}\u0001`;
      nodes.push(c);
    }
  }
  if (!words) return children;
  const to = lookup(normal(flat));
  if (to === null) return children.map((c) => (typeof c === "string" ? tr(c) : c));
  const lead = /^\s/.test(flat) ? " " : "";
  const trail = /\s$/.test(flat) ? " " : "";
  const pieces = `${lead}${to}${trail}`.split(new RegExp(MARK.source, "g"));
  // Odd pieces are element numbers. Every element must survive, or keep the English.
  if (pieces.filter((_, i) => i % 2 === 1).length !== nodes.length) return children.map((c) => (typeof c === "string" ? tr(c) : c));
  return pieces.map((p, i) => (i % 2 === 1 ? nodes[Number(p)] : p));
}

const ATTRIBUTES = ["title", "placeholder", "aria-label", "alt"];
// Components get only these translated (some belong to libraries that draw them
// themselves). Our components' title, hint and the like are translated where
// they are drawn, so the English stays readable there for search.
const PASSED_ON = ["placeholder", "aria-label"];

/** The props to render with: translated text, and the English kept in `data-en` for code that reads it. */
export function translateProps(type: unknown, props: Record<string, unknown> | null): Record<string, unknown> | null {
  if (!state.exact || !props) return props;
  if (type === "code" || type === "pre" || type === "textarea" || type === "style" || type === "script") return props;
  // What the user wrote themselves (a note): never translated.
  if (props.translate === "no") return props;
  // Paths, commands and server data are shown in the code font: leave them.
  if (typeof props.className === "string" && /(^|\s)mono(\s|$)/.test(props.className) && typeof type === "string") return props;
  let out: Record<string, unknown> | null = null;
  const set = (k: string, v: unknown) => { (out ??= { ...props })[k] = v; };
  for (const k of typeof type === "string" ? ATTRIBUTES : PASSED_ON) {
    const v = props[k];
    if (typeof v !== "string") continue;
    const t = tr(v);
    if (t !== v) set(k, t);
  }
  const children = props.children;
  if (children !== undefined) {
    const t = translateChildren(children);
    const changed = Array.isArray(t) && Array.isArray(children) ? t.some((x, i) => x !== (children as unknown[])[i]) || t.length !== children.length : t !== children;
    if (changed) {
      set("children", t);
      if (typeof type === "string") {
        const en = typeof children === "string" ? children : Array.isArray(children) && children.every((c) => typeof c === "string" || typeof c === "number") ? children.join("") : null;
        if (en) set("data-en", en);
      }
    }
  }
  return out ?? props;
}
