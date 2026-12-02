// Which tab to show after closing one: the one you were on before it (if
// it's still open), else the one to its left. Pure; tested.

/** Visits per connection, newest last, a few dozen at most. */
const visits: Record<string, string[]> = {};

export function noteVisit(sessionId: string, tab: string) {
  const v = (visits[sessionId] ??= []);
  if (v[v.length - 1] === tab) return;
  v.push(tab);
  if (v.length > 40) v.splice(0, v.length - 40);
}

export function visitsOf(sessionId: string): string[] {
  return visits[sessionId] ?? [];
}

export function forgetVisits(sessionId: string) {
  delete visits[sessionId];
}

/**
 * `open`: the tabs in the strip, in order, the closed one included.
 * `history`: tabs visited, newest last.
 */
export function tabAfterClose(open: string[], history: string[], closed: string): string {
  const left = open.filter((t) => t !== closed);
  for (let i = history.length - 1; i >= 0; i--) {
    if (history[i] !== closed && left.includes(history[i])) return history[i];
  }
  const at = open.indexOf(closed);
  return (at > 0 ? open[at - 1] : left[0]) ?? "files";
}
