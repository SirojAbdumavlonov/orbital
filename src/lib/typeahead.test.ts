import { describe, expect, it } from "vitest";
import { keySender, Typeahead } from "./typeahead";

const at = (before = "user@web:~$ ", after = "", room = 60, normal = true) => ({ normal, before, after, room });
const bytes = (s: string) => new TextEncoder().encode(s);
const text = (b: Uint8Array) => new TextDecoder().decode(b);

describe("local echo", () => {
  it("catches up after a Backspace when keys are typed faster than the server answers", () => {
    const t = new Typeahead();
    t.typed("l", at());
    t.received(bytes("l"));
    t.typed("\x7f", at("user@web:~$ l"));
    // Three keys before the server has answered anything.
    expect(t.typed("c", at("user@web:~$ l"))).toBe("");
    expect(t.typed("d", at("user@web:~$ l"))).toBe("");
    expect(t.typed(" ", at("user@web:~$ l"))).toBe("");
    // The Backspace's answer and the first echo arrive together.
    expect(text(t.received(bytes("\b\x1b[Kc")))).toBe("\b\x1b[Kcd ");
    expect(t.typed("x", at("user@web:~$ cd "))).toBe("x");
    expect(text(t.received(bytes("d x")))).toBe("");
    expect(t.waiting).toBe("");
  });

  it("doesn't draw the rest of what was typed when the output mentions a password", () => {
    const t = new Typeahead();
    for (const c of "ab") t.typed(c, at("Enter something "));
    expect(text(t.received(bytes("password a")))).toBe("password a");
    expect(t.waiting).toBe("");
  });

  it("waits for the shell to echo once, then draws keys at once and skips their echo", () => {
    const t = new Typeahead();
    expect(t.typed("l", at())).toBe("");
    expect(text(t.received(bytes("l")))).toBe("l");
    expect(t.typed("s", at())).toBe("s");
    expect(t.typed(" -la", at())).toBe(" -la");
    expect(text(t.received(bytes("s -")))).toBe("");
    expect(t.waiting).toBe("la");
    expect(text(t.received(bytes("la\r\ntotal 8\r\n")))).toBe("\r\ntotal 8\r\n");
    expect(t.waiting).toBe("");
  });

  it("guesses from the first key at a later shell prompt, never at a password prompt", () => {
    const t = new Typeahead();
    t.typed("l", at());
    t.received(bytes("l"));
    t.typed("\r", at());
    t.received(bytes("\r\nREADME.md\r\nuser@web:~$ "));
    expect(t.typed("c", at("user@web:~$ "))).toBe("c");
    t.received(bytes("c"));
    t.typed("\r", at());
    expect(t.typed("s", at("[sudo] password for deploy: "))).toBe("");
    expect(t.typed("e", at("Enter value> "))).toBe("");
  });

  it("never draws what's typed where nothing is echoed (a password)", () => {
    const t = new Typeahead();
    for (const c of "hunter2") expect(t.typed(c, at("[sudo] password for deploy: "))).toBe("");
    expect(text(t.received(bytes("\r\n")))).toBe("\r\n");
    expect(t.typed("x", at())).toBe("");
  });

  it("doesn't guess at a secret prompt even after an echo", () => {
    const t = new Typeahead();
    t.typed("a", at());
    t.received(bytes("a"));
    expect(t.typed("b", at("Enter passphrase for key '/home/u/.ssh/id_ed25519': "))).toBe("");
  });

  it("stops at Enter and other keys, and in full-screen programs", () => {
    const t = new Typeahead();
    t.typed("l", at());
    t.received(bytes("l"));
    expect(t.typed("s", at("", "", 60, false))).toBe("");
    t.typed("\r", at());
    expect(t.typed("x", at("Name: "))).toBe("");
    t.received(bytes("x"));
    expect(t.typed("y", at("Name: x"))).toBe("y");
    t.typed("\x7f", at());
    expect(t.typed("z", at("Name: x"))).toBe("");
  });

  it("doesn't guess with text after the cursor or at the end of the row", () => {
    const t = new Typeahead();
    t.typed("a", at());
    t.received(bytes("a"));
    expect(t.typed("b", at("$ a", "rest"))).toBe("");
    t.received(bytes("b"));
    expect(t.typed("c", at("$ ab", "", 1))).toBe("");
  });

  it("takes a wrong guess back and shows the server's output", () => {
    const t = new Typeahead();
    t.typed("e", at());
    t.received(bytes("e"));
    t.typed("cho", at());
    // The shell redraws the line in colour instead of echoing.
    expect(text(t.received(bytes("c\x1b[32mho")))).toBe("\b\b\x1b[K\x1b[32mho");
    expect(t.waiting).toBe("");
    expect(t.typed("x", at("$ echo"))).toBe(""); // guessing waits for the next echo
  });
});

it("takes back a guess the server never echoed", () => {
  const t = new Typeahead();
  t.typed("a", at());
  t.received(bytes("a"));
  t.typed("bc", at());
  expect(text(t.expire())).toBe("\b\b\x1b[K");
  expect(t.expire().length).toBe(0);
});

describe("sending keys", () => {
  it("keeps order and sends keys typed meanwhile together", async () => {
    const sent: string[] = [];
    let release: () => void = () => {};
    const send = keySender((d) => {
      sent.push(d);
      return new Promise<void>((r) => { release = r; });
    });
    send("a");
    send("b");
    send("c");
    expect(sent).toEqual(["a"]);
    release();
    await Promise.resolve(); await Promise.resolve();
    expect(sent).toEqual(["a", "bc"]);
    release();
  });
});
