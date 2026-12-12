// Dragging a file or folder from the Files list onto a server in the sidebar
// sends it there. Done with pointer events rather than the browser's own
// drag and drop, which the window's file-drop handler and some web views
// interfere with.

const THRESHOLD = 6;

/** The sidebar server row (its profile id) under a point, or null. */
export function serverAt(x: number, y: number): string | null {
  const el = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-tear-id]");
  return el?.dataset.tearId ?? null;
}

/**
 * Call from a row's pointer-down. If the pointer moves far enough it becomes a
 * drag: a label follows it, servers it passes over light up, and letting go on
 * one calls `onDrop` with its profile id. Returns nothing; a plain click is
 * untouched (`dragged()` says whether the click that follows was a drag).
 */
export function startFileDrag(ev: { button: number; clientX: number; clientY: number; target: EventTarget | null }, label: string, onDrop: (profileId: string) => void) {
  if (ev.button !== 0 || (ev.target as Element | null)?.closest("button, input, a, .entry-side")) return;
  const from = { x: ev.clientX, y: ev.clientY };
  let ghost: HTMLElement | null = null;
  let over: HTMLElement | null = null;
  const mark = (el: HTMLElement | null) => {
    if (over === el) return;
    over?.classList.remove("drop-target");
    over = el;
    over?.classList.add("drop-target");
  };
  const move = (e: PointerEvent) => {
    if (!ghost) {
      if (Math.hypot(e.clientX - from.x, e.clientY - from.y) < THRESHOLD) return;
      ghost = document.createElement("div");
      ghost.className = "file-ghost";
      ghost.textContent = label;
      document.body.appendChild(ghost);
      document.body.classList.add("file-dragging");
      dragging = true;
    }
    ghost.style.transform = `translate(${e.clientX + 12}px, ${e.clientY + 8}px)`;
    mark(document.elementFromPoint(e.clientX, e.clientY)?.closest<HTMLElement>("[data-tear-id]") ?? null);
  };
  const end = (e: PointerEvent) => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", end);
    window.removeEventListener("pointercancel", end);
    mark(null);
    ghost?.remove();
    document.body.classList.remove("file-dragging");
    if (ghost && e.type === "pointerup") {
      const pid = serverAt(e.clientX, e.clientY);
      if (pid) onDrop(pid);
    }
    // The click that follows a drag is not a click on the row.
    setTimeout(() => (dragging = false), 0);
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", end);
  window.addEventListener("pointercancel", end);
}

let dragging = false;
/** True while a file drag runs and for the click that ends it. */
export const dragged = () => dragging;
