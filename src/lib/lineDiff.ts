// The change between two texts as - and + lines with a little around them, for
// "Ask AI" about an edit that isn't saved yet. Pure; tested.

const AROUND = 3;
/** Beyond this many comparisons the changed middle is shown as removed, then added. */
const MAX_CELLS = 2_000_000;

export function lineDiff(before: string, after: string): string {
  const a = before.split("\n"), b = after.split("\n");
  let top = 0;
  while (top < a.length && top < b.length && a[top] === b[top]) top++;
  let end = 0;
  while (end < a.length - top && end < b.length - top && a[a.length - 1 - end] === b[b.length - 1 - end]) end++;
  const x = a.slice(top, a.length - end), y = b.slice(top, b.length - end);
  if (!x.length && !y.length) return "";
  type Row = [" " | "-" | "+", string];
  const mid: Row[] = [];
  if (x.length * y.length > MAX_CELLS) {
    x.forEach((l) => mid.push(["-", l]));
    y.forEach((l) => mid.push(["+", l]));
  } else {
    // The longest run of lines both have, in order.
    const w = y.length + 1;
    const len = new Uint32Array((x.length + 1) * w);
    for (let i = x.length - 1; i >= 0; i--)
      for (let j = y.length - 1; j >= 0; j--)
        len[i * w + j] = x[i] === y[j] ? len[(i + 1) * w + j + 1] + 1 : Math.max(len[(i + 1) * w + j], len[i * w + j + 1]);
    let i = 0, j = 0;
    while (i < x.length || j < y.length) {
      if (i < x.length && j < y.length && x[i] === y[j]) { mid.push([" ", x[i]]); i++; j++; }
      else if (i < x.length && (j >= y.length || len[(i + 1) * w + j] >= len[i * w + j + 1])) mid.push(["-", x[i++]]);
      else mid.push(["+", y[j++]]);
    }
  }
  const rows: Row[] = [
    ...a.slice(Math.max(0, top - AROUND), top).map((l): Row => [" ", l]),
    ...mid,
    ...a.slice(a.length - end, a.length - end + AROUND).map((l): Row => [" ", l]),
  ];
  // Long unchanged stretches in the middle are cut to what is near a change.
  const near = rows.map((_, k) => rows.slice(Math.max(0, k - AROUND), k + AROUND + 1).some((r) => r[0] !== " "));
  const out: string[] = [];
  rows.forEach((r, k) => {
    if (near[k]) out.push(r[0] + r[1]);
    else if (k > 0 && near[k - 1]) out.push("…");
  });
  return out.join("\n");
}

/** What of a file is asked about: what is selected, else all of it, else what is around the cursor. */
export function filePart(content: string, selected: string, cursor: number, max = 150): { text: string; lines: string | null } {
  if (selected.trim()) return { text: selected, lines: "the selected part" };
  const all = content.split("\n");
  if (all.length <= max) return { text: content, lines: null };
  const from = Math.max(0, Math.min(all.length - max, cursor - 1 - Math.floor(max / 2)));
  return { text: all.slice(from, from + max).join("\n"), lines: `lines ${from + 1} to ${from + max} of ${all.length}` };
}
