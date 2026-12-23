import type { IDecoration, IMarker, Terminal } from "@xterm/xterm";

// Which commands ran in a terminal, where their output is, how long they took and
// (when the shell says so) how they ended. A command starts at Enter on a prompt
// line; it ends when a prompt that begins the same way is back. A shell that sends
// OSC 133 marks (fish, or bash and zsh with integration) says both exactly, with the
// exit code. Only what the terminal showed is read, so a password never gets here.
// The reading of lines is pure and tested; `CommandMarks` ties it to xterm.

/** The character a prompt ends with. */
const END = /[$#%>❯➜λ]\s*$/;

/** The part of a prompt that stays when the folder changes: `ann@web:` of `ann@web:~/app$ `. */
export function promptHead(prompt: string): string {
  const p = prompt.trimStart();
  const colon = p.indexOf(":");
  if (colon > 0 && /^[^\s:]+$/.test(p.slice(0, colon))) return p.slice(0, colon + 1);
  return /^\S+/.exec(p)?.[0] ?? "";
}

/** The prompt and the command on a line at Enter; null when it isn't a prompt line. `typed` is what the user typed, when known. */
export function commandOn(line: string, typed: string | null, last: string | null): { prompt: string; text: string } | null {
  const full = line.trimEnd();
  if (typed?.trim()) {
    // Not on screen (yet): a slow echo, or a password, which must never be read.
    if (!full.endsWith(typed.trimEnd())) return null;
    const prompt = line.slice(0, full.length - typed.trimEnd().length);
    return END.test(prompt) ? { prompt, text: typed.trim() } : null;
  }
  // From history (↑) or completed with Tab: what follows the prompt seen before, or a prompt's end.
  if (last && line.startsWith(last)) {
    const text = full.slice(last.length).trim();
    return text ? { prompt: last, text } : null;
  }
  const m = /^(.*?[$#%❯➜λ]\s)(.*\S)/.exec(full);
  return m && m[1].length <= 120 ? { prompt: m[1], text: m[2].trim() } : null;
}

/** Whether the line under the cursor is an empty prompt again after a command given at `prompt`. */
export function promptIsBack(before: string, after: string, prompt: string, command: string): boolean {
  if (after.trim() || !END.test(before)) return false;
  // The command's own line, before the server's newline arrives (`echo a >`).
  if (before.trimEnd() === `${prompt}${command}`.trimEnd()) return false;
  const head = promptHead(prompt);
  return !!head && before.trimStart().startsWith(head);
}

/** The program a command runs, for a message about it: never its arguments, which may hold a secret. */
export function programOf(command: string): string {
  const words = command.trim().split(/\s+/);
  while (words.length > 1 && (/^(sudo|doas|nohup|time|env|exec|nice)$/.test(words[0]) || /^\w+=/.test(words[0]) || /^-/.test(words[0]))) words.shift();
  if (/^\w+=/.test(words[0] ?? "")) return "The command";
  return (words[0] ?? "").split("/").pop()?.slice(0, 40) || "The command";
}

/** The line to scroll to for the previous (-1) or next (1) command, given the top line in view; null when there is none. */
export function jumpTarget(lines: number[], top: number, dir: -1 | 1): number | null {
  const found = lines.filter((l) => l >= 0 && (dir < 0 ? l < top : l > top));
  return found.length ? (dir < 0 ? Math.max(...found) : Math.min(...found)) : null;
}

/** "0.4 s", "12 s", "3 min 5 s", "2 h 4 min". */
export function took(ms: number): string {
  const s = ms / 1000;
  if (s < 10) return `${s.toFixed(1)} s`;
  if (s < 60) return `${Math.round(s)} s`;
  const m = Math.floor(s / 60);
  if (m < 60) return `${m} min ${Math.round(s % 60) % 60} s`;
  return `${Math.floor(m / 60)} h ${m % 60} min`;
}

/** Text of rows `from`…`to` (not included), with wrapped rows joined again. */
export function rowsText(row: (y: number) => { text: string; wrapped: boolean } | null, from: number, to: number): string {
  const out: string[] = [];
  for (let y = from; y < to; y++) {
    const r = row(y);
    if (!r) break;
    if (r.wrapped && out.length) out[out.length - 1] += r.text;
    else out.push(r.text);
  }
  return out.map((l) => l.trimEnd()).join("\n").replace(/\n+$/, "");
}

export interface Ran {
  id: number;
  text: string;
  started: number;
  /** null while it runs; also when a later command began before its end was seen. */
  ended: number | null;
  /** Exit code, only when the shell reports it. */
  code: number | null;
  running: boolean;
}
interface Entry extends Ran { prompt: string; start: IMarker; end: IMarker | null; deco?: IDecoration; el?: HTMLElement }

const KEEP = 200;

export class CommandMarks {
  private list: Entry[] = [];
  private seq = 0;
  private lastPrompt: string | null = null;
  /** The shell sends OSC 133: its word counts, not the look of the prompt. */
  private exact = false;
  private timer = 0;
  /** Typed and sent before the server echoed it: it counts once its line shows it. */
  private awaited: { typed: string; at: number; start: IMarker } | null = null;
  private osc: { dispose(): void };

  constructor(private term: Terminal, private line: () => { before: string; after: string }, private on: { change(): void; finished(c: Ran): void }) {
    this.osc = term.parser.registerOscHandler(133, (data) => {
      const [kind, code] = data.split(";");
      if (kind === "D") {
        this.exact = true;
        this.finish(code !== undefined && /^\d+$/.test(code) ? Number(code) : null);
      }
      return true;
    });
  }

  /** Enter is about to be sent. `typed` is the line as typed, when it is known. */
  enter(typed: string | null) {
    if (this.term.buffer.active.type !== "normal") return;
    const { before, after } = this.line();
    // A shell's grey suggestion or right-hand prompt stands apart from the command.
    const cmd = commandOn(before + (typed ? "" : after.split(/\s{3,}/)[0]), typed, this.lastPrompt);
    this.awaited?.start.dispose();
    this.awaited = null;
    if (!cmd) {
      const start = typed?.trim() ? this.term.registerMarker(0) : undefined;
      if (typed && start) this.awaited = { typed, at: Date.now(), start };
      return;
    }
    const start = this.term.registerMarker(0);
    if (start) this.add(cmd, start, Date.now());
  }

  private add(cmd: { prompt: string; text: string }, start: IMarker, started: number) {
    const running = this.list[this.list.length - 1];
    if (running?.running) { running.running = false; this.paint(running); }
    this.lastPrompt = cmd.prompt;
    const e: Entry = { id: ++this.seq, text: cmd.text, prompt: cmd.prompt, started, ended: null, code: null, running: true, start, end: null };
    this.list.push(e);
    start.onDispose(() => { this.list = this.list.filter((x) => x !== e); this.on.change(); });
    e.deco = this.term.registerDecoration({ marker: start, width: 1 });
    e.deco?.onRender((el) => { e.el = el; this.paint(e); });
    if (this.list.length > KEEP) this.list[0].start.dispose();
    this.on.change();
  }

  /** Output arrived. A timer, not a frame: a window out of view draws no frames, and that is when the end matters. */
  output() {
    const w = this.awaited;
    if (w) {
      const cmd = w.start.line >= 0 ? commandOn(this.rowAt(w.start.line), w.typed, this.lastPrompt) : null;
      const old = w.start.isDisposed || Date.now() - w.at > 10_000;
      if (cmd || old) this.awaited = null;
      if (cmd) this.add(cmd, w.start, w.at);
      else if (old) w.start.dispose();
    }
    if (this.timer || this.exact || !this.list[this.list.length - 1]?.running) return;
    this.timer = window.setTimeout(() => {
      this.timer = 0;
      const cur = this.list[this.list.length - 1];
      if (!cur?.running || this.term.buffer.active.type !== "normal") return;
      const { before, after } = this.line();
      if (promptIsBack(before, after, cur.prompt, cur.text)) this.finish(null);
    }, 80);
  }

  /** A line of the normal screen with the wrapped rows above it that it continues. */
  private rowAt(y: number): string {
    const b = this.term.buffer.normal;
    let text = "";
    for (let l = b.getLine(y); l; l = l.isWrapped ? b.getLine(--y) : undefined) text = l.translateToString(false) + text;
    return text;
  }

  private finish(code: number | null) {
    const cur = this.list[this.list.length - 1];
    if (!cur?.running) return;
    cur.running = false;
    cur.ended = Date.now();
    cur.code = code;
    cur.end = this.term.registerMarker(0) ?? null;
    this.paint(cur);
    this.on.change();
    this.on.finished(cur);
  }

  /** The shell is gone, so nothing in it runs any more. */
  stop() {
    const cur = this.list[this.list.length - 1];
    if (cur?.running) { cur.running = false; this.paint(cur); this.on.change(); }
    this.awaited?.start.dispose();
    this.awaited = null;
    this.lastPrompt = null;
    this.exact = false;
  }

  private paint(e: Entry) {
    if (!e.el) return;
    e.el.classList.add("term-mark");
    e.el.classList.toggle("running", e.running);
    e.el.classList.toggle("bad", !!e.code);
  }

  /** Newest first. */
  all(): Ran[] {
    return [...this.list].reverse();
  }

  jump(dir: -1 | 1) {
    const to = jumpTarget(this.list.map((e) => e.start.line), this.term.buffer.active.viewportY, dir);
    if (to !== null) this.term.scrollToLine(to);
    else if (dir > 0) this.term.scrollToBottom();
  }

  show(id: number) {
    const e = this.list.find((x) => x.id === id);
    if (e) this.term.scrollToLine(Math.max(0, e.start.line));
  }

  outputOf(id: number): string {
    const i = this.list.findIndex((x) => x.id === id);
    if (i < 0) return "";
    const b = this.term.buffer.normal;
    const e = this.list[i];
    const to = e.end && !e.end.isDisposed ? e.end.line : this.list[i + 1]?.start.line ?? b.baseY + b.cursorY + 1;
    return rowsText((y) => { const l = b.getLine(y); return l ? { text: l.translateToString(false), wrapped: l.isWrapped } : null; }, e.start.line + 1, to);
  }

  dispose() {
    clearTimeout(this.timer);
    this.osc.dispose();
  }
}
