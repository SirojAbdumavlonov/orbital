import { describe, expect, it } from "vitest";
import { closeWarning } from "./closeGuard";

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
