import type { CSSProperties } from "react";

/**
 * A server's label colour, handed to its dot as CSS variables. A connected
 * server keeps its colour while all is well; a warning or alarm overrides it
 * (the health rules in styles.css).
 */
export function labelStyle(colour: string | null | undefined): CSSProperties | undefined {
  if (!colour || !/^#[0-9a-f]{6}$/i.test(colour)) return undefined;
  return { "--label": colour, "--label-soft": `${colour}38` } as CSSProperties;
}
