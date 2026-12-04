import { flushSync } from "react-dom";
import { reducedMotion } from "./settings";

/** Close a page or tab with a short cross-fade, where the window can (else at once). */
export function closing(close: () => void) {
  const start = (document as Document & { startViewTransition?: (f: () => void) => unknown }).startViewTransition;
  if (!start || reducedMotion()) return close();
  start.call(document, () => flushSync(close));
}
