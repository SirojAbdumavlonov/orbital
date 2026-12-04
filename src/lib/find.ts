/** Where `query` appears in `text` (start offsets), ignoring case; no overlaps. Pure; tested. */
export function matchOffsets(text: string, query: string): number[] {
  const hay = text.toLowerCase();
  const needle = query.toLowerCase();
  const out: number[] = [];
  if (!needle) return out;
  for (let i = hay.indexOf(needle); i >= 0; i = hay.indexOf(needle, i + needle.length)) out.push(i);
  return out;
}

/** The next index when stepping through `count` matches, wrapping at both ends. Pure; tested. */
export const step = (at: number, by: number, count: number) => (count ? (at + by + count) % count : 0);

export const MAX_MATCHES = 1000;

/** Ranges of every visible match under `root`. Text inside one element only. */
export function findRanges(root: Element, query: string): Range[] {
  const out: Range[] = [];
  if (!query) return out;
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node && out.length < MAX_MATCHES; node = walker.nextNode()) {
    const parent = node.parentElement;
    // Hidden tabs stay in the page; terminals and the code editor search their own way.
    if (!parent || !parent.checkVisibility?.({ visibilityProperty: true }) || parent.closest(".xterm, .monaco-editor, .find-bar, script, style, option")) continue;
    for (const at of matchOffsets(node.textContent ?? "", query)) {
      const r = document.createRange();
      r.setStart(node, at);
      r.setEnd(node, at + query.length);
      out.push(r);
      if (out.length >= MAX_MATCHES) break;
    }
  }
  return out;
}
