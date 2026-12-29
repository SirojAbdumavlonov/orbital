// Renaming several files at once: new names from a rule, checked before anything
// is renamed, and an order in which no name is ever taken. Pure; tested.

export interface RenameRule {
  /** Text to find in each name; empty changes nothing. */
  find: string;
  replace: string;
  /** Put before and after the name (before its ending). `{n}` counts up. */
  before: string;
  after: string;
  /** What `{n}` starts from. */
  start: number;
}
export const NO_RULE: RenameRule = { find: "", replace: "", before: "", after: "", start: 1 };

export interface NewName { from: string; to: string; problem: string | null }

const split = (name: string): [string, string] => {
  const tar = name.match(/\.tar\.[a-z0-9]+$/i)?.index;
  const dot = tar ?? name.lastIndexOf(".");
  return dot > 0 ? [name.slice(0, dot), name.slice(dot)] : [name, ""];
};

/** `names` in the order shown; `taken` is everything in the folder. */
export function newNames(names: string[], rule: RenameRule, taken: string[]): NewName[] {
  const width = String(rule.start + names.length - 1).length;
  const num = (t: string, i: number) => t.replaceAll("{n}", String(rule.start + i).padStart(width, "0"));
  const out = names.map((from, i) => {
    const swapped = rule.find ? from.replaceAll(rule.find, num(rule.replace, i)) : from;
    const [base, ext] = split(swapped);
    return { from, to: `${num(rule.before, i)}${base}${num(rule.after, i)}${ext}` };
  });
  const moving = new Set(names);
  const others = new Set(taken.filter((t) => !moving.has(t)));
  const count = new Map<string, number>();
  for (const o of out) count.set(o.to, (count.get(o.to) ?? 0) + 1);
  return out.map((o) => ({
    ...o,
    problem: !o.to.trim() || o.to === "." || o.to === ".." ? "Empty name"
      : /[/\p{Cc}]/u.test(o.to) ? "A name can't contain /"
      : new TextEncoder().encode(o.to).length > 255 ? "Too long"
      : count.get(o.to)! > 1 ? "Two files would get this name"
      : others.has(o.to) ? "Already in this folder" : null,
  }));
}

/**
 * The renames one by one, so that none lands on a name still in use: a → b, b → c
 * goes from the end, and a swap goes through a name nobody has.
 */
export function renameSteps(list: { from: string; to: string }[], taken: string[]): [string, string][] {
  const left = new Map(list.filter((r) => r.from !== r.to).map((r) => [r.from, r.to]));
  const used = new Set([...taken, ...left.values()]);
  const steps: [string, string][] = [];
  while (left.size) {
    const free = [...left].find(([, to]) => !left.has(to));
    if (free) {
      steps.push(free);
      left.delete(free[0]);
      continue;
    }
    // Only circles are left: step aside with one of them.
    const [from, to] = left.entries().next().value!;
    let aside = `.orbital-rename-${from}`.slice(0, 80);
    while (used.has(aside)) aside += "_";
    used.add(aside);
    steps.push([from, aside]);
    left.delete(from);
    left.set(aside, to);
  }
  return steps;
}
