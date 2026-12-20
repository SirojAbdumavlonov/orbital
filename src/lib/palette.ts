// The 256-colour palette (the xterm one): 16 base colours, a 6×6×6 cube and 24 greys.
// Used by the label colour picker's "more colours" dialog. Pure; tested.

const BASE = [
  "#000000", "#cd3131", "#0dbc79", "#e5e510", "#2472c8", "#bc3fbc", "#11a8cd", "#e5e5e5",
  "#666666", "#f14c4c", "#23d18b", "#f5f543", "#3b8eea", "#d670d6", "#29b8db", "#ffffff",
];

const hex = (n: number) => n.toString(16).padStart(2, "0");

export function palette256(): string[] {
  const out = [...BASE];
  const level = (i: number) => (i === 0 ? 0 : 55 + i * 40);
  for (let r = 0; r < 6; r++)
    for (let g = 0; g < 6; g++)
      for (let b = 0; b < 6; b++) out.push(`#${hex(level(r))}${hex(level(g))}${hex(level(b))}`);
  for (let i = 0; i < 24; i++) out.push(`#${hex(8 + i * 10).repeat(3)}`);
  return out;
}
