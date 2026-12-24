// What the window itself keeps, for Settings → Export and import: which keys go
// into a file, and how they come back on another computer where servers have
// other ids. Nothing secret lives in these.

/** Kept once for the app. */
const GLOBAL = ["orbital.settings", "orbital.foldedGroups", "orbital.layout", "orbital.shownPanes", "orbital.tabOrder", "orbital.homeCards"];
/** Kept per server, as `<prefix><profile id>`. */
const PER_SERVER = ["orbital.bookmarks.", "orbital.favourites.", "orbital.profileScheme."];

type Store = Pick<Storage, "getItem" | "setItem" | "key" | "length">;

/** The window's data to put into an export. Per-server data goes only with the servers. Pure; tested. */
export function collectLocal(storage: Store, withPreferences: boolean, serverIds: string[]): Record<string, string> {
  const out: Record<string, string> = {};
  const take = (k: string) => {
    const v = storage.getItem(k);
    if (v !== null) out[k] = v;
  };
  if (withPreferences) GLOBAL.forEach(take);
  for (const id of serverIds) PER_SERVER.forEach((p) => take(p + id));
  return out;
}

/**
 * The entries of a file to write here: known keys only, per-server ones moved
 * to this computer's ids (dropped when the server isn't here), and never over
 * a server's existing bookmarks or favourites. Preferences are handled apart
 * (they're checked value by value). Pure; tested.
 */
export function localToWrite(local: Record<string, string>, ids: Record<string, string>, has: (key: string) => boolean): [string, string][] {
  const out: [string, string][] = [];
  for (const [key, value] of Object.entries(local)) {
    if (GLOBAL.includes(key)) {
      if (key !== "orbital.settings") out.push([key, value]);
      continue;
    }
    const prefix = PER_SERVER.find((p) => key.startsWith(p));
    const id = prefix ? ids[key.slice(prefix.length)] : undefined;
    if (prefix && id && !has(prefix + id)) out.push([prefix + id, value]);
  }
  return out;
}
