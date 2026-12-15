/** Two letters for a server's tile: "prod-web-01" → "PW", "staging" → "ST". */
export function initials(name: string): string {
  const words = name.split(/[^\p{L}\p{N}]+/u).filter((w) => /\p{L}/u.test(w));
  const letters = words.length > 1 ? [...words[0]][0] + [...words[1]][0] : [...(words[0] ?? name.replace(/[^\p{L}\p{N}]/gu, ""))].slice(0, 2).join("");
  return letters.toUpperCase() || "?";
}

/** The tile's colour: the server's own label colour, else one picked from its name (the same every time). */
export function tileColour(name: string, label?: string | null): string {
  if (label && /^#[0-9a-f]{6}$/i.test(label)) return label;
  let h = 0;
  for (const c of name) h = (h * 31 + c.charCodeAt(0)) >>> 0;
  return `var(--log-${(h % 6) + 1})`;
}
