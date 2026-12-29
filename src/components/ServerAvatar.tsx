import type { CSSProperties, ReactNode } from "react";
import { initials, tileColour } from "../lib/initials";

/** A server's tile: two letters on its colour, with a status dot passed in as `children`. */
export function ServerAvatar({ name, colour, children }: { name: string; colour?: string | null; children?: ReactNode }) {
  return (
    <span className="ava" data-own={colour ? "" : undefined} style={{ "--ava": tileColour(name, colour) } as CSSProperties}>
      <span aria-hidden="true">{initials(name)}</span>
      {children}
    </span>
  );
}
