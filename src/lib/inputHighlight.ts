// Colours the command at the shell prompt as it is typed: the command, its
// options and its arguments, in the terminal theme's colours. It only reads the
// screen and lays colour over it; nothing sent to the server changes, and a
// shell that already colours its line (zsh highlighting, fish) is left alone.
import type { IDecoration, IMarker, Terminal } from "@xterm/xterm";

/** `user@host:~$ `, `[root@host ~]# `, `host% `, `bash-5.1$ ` or a bare `$ `. */
const PROMPT = /^(?:\([^)]*\)\s*)?(?:\[[^\]]*\]|[\w.-]+@[\w.-]+(?:[: ][^$#%❯]*?)?|(?:ba|z|da)?sh-[\d.]+|[A-Za-z][\w.-]*(?=% )|[\w.~/-]+ )?[$#%❯] +/;
export const promptLength = (line: string) => PROMPT.exec(line)?.[0].length ?? 0;

export type TokenKind = "command" | "option" | "argument";
export interface Token { start: number; length: number; kind: TokenKind }

/** Commands that run the next word as a command. */
const RUNNERS = new Set(["sudo", "time", "nohup", "exec", "xargs"]);

export function tokens(command: string): Token[] {
  const out: Token[] = [];
  // An operator, or a word (quotes keep spaces inside one word).
  const re = /(\|\||&&|[|;&<>]+)|((?:"(?:\\.|[^"\\])*"?|'[^']*'?|\\.|[^\s|;&<>"'\\])+)/g;
  let expect = true;
  for (let m; (m = re.exec(command)); ) {
    if (m[1]) {
      expect = !/[<>]/.test(m[1]);
      continue;
    }
    const word = m[2];
    const kind: TokenKind = word.startsWith("-") ? "option" : expect && !/^\w+=/.test(word) ? "command" : "argument";
    out.push({ start: m.index, length: word.length, kind });
    if (kind === "command") expect = RUNNERS.has(word);
  }
  return out;
}

export interface TokenColors { command: string; option: string; argument: string }

export class InputHighlighter {
  private marker?: IMarker;
  private decorations: IDecoration[] = [];
  private drawn = "";

  constructor(private term: Terminal) {}

  /** Look at the line the cursor is on and colour it if it is a command at a prompt. */
  update(colors: TokenColors | null) {
    const b = this.term.buffer.active;
    if (b.type !== "normal") return;
    const cursor = b.baseY + b.cursorY;
    // The whole line, wrapped rows included.
    let first = cursor;
    while (first > 0 && b.getLine(first)?.isWrapped) first--;
    let last = cursor;
    while (b.getLine(last + 1)?.isWrapped) last++;
    let text = "";
    for (let y = first; y <= last; y++) text += b.getLine(y)?.translateToString(false) ?? "";
    text = text.trimEnd();
    const from = colors ? promptLength(text) : 0;
    const command = from ? text.slice(from) : "";
    // Another line: the colours of the one left behind stay.
    if (this.marker && this.marker.line !== first) this.release();
    // Wide characters would put colours in the wrong cells.
    if (!colors || !command || !/^[\x20-\x7e]+$/.test(command) || this.coloured(first, from, command.length)) return this.clear();
    const key = `${first}:${from}:${command}:${colors.command}${colors.option}${colors.argument}`;
    if (key === this.drawn) return;
    this.clear();
    const cols = this.term.cols;
    for (const t of tokens(command)) {
      for (let at = from + t.start, left = t.length; left > 0; ) {
        const x = at % cols;
        const width = Math.min(left, cols - x);
        const marker = this.term.registerMarker(first + Math.floor(at / cols) - cursor);
        const d = marker && this.term.registerDecoration({ marker, x, width, foregroundColor: colors[t.kind] });
        if (d) this.decorations.push(d);
        at += width;
        left -= width;
      }
    }
    this.marker = this.term.registerMarker(first - cursor);
    this.drawn = key;
  }

  /** The shell or a program already chose colours there. */
  private coloured(first: number, from: number, length: number) {
    const cols = this.term.cols;
    for (let at = from; at < from + length; at++) {
      const cell = this.term.buffer.active.getLine(first + Math.floor(at / cols))?.getCell(at % cols);
      if (cell && cell.getChars().trim() && (!cell.isFgDefault() || cell.isDim())) return true;
    }
    return false;
  }

  /** Keep what is drawn and forget it. */
  private release() {
    this.decorations = [];
    this.marker = undefined;
    this.drawn = "";
  }

  private clear() {
    for (const d of this.decorations) {
      d.marker.dispose();
      d.dispose();
    }
    this.marker?.dispose();
    this.release();
  }
}
