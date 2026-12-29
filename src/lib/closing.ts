import { flushSync } from "react-dom";
import { reducedMotion } from "./settings";

/** Close a page or tab with a short cross-fade, where the window can (else at once). */
export function closing(close: () => void) {
  const start = (document as Document & { startViewTransition?: (f: () => void) => { ready: Promise<void> } }).startViewTransition;
  if (!start || reducedMotion()) return close();
  // `ready` fails when another cross-fade follows at once; that one is shown instead.
  start.call(document, () => flushSync(close)).ready.catch(() => {});
}
