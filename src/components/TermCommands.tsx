import { Copy, CornerDownLeft, Search, Sparkles } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { took, type Ran } from "../lib/commandMarks";

const MOST = 60;

/**
 * The commands that ran in this terminal, newest first, and the server's shell
 * history below them. Picking one of the first scrolls to it; either can be typed
 * again at the prompt, where Enter stays the user's.
 */
export function TermCommands({ ran, history, onClose, onJump, onCopy, onAsk, onType }: { ran: Ran[]; history: string[]; onClose(): void; onJump(id: number): void; onCopy(id: number): void; onAsk(c: Ran): void; onType(text: string): void }) {
  const [q, setQ] = useState("");
  const [at, setAt] = useState(0);
  const box = useRef<HTMLDivElement>(null);
  const words = q.toLowerCase().split(/\s+/).filter(Boolean);
  const hit = (t: string) => words.every((w) => t.toLowerCase().includes(w));
  const here = ran.filter((c) => hit(c.text)).slice(0, MOST);
  // eslint-disable-next-line react-hooks/exhaustive-deps
  const past = useMemo(() => [...new Set(history)].filter((t) => hit(t)).slice(0, MOST), [history, q]);
  const count = here.length + past.length;
  useEffect(() => setAt(0), [q]);
  useEffect(() => { box.current?.querySelector(".on")?.scrollIntoView({ block: "nearest" }); }, [at]);
  useEffect(() => {
    const away = (e: MouseEvent) => { const t = e.target as Element; if (!box.current?.contains(t) && !t.closest?.(".term-cmds")) onClose(); };
    window.addEventListener("mousedown", away);
    return () => window.removeEventListener("mousedown", away);
  }, [onClose]);
  const pick = (i: number) => (i < here.length ? onJump(here[i].id) : past[i - here.length] !== undefined && onType(past[i - here.length]));
  return (
    <div className="term-commands" ref={box} role="dialog" aria-label="Commands that ran here">
      <label className="term-commands-find">
        <Search size={13} />
        <input
          autoFocus
          value={q}
          placeholder="Find a command"
          aria-label="Find a command"
          spellCheck={false}
          onChange={(e) => setQ(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Escape") onClose();
            else if (e.key === "ArrowDown") setAt((i) => Math.min(i + 1, count - 1));
            else if (e.key === "ArrowUp") setAt((i) => Math.max(i - 1, 0));
            else if (e.key === "Enter" && !e.nativeEvent.isComposing) pick(at);
            else return;
            e.preventDefault();
            e.stopPropagation();
          }}
        />
      </label>
      <div className="term-commands-list">
        <h5>In this terminal</h5>
        {here.length === 0 && <p className="faint">{q ? "Nothing matches." : "Commands you run here are listed with their time and output."}</p>}
        {here.map((c, i) => (
          <div key={c.id} className={`term-command ${i === at ? "on" : ""}`}>
            <button className="term-command-go" title="Scroll to it" onClick={() => onJump(c.id)}>
              <i className={c.running ? "running" : c.code ? "bad" : ""} />
              <span className="mono">{c.text}</span>
              <small>{c.running ? "running" : `${c.ended ? took(c.ended - c.started) : ""}${c.code ? ` · exit ${c.code}` : ""}`}</small>
            </button>
            <button className="icon-btn" aria-label="Copy output" title="Copy what it printed" onClick={() => onCopy(c.id)}><Copy size={12} /></button>
            <button className="icon-btn" aria-label="Ask AI about it" title="Ask an AI about this command and what it printed" onClick={() => onAsk(c)}><Sparkles size={12} /></button>
            <button className="icon-btn" aria-label="Type it again" title="Type it again (Enter runs it)" onClick={() => onType(c.text)}><CornerDownLeft size={12} /></button>
          </div>
        ))}
        {past.length > 0 && <h5>From the server's history</h5>}
        {past.map((t, i) => (
          <div key={t} className={`term-command ${here.length + i === at ? "on" : ""}`}>
            <button className="term-command-go" title="Type it (Enter runs it)" onClick={() => onType(t)}><i className="past" /><span className="mono">{t}</span></button>
          </div>
        ))}
      </div>
    </div>
  );
}
