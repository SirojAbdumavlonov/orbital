import { level, Level } from "./logs";

// "Group similar lines": a log of thousands of lines is usually a few messages said
// again and again. Lines that differ only in times, numbers, ids and addresses count
// as one. Pure; tested.

export interface LogGroup { shape: string; count: number; /** The newest line of this kind. */ last: string; level: Level }

const TIME = /\b\d{4}-\d\d-\d\d[T ]\d\d:\d\d:\d\d(?:[.,]\d+)?(?:Z|[+-]\d\d:?\d\d)?|\b(?:Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec)\s+\d{1,2}\s\d\d:\d\d:\d\d|\b\d{1,2}\/\w{3}\/\d{4}:\d\d:\d\d:\d\d(?: [+-]\d{4})?|\b\d\d:\d\d:\d\d(?:[.,]\d+)?/g;

export const shapeOf = (line: string) => line
  .replace(TIME, "‹time›")
  .replace(/\b[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}\b/gi, "‹id›")
  .replace(/\b(?=[0-9a-f]*\d)(?=[0-9a-f]*[a-f])[0-9a-f]{7,}\b/gi, "‹id›")
  // Not \b: "12ms" and "sshd[812]" count too, but not the digits in "web1" or "sha256".
  .replace(/(?<![A-Za-z_])\d+(?:\.\d+)*/g, "‹n›")
  .replace(/\s+/g, " ").trim();

/** Most frequent first; among equals the one seen last. */
export function groupLines(lines: string[]): LogGroup[] {
  const by = new Map<string, LogGroup & { at: number }>();
  lines.forEach((line, at) => {
    if (!line.trim()) return;
    const shape = shapeOf(line);
    const g = by.get(shape);
    if (g) { g.count++; g.last = line; g.at = at; }
    else by.set(shape, { shape, count: 1, last: line, level: level(line), at });
  });
  return [...by.values()].sort((a, b) => b.count - a.count || b.at - a.at).map(({ at: _, ...g }) => g);
}
