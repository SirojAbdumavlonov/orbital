import { matchOffsets } from "./find";

/** The parts of xterm's Terminal that searching needs. */
export interface Searchable {
  buffer: { active: { length: number; getLine(y: number): { translateToString(trim: boolean): string } | undefined } };
  select(column: number, row: number, length: number): void;
  scrollToLine(line: number): void;
  clearSelection(): void;
  rows: number;
}

const live = new Map<Element, Searchable>();

export function searchableTerminal(pane: Element, term: Searchable) {
  live.set(pane, term);
  return () => { live.delete(pane); };
}

/** Select the match `index` (counted from the newest line upwards) in the pane's terminal. Tested. */
export function searchBuffer(term: Searchable, query: string, index: number): { count: number; at: number } {
  const found: [number, number][] = [];
  const b = term.buffer.active;
  for (let y = b.length - 1; y >= 0 && found.length < 1000; y--) {
    const xs = matchOffsets(b.getLine(y)?.translateToString(true) ?? "", query);
    for (let i = xs.length - 1; i >= 0; i--) found.push([y, xs[i]]);
  }
  if (!found.length) {
    term.clearSelection();
    return { count: 0, at: 0 };
  }
  const at = ((index % found.length) + found.length) % found.length;
  const [y, x] = found[at];
  term.scrollToLine(Math.max(0, y - Math.floor(term.rows / 2)));
  term.select(x, y, query.length);
  return { count: found.length, at };
}

export function findInTerminal(pane: Element, query: string, index: number) {
  const term = live.get(pane);
  return term ? searchBuffer(term, query, index) : { count: 0, at: 0 };
}
