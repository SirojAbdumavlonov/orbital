import { describe, expect, it } from "vitest";
import { cleanPlace } from "./restore";

const base = { profileId: "p1", tab: "terminal", cwd: "/srv", toolTabs: ["docker"] };

describe("reading a saved place back", () => {
  it("keeps terminals and open files", () => {
    const p = cleanPlace({ ...base, terminals: [{ cwd: "/srv", root: false, launch: { kind: "shell" } }, { cwd: null, root: true, launch: { kind: "tmux", session: "orbital-2" } }], files: ["/etc/hosts"], activeFile: "/etc/hosts" });
    expect(p.terminals).toHaveLength(2);
    expect(p.terminals?.[1]).toEqual({ cwd: null, root: true, launch: { kind: "tmux", session: "orbital-2" } });
    expect(p.files).toEqual(["/etc/hosts"]);
    expect(p.activeFile).toBe("/etc/hosts");
  });
  it("reopens single tmux windows, and drops odd window numbers", () => {
    const at = (launch: object) => cleanPlace({ ...base, terminals: [{ cwd: null, root: false, launch: { kind: "tmux", session: "work", ...launch } }] }).terminals?.[0].launch;
    expect(at({ window: 3, name: "logs" })).toEqual({ kind: "tmux", session: "work", window: 3, name: "logs" });
    expect(at({ window: "3; reboot", name: "logs" })).toEqual({ kind: "tmux", session: "work" });
  });

  it("leaves out container shells and odd tmux names", () => {
    const p = cleanPlace({ ...base, terminals: [{ cwd: null, root: false, launch: { kind: "container", id: "web" } }, { cwd: null, root: false, launch: { kind: "tmux", session: "a b;rm" } }] });
    expect(p.terminals).toEqual([{ cwd: null, root: false, launch: undefined }]);
  });
  it("accepts older records without them, and drops junk", () => {
    const old = cleanPlace(base);
    expect(old.terminals).toEqual([]);
    expect(old.files).toEqual([]);
    const junk = cleanPlace({ ...base, terminals: "x", files: [1, "relative", "/ok"], activeFile: 5 });
    expect(junk.files).toEqual(["/ok"]);
    expect(junk.activeFile).toBeNull();
  });
  it("caps the lists", () => {
    const p = cleanPlace({ ...base, terminals: Array.from({ length: 20 }, () => ({ cwd: null, root: false })), files: Array.from({ length: 30 }, (_, i) => `/f${i}`) });
    expect(p.terminals).toHaveLength(8);
    expect(p.files).toHaveLength(10);
  });
});
