// A short "recent" list kept per server in localStorage: newest first, no
// repeats (any case), a fixed size. Used by log search; fine for any text box.

export function remember(list: string[], term: string, max = 8): string[] {
  const t = term.trim();
  if (!t) return list;
  return [t, ...list.filter((x) => x.toLowerCase() !== t.toLowerCase())].slice(0, max);
}

export function loadRecent(key: string): string[] {
  try {
    const v = JSON.parse(localStorage.getItem(key) ?? "[]");
    return Array.isArray(v) ? v.filter((x) => typeof x === "string").slice(0, 20) : [];
  } catch { return []; }
}

export function saveRecent(key: string, list: string[]) {
  try { localStorage.setItem(key, JSON.stringify(list)); } catch { /* this run only */ }
}
