import type { Container, ImageUpdate } from "./api";

/** The check's answer for one container; null when it wasn't checked, or its image changed since. */
export function updateOf(c: Pick<Container, "id" | "image">, list: ImageUpdate[] | null): ImageUpdate | null {
  return list?.find((u) => u.container.startsWith(c.id) && u.image === c.image) ?? null;
}

export const isOutdated = (u: ImageUpdate | null) => u?.state === "newer" || u?.state === "downloaded";

/** One sentence on a check: what's behind, and what couldn't be asked. */
export function updateSummary(list: ImageUpdate[]): string {
  const old = list.filter(isOutdated).length;
  const unknown = list.filter((u) => u.state === "unknown").length;
  const a = old === 0 ? "No newer images found" : old === 1 ? "1 container has a newer image" : `${old} containers have a newer image`;
  return unknown ? `${a}; ${unknown} couldn't be checked` : a;
}
