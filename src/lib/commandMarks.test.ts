import { describe, expect, it } from "vitest";
import { commandOn, jumpTarget, programOf, promptHead, promptIsBack, rowsText, took } from "./commandMarks";

const P = "ann@web:~/app$ ";

describe("reading commands off a prompt line", () => {
  it("keeps the part of the prompt that a folder change leaves alone", () => {
    expect(promptHead(P)).toBe("ann@web:");
    expect(promptHead("[ann@web app]$ ")).toBe("[ann@web");
    expect(promptHead("❯ ")).toBe("❯");
  });
  it("takes a typed command, one from history, and nothing that isn't at a prompt", () => {
    expect(commandOn(`${P}ls -la`, "ls -la", null)).toEqual({ prompt: P, text: "ls -la" });
    expect(commandOn(`${P}make test`, null, P)).toEqual({ prompt: P, text: "make test" });
    expect(commandOn("root@db:~# systemctl status nginx", null, null)).toEqual({ prompt: "root@db:~# ", text: "systemctl status nginx" });
    expect(commandOn("Continue? [Y/n] y", "y", null)).toBeNull();
    // Typed but not shown: an echo on its way, or a password.
    expect(commandOn(`${P}ls -`, "ls -la", P)).toBeNull();
    expect(commandOn(P, "hunter2", P)).toBeNull();
    expect(commandOn("[sudo] password for ann: ", null, null)).toBeNull();
    expect(commandOn(P, null, P)).toBeNull();
  });
  it("sees the prompt come back, also in another folder", () => {
    expect(promptIsBack(P, "", P, "ls")).toBe(true);
    expect(promptIsBack("ann@web:/etc$ ", "", P, "cd /etc")).toBe(true);
    expect(promptIsBack(`${P}ls`, "", P, "ls")).toBe(false);
    expect(promptIsBack(`${P}echo a >`, "", P, "echo a >")).toBe(false);
    expect(promptIsBack("bob@other:~$ ", "", P, "ssh other")).toBe(false);
    expect(promptIsBack("Progress 50%", "", P, "make")).toBe(false);
  });
});

describe("commands in words", () => {
  it("names the program and never its arguments", () => {
    expect(programOf("sudo -E apt upgrade -y")).toBe("apt");
    expect(programOf("TOKEN=abc /usr/local/bin/deploy --key abc")).toBe("deploy");
    expect(programOf("PASSWORD=abc")).toBe("The command");
  });
  it("writes how long it took", () => {
    expect([400, 12_000, 185_000, 7_440_000].map(took)).toEqual(["0.4 s", "12 s", "3 min 5 s", "2 h 4 min"]);
  });
  it("jumps to the nearest command above or below", () => {
    expect(jumpTarget([3, 20, 41], 30, -1)).toBe(20);
    expect(jumpTarget([3, 20, 41], 30, 1)).toBe(41);
    expect(jumpTarget([3, -1], 3, -1)).toBeNull();
  });
  it("joins wrapped rows", () => {
    const rows = [["one ", false], ["two   ", false], ["long", false], ["er  ", true], ["", false]] as const;
    expect(rowsText((y) => (rows[y] ? { text: rows[y][0], wrapped: rows[y][1] } : null), 0, 9)).toBe("one\ntwo\nlonger");
  });
});
