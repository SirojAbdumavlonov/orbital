// Local echo for the terminal, like mosh or Warp: what you type at a shell
// prompt is drawn at once instead of after a round trip to the server, and the
// server's echo, when it arrives, is matched against it and not drawn twice.
// If the server shows something else, the guess is wiped and the server's
// output drawn instead, so the screen always ends up as the server says.
//
// Guessing only starts once the shell has echoed a key on this line: a
// password prompt (no echo) never shows what's typed. It stops at Enter, at
// any key that isn't a plain character, in full-screen programs, with text
// after the cursor and at the end of the row.

/** What the terminal looks like where the cursor is. */
export interface Context {
  /** The normal screen (not vim, less, htop: the alternate one). */
  normal: boolean;
  /** Text on the cursor's row before it, and after it. */
  before: string;
  after: string;
  /** Columns left on the row after the cursor. */
  room: number;
}

const PLAIN = /^[\x20-\x7e]+$/;
/** A prompt for something secret: never guess there, even if it echoes. */
const SECRET = /(pass(word|phrase)|password for|pin|passcode|token|secret|otp|verification code)[^\n]*[:?]\s*$/i;
/** Words that mean a chunk of output may be asking for something secret. */
const SECRET_WORD = /pass|token|secret|pin|otp|code/i;
/** A shell prompt ($ # % ❯ at the end); `>` is left out (read -p prompts use it). */
const PROMPT = /[$#%❯]\s*$/;
const enc = new TextEncoder();

export class Typeahead {
  /** Drawn here, not yet echoed by the server. */
  private pending = "";
  /** The shell echoes what's typed on this line. */
  private echo = false;
  /** Typed (not guessed) and not echoed yet: its echo turns guessing on. */
  private expect = "";
  /** This terminal's shell has echoed before: at its prompt, guess from the first key. */
  private shell = false;

  /** Keys about to be sent. Returns what to draw now (empty: nothing). */
  typed(d: string, ctx: Context): string {
    if (!PLAIN.test(d)) {
      // Enter, arrows, Tab, Ctrl keys, Backspace: the shell decides what they do.
      this.echo = false;
      this.expect = "";
      return "";
    }
    // A fresh line at a shell prompt that echoed before needs no new proof.
    if (!this.echo && this.shell && !this.pending && PROMPT.test(ctx.before)) this.echo = true;
    const guess = this.echo && ctx.normal && !ctx.after.trim() && d.length <= ctx.room - 1 && !SECRET.test(ctx.before);
    if (!guess) {
      if (!this.echo) this.expect = (this.expect + d).slice(-64);
      return "";
    }
    this.pending += d;
    return d;
  }

  /** Output from the server. Returns what to write to the screen. */
  received(data: Uint8Array): Uint8Array {
    if (!this.pending) {
      return this.expect && data.length ? this.proof(data) : data;
    }
    const p = this.pending;
    let k = 0;
    while (k < p.length && k < data.length && data[k] === p.charCodeAt(k)) k++;
    if (k > 0) this.shell = true;
    if (k === data.length) {
      // Only the echo of what's already drawn.
      this.pending = p.slice(k);
      return new Uint8Array(0);
    }
    if (k === p.length) {
      this.pending = "";
      return data.subarray(k);
    }
    // The server shows something else: take back the rest of the guess.
    this.pending = "";
    this.echo = false;
    const undo = enc.encode("\b".repeat(p.length - k) + "\x1b[K");
    const out = new Uint8Array(undo.length + data.length - k);
    out.set(undo);
    out.set(data.subarray(k), undo.length);
    return out;
  }

  /**
   * Is this the echo of keys already sent? It may arrive behind other bytes (the
   * answer to a Backspace, a redrawn prompt). The keys still on their way are
   * drawn at once: otherwise someone typing faster than the round trip would
   * wait for the server on every key for the rest of the line.
   */
  private proof(data: Uint8Array): Uint8Array {
    const tail = String.fromCharCode(...data.subarray(Math.max(0, data.length - 64)));
    let k = Math.min(this.expect.length, tail.length);
    while (k > 0 && !tail.endsWith(this.expect.slice(0, k))) k--;
    if (!k && data[0] !== this.expect.charCodeAt(0)) return data;
    const rest = k ? this.expect.slice(k) : "";
    this.echo = true;
    this.shell = true;
    this.expect = "";
    if (!rest || SECRET_WORD.test(tail)) return data;
    this.pending = rest;
    const more = enc.encode(rest);
    const out = new Uint8Array(data.length + more.length);
    out.set(data);
    out.set(more, data.length);
    return out;
  }

  /**
   * The server never echoed the guess (a program that stopped echoing): take
   * it back. Returns what to write (empty: nothing was waiting).
   */
  expire(): Uint8Array {
    const n = this.pending.length;
    this.reset();
    return n ? enc.encode("\b".repeat(n) + "\x1b[K") : new Uint8Array(0);
  }

  /** Guessed characters not yet confirmed. */
  get waiting(): string {
    return this.pending;
  }

  reset() {
    this.pending = "";
    this.echo = false;
    this.expect = "";
  }
}

/**
 * Sends keys to the server in order, one call at a time: keys typed while a
 * call is on its way go together in the next one (fewer round trips through
 * the app, and never out of order).
 */
export function keySender(send: (d: string) => Promise<unknown>): (d: string) => void {
  let queued = "";
  let busy = false;
  const pump = async () => {
    busy = true;
    while (queued) {
      const d = queued;
      queued = "";
      try {
        await send(d);
      } catch {
        /* the terminal reports a closed session itself */
      }
    }
    busy = false;
  };
  return (d) => {
    queued += d;
    if (!busy) void pump();
  };
}
