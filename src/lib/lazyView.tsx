import { type JSX, ComponentProps, ComponentType, lazy, ReactNode, Suspense, useState } from "react";
import { Skeleton } from "../components/ui";

/**
 * The current value of `make`, replaced by a new one when it reports a
 * failure. React.lazy remembers a failed load for good, so without this
 * "Try again" would show the same error without loading anything.
 */
export function renewOnFailure<T>(make: (failed: () => void) => T): () => T {
  let current: T;
  const renew = () => { current = make(renew); };
  renew();
  return () => current;
}

const PAGE = <div className="view lazy-wait"><Skeleton rows={8} /></div>;

/**
 * A page (or a heavy part of one) loaded the first time it's shown:
 * `lazyView(() => import("./views/DockerView").then((m) => m.DockerView))`.
 * A failed load goes to the nearest CrashGuard, whose Try again loads afresh.
 */
export function lazyView<T extends ComponentType<any>>(load: () => Promise<T>, wait: ReactNode = PAGE): (p: ComponentProps<T>) => JSX.Element {
  const current = renewOnFailure((failed) =>
    lazy<ComponentType<any>>(() => load().then((c) => ({ default: c }), (e) => { failed(); throw e; })));
  return function LazyView(props: ComponentProps<T>) {
    // Picked once per mount. Suspense sits inside, so waiting doesn't discard this choice.
    const [View] = useState(() => current());
    return <Suspense fallback={wait}><View {...props} /></Suspense>;
  };
}
