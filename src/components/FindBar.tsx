import { ChevronDown, ChevronUp, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { findRanges, MAX_MATCHES, step } from "../lib/find";
import { isMac } from "../lib/platform";
import { findInTerminal } from "../lib/termFind";

type Highlights = { set(n: string, h: unknown): void; delete(n: string): void };
const highlights = (): Highlights | undefined => (globalThis as { CSS?: { highlights?: Highlights } }).CSS?.highlights;

/**
 * ⌘F (Ctrl+F on Windows and Linux): search the text of the page in view.
 * The code editor keeps its own search; a terminal is searched through its
 * scrollback (Ctrl+Shift+F there, since Ctrl+F belongs to the shell).
 */
export function FindBar() {
  const [open, setOpen] = useState(false);
  const [q, setQ] = useState("");
  const [at, setAt] = useState(0);
  const [count, setCount] = useState(0);
  const input = useRef<HTMLInputElement>(null);
  const terminal = useRef<Element | null>(null);

  useEffect(() => {
    const keys = (e: KeyboardEvent) => {
      if (e.key.toLowerCase() !== "f" || e.altKey || !(isMac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey)) return;
      const target = e.target as Element;
      if (target.closest?.(".monaco-editor")) return;
      const term = target.closest?.(".term-pane") ?? null;
      if (term && !isMac && !e.shiftKey) return;
      e.preventDefault();
      e.stopPropagation();
      if (!target.closest?.(".find-bar")) terminal.current = term;
      setOpen(true);
      setTimeout(() => input.current?.select(), 0);
    };
    window.addEventListener("keydown", keys, true);
    return () => window.removeEventListener("keydown", keys, true);
  }, []);

  const search = (index: number) => {
    const term = terminal.current;
    if (term?.isConnected) {
      const r = findInTerminal(term, q, index);
      setCount(r.count);
      setAt(r.at);
      return;
    }
    // The topmost layer: an open dialog, else the page in view.
    const root = document.querySelector(".modal") ?? [...document.querySelectorAll(".app > .main")].find((m) => (m as HTMLElement).offsetParent !== null) ?? document.body;
    const ranges = findRanges(root, q);
    const n = ranges.length;
    const i = n ? ((index % n) + n) % n : 0;
    setCount(n);
    setAt(i);
    const H = (globalThis as { Highlight?: new (...r: Range[]) => unknown }).Highlight;
    const hl = highlights();
    if (hl && H) {
      hl.delete("find");
      hl.delete("find-at");
      if (n) {
        hl.set("find", new H(...ranges));
        hl.set("find-at", new H(ranges[i]));
      }
    } else if (n) {
      const sel = window.getSelection();
      sel?.removeAllRanges();
      sel?.addRange(ranges[i].cloneRange());
    }
    ranges[i]?.startContainer.parentElement?.scrollIntoView({ block: "center", inline: "nearest" });
  };

  const close = () => {
    setOpen(false);
    highlights()?.delete("find");
    highlights()?.delete("find-at");
  };

  useEffect(() => {
    if (!open) return;
    const t = setTimeout(() => search(0), 120);
    return () => clearTimeout(t);
  }, [q, open]);

  if (!open) return null;
  return (
    <div className="find-bar" role="search" onPointerDownCapture={(e) => e.stopPropagation()}>
      <input
        ref={input}
        autoFocus
        className="input"
        placeholder={terminal.current ? "Find in terminal" : "Find on this page"}
        aria-label="Find"
        autoCapitalize="off"
        autoCorrect="off"
        spellCheck={false}
        value={q}
        onChange={(e) => setQ(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Escape") { e.stopPropagation(); close(); }
          if (e.key === "Enter") search(step(at, e.shiftKey ? -1 : 1, count));
        }}
      />
      <span className="faint find-count">{q ? (count ? `${at + 1} of ${count}${count >= MAX_MATCHES ? "+" : ""}` : "None") : ""}</span>
      <button className="icon-btn" aria-label="Previous match" disabled={!count} onClick={() => search(step(at, -1, count))}><ChevronUp size={14} /></button>
      <button className="icon-btn" aria-label="Next match" disabled={!count} onClick={() => search(step(at, 1, count))}><ChevronDown size={14} /></button>
      <button className="icon-btn" aria-label="Close search" onClick={close}><X size={14} /></button>
    </div>
  );
}
