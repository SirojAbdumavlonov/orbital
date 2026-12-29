import type { ILinkProvider, Terminal } from "@xterm/xterm";
import { useStore } from "../store";
import { api, asApiError } from "./api";
import { parentPath } from "./format";
import { PathHit, pathsIn } from "./pathLinks";
import { mod } from "./platform";

/** Underlines paths under the pointer. A path may run over several rows of a narrow terminal. */
export function pathLinks(term: Terminal, home: () => string, open: (h: PathHit) => void): ILinkProvider {
  return {
    provideLinks(y, done) {
      const b = term.buffer.active;
      let from = y - 1, to = y - 1;
      while (from > 0 && b.getLine(from)?.isWrapped && y - from < 20) from--;
      while (b.getLine(to + 1)?.isWrapped && to - y < 20) to++;
      let text = "";
      // Wide characters take two cells but are one here, so each character remembers its cell.
      const cells: { x: number; y: number }[] = [];
      for (let r = from; r <= to; r++) {
        const line = b.getLine(r);
        for (let x = 0; line && x < term.cols; x++) {
          const c = line.getCell(x);
          if (!c || c.getWidth() === 0) continue;
          const chars = c.getChars() || " ";
          for (let k = 0; k < chars.length; k++) cells.push({ x: x + 1, y: r + 1 });
          text += chars;
        }
      }
      const hits = pathsIn(text.trimEnd(), home());
      done(hits.map((h) => ({
        text: text.slice(h.start, h.end),
        range: { start: cells[h.start], end: cells[h.end - 1] },
        decorations: { pointerCursor: true, underline: true },
        activate: (e: MouseEvent) => { if (mod(e)) open(h); },
      })));
    },
  };
}

/** A folder in Files, a file in the editor at its line. */
export async function openPath(sid: string, h: PathHit) {
  const st = useStore.getState();
  const s = st.sessions[sid];
  if (!s) return;
  const show = () => { st.setActive(sid); st.setTab(sid, "files"); };
  let folder = h.path === "/";
  try {
    const there = folder ? [] : await api.listDir(sid, parentPath(h.path));
    const e = there.find((x) => x.path === h.path);
    if (!e && !folder) throw new Error("It isn't on the server.");
    // A link may lead to either: only a folder can be listed.
    if (e) folder = e.kind === "dir" || (e.kind === "symlink" && await api.listDir(sid, h.path).then(() => true, () => false));
  } catch (e) {
    return st.toast({ kind: "info", title: `Can't open ${h.path}`, body: e instanceof Error ? e.message : asApiError(e).message });
  }
  st.patch(sid, { cwd: folder ? h.path : parentPath(h.path) });
  show();
  if (!folder) await st.openFile(sid, h.path, h.line ?? undefined);
}
