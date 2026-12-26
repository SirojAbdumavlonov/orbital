import { beforeEach, expect, it, vi } from "vitest";

const ping = vi.fn(async () => true);
vi.mock("./api", () => ({ api: { statsPing: ping } }));
vi.mock("../store", () => ({ useStore: Object.assign(() => null, { getState: () => ({}), subscribe: () => () => {} }) }));

const { sessionBand, settingsOn, viewId } = await import("./stats");
const { useSettings } = await import("./settings");

beforeEach(() => ping.mockClear());

it("names the page, never the server on it", () => {
  const at = (x: object) => viewId({ globalView: null, wsShown: null, active: null, sessions: {}, ...x } as never);
  expect(at({})).toBe("home");
  expect(at({ globalView: "knownHosts" })).toBe("security");
  expect(at({ wsShown: "my workspace" })).toBe("workspace");
  expect(at({ active: "db.internal", sessions: { "db.internal": { tab: "tool:docker", cwd: "/etc", profile: { name: "db" } } } })).toBe("docker");
  expect(at({ active: "a", sessions: { a: { tab: "activity" } } })).toBe("activity");
});

it("gives a run's length as a range", () => {
  expect([0, 5, 30, 120, 480].map(sessionBand)).toEqual(["under5m", "5to30m", "30mto2h", "2to8h", "over8h"]);
});

it("lists only the counted settings that are on", () => {
  const st = { ...useSettings.getState(), autoLockMinutes: 5, density: "compact" as const, terminalTmux: false, sshConfigPath: "/Users/someone/.ssh/config" };
  const on = settingsOn(st);
  expect(on).toContain("auto_lock");
  expect(on).toContain("compact");
  expect(on).not.toContain("terminal_tmux");
  expect(on.join()).not.toContain("/");
});
