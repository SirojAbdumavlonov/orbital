// OSC 52: how a program on the server (tmux, vim, neovim) puts text on the clipboard of the
// computer you're typing on. Only writing: a request to read the clipboard is never answered.

/** The longest base64 text taken (about 75 KB of text). */
export const MAX_OSC52 = 100_000;

/** The text to copy from an OSC 52 payload (`c;<base64>`), or null when there's nothing to copy. Pure; tested. */
export function parseOsc52(data: string): string | null {
  const at = data.indexOf(";");
  if (at < 0 || !/^[cpqs0-7]*$/.test(data.slice(0, at))) return null;
  const b64 = data.slice(at + 1);
  if (!b64 || b64.length > MAX_OSC52 || !/^[A-Za-z0-9+/]+={0,2}$/.test(b64)) return null;
  try {
    const bin = atob(b64);
    return new TextDecoder("utf-8", { fatal: true }).decode(Uint8Array.from(bin, (c) => c.charCodeAt(0))) || null;
  } catch {
    return null;
  }
}

/** One short line saying what landed on the clipboard, so a surprise copy is noticed before pasting. */
export function copiedPreview(text: string): string {
  const lines = text.replace(/\n$/, "").split("\n");
  const first = lines[0].length > 60 ? `${lines[0].slice(0, 60)}…` : lines[0];
  return lines.length > 1 ? `${first} (+${lines.length - 1} more lines)` : first;
}
