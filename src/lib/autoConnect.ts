// Which servers Orbital opens by itself at launch (and visits in the
// background). Chosen per server in its settings, over the defaults in
// Settings → Starting Orbital. Kept on this computer in localStorage
// (`orbital.autoConnect.<profile id>` = "1" | "0"); nothing secret.

const KEY = "orbital.autoConnect.";
const HINT = "orbital.autoConnectHint";

/** The server's own choice, or null when it follows the default. */
export function autoConnectFor(profileId: string): boolean | null {
  try {
    const v = localStorage.getItem(KEY + profileId);
    return v === "1" ? true : v === "0" ? false : null;
  } catch {
    return null;
  }
}

export function setAutoConnect(profileId: string, value: boolean | null) {
  try {
    if (value === null) localStorage.removeItem(KEY + profileId);
    else localStorage.setItem(KEY + profileId, value ? "1" : "0");
  } catch { /* not remembered */ }
}

/** Whether a server is opened by itself: its own choice, else the default. Pure; tested. */
export function wantsAutoConnect(own: boolean | null, fallback: boolean): boolean {
  return own ?? fallback;
}

/** The saved places to reopen at launch. Pure; tested. */
export function placesToReopen<T extends { profileId: string }>(places: T[], own: (id: string) => boolean | null, fallback: boolean): T[] {
  return places.filter((p) => wantsAutoConnect(own(p.profileId), fallback));
}

/** Whether any server has been told to connect by itself, whatever the default. */
export function anyAutoConnect(ids: string[]): boolean {
  return ids.some((id) => autoConnectFor(id) === true);
}

/** First run only: a fresh install shows the hint once, until it is closed. */
export function hintState(): "show" | "done" | null {
  try {
    const v = localStorage.getItem(HINT);
    return v === "show" || v === "done" ? v : null;
  } catch {
    return null;
  }
}

export function setHintState(v: "show" | "done") {
  try { localStorage.setItem(HINT, v); } catch { /* shown again next time */ }
}

/** True when nothing of Orbital's is stored yet: a first start. Pure; tested. */
export function isFreshInstall(keys: string[]): boolean {
  return !keys.some((k) => k.startsWith("orbital."));
}
