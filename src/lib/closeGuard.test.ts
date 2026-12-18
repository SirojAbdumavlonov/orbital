import { describe, expect, it } from "vitest";
import { closeWarning, asksBeforeClosing, losable, lostWarning } from "./closeGuard";

const shell = { launch: { kind: "shell" as const } };
const tmux = { launch: { kind: "tmux" as const, session: "orbital-1" } };

describe("closing a window with terminals", () => {
  it("says nothing when no terminal would be lost", () => {
    expect(closeWarning([])).toBeNull();
    expect(closeWarning([{ name: "web", terminals: [tmux] }])).toBeNull();
  });
  it("counts terminals outside tmux, per server", () => {
    expect(closeWarning([{ name: "web", terminals: [shell, tmux] }])).toBe("1 open terminal on web will close, and whatever runs in it stops.");
    expect(closeWarning([{ name: "web", terminals: [shell, {}] }, { name: "db", terminals: [shell] }])).toBe("3 open terminals on 2 servers will close, and whatever runs in them stops.");
  });
});

describe("quitting with terminals in several windows", () => {
  it("reports only servers with terminals outside tmux", () => {
    expect(losable([{ name: "web", terminals: [shell, tmux] }, { name: "db", terminals: [tmux] }])).toEqual([{ name: "web", n: 1 }]);
  });
  it("adds up what the windows reported", () => {
    expect(lostWarning([])).toBeNull();
    expect(lostWarning([{ name: "web", n: 2 }, { name: "db", n: 1 }])).toBe("3 open terminals on 2 servers will close, and whatever runs in them stops.");
  });
});

describe("asking before a tab closes", () => {
  const on = { confirmClose: true, confirmTabClose: true };
  const off = { confirmClose: false, confirmTabClose: false };
  it("asks for a terminal unless it runs in tmux or the setting is off", () => {
    expect(asksBeforeClosing("terminal", on, undefined)).toBe(true);
    expect(asksBeforeClosing("terminal", on, { kind: "tmux", session: "orbital-1" })).toBe(false);
    expect(asksBeforeClosing("terminal", off, undefined)).toBe(false);
  });
  it("asks for a tool tab only when its own setting is on", () => {
    expect(asksBeforeClosing("tool", on)).toBe(true);
    expect(asksBeforeClosing("tool", { confirmClose: true, confirmTabClose: false })).toBe(false);
  });
});
