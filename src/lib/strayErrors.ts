// A promise nobody caught used to vanish into the console: the button the
// person pressed just did nothing. Show it once, in words, with the message
// copyable. Repeats of the same message within 15 s are dropped, and a burst
// is capped so a loop can't flood the screen.

const recent = new Map<string, number>();
let shown: number[] = [];

/** Whether this message should be shown now (pure apart from the clock passed in). */
export function shouldShow(message: string, now: number): boolean {
  const last = recent.get(message);
  if (last !== undefined && now - last < 15_000) return false;
  shown = shown.filter((t) => now - t < 60_000);
  if (shown.length >= 3) return false;
  recent.set(message, now);
  shown.push(now);
  return true;
}

export function resetStray() { recent.clear(); shown = []; }

/** The text to show for whatever was thrown. */
export function strayText(reason: unknown): string {
  if (reason && typeof reason === "object" && "message" in reason && typeof (reason as { message: unknown }).message === "string") {
    return (reason as { message: string }).message;
  }
  if (typeof reason === "string") return reason;
  try { return JSON.stringify(reason) ?? "Unknown error"; } catch { return "Unknown error"; }
}

export function watchStrayErrors(show: (title: string, body: string) => void) {
  window.addEventListener("unhandledrejection", (e) => {
    const text = strayText(e.reason).slice(0, 400);
    // Cancelled jobs and closed connections are not news.
    if (/cancel|abort|not connected/i.test(text)) return;
    console.error("Unhandled rejection:", e.reason);
    if (shouldShow(text, Date.now())) show("Something didn't work", text);
  });
}
