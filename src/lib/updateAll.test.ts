import { describe, expect, it } from "vitest";
import type { Container, SafeUpdate, UpdateLook, UpdateNotes } from "./api";
import { App, appKey, AppResult, needsYou, outdatedApps, Steps, updateInTurn } from "./updateAll";

const v = (version: string) => ({ id: version, version, created: null });
const look = (x: Partial<UpdateLook> = {}) => ({ now: v("1.0"), next: v("1.1"), data: [], free: 1e12, blocked: null, warnings: [], image: "a", ...x } as unknown as UpdateLook);
const notes = (x: Partial<UpdateNotes> = {}): UpdateNotes => ({ page: null, notes: [], breaking: [], major: false, problem: null, ...x });
const app = (service: string): App => ({ project: "p", service, image: "a" });
const ended = (stage: string) => ({ stage, events: [{ phase: "back", detail: "it keeps stopping" }] } as unknown as SafeUpdate);

async function run(apps: App[], s: Partial<Steps>, stopped = () => false) {
  const last = new Map<string, AppResult>();
  await updateInTurn(apps, { look: async () => look({ next: null }), download: async () => look(), notes: async () => notes(), update: async () => ended("done"), say: String, ...s }, (r) => last.set(appKey(r.app), r), stopped);
  return [...last.values()].map((r) => r.state).join(" ");
}

describe("update all", () => {
  it("lists each outdated Compose service once", () => {
    const c = (id: string, project: string | null, service: string | null) => ({ id, image: "nginx", composeProject: project, composeService: service } as Container);
    const list = [c("1", "shop", "web"), c("2", "shop", "web"), c("3", null, null), c("4", "blog", "app")];
    const up = list.map((x) => ({ container: x.id, image: "nginx", state: x.id === "4" ? "current" as const : "newer" as const, detail: null }));
    expect(outdatedApps(list, up).map(appKey)).toEqual(["shop/web"]);
    expect(outdatedApps(list, null)).toEqual([]);
  });
  it("leaves what needs a decision", () => {
    expect(needsYou(look(), notes())).toBeNull();
    expect(needsYou(look({ blocked: "no file" }), null)).toContain("no file");
    expect(needsYou(look({ data: [{ path: "/a", label: "a", bytes: 1, problem: null, sharedWith: ["b"] }] }), null)).toBeTruthy();
    expect(needsYou(look({ free: 0 }), null)).toContain("free space");
    expect(needsYou(look(), null)).toBeTruthy();
    expect(needsYou(look(), notes({ major: true }))).toContain("major");
    expect(needsYou(look({ next: { ...v("x"), version: null, source: null } }), notes())).toContain("couldn't be read");
    expect(needsYou(look(), notes({ breaking: ["x"] }))).toBeTruthy();
  });
  it("goes on after an update that was undone, and stops after one that is stuck", async () => {
    const three = [app("a"), app("b"), app("c")];
    expect(await run(three, {})).toBe("done done done");
    expect(await run(three, { update: async (a) => ended(a.service === "a" ? "undone" : "done") })).toBe("failed done done");
    expect(await run(three, { update: async (a) => ended(a.service === "a" ? "stuck" : "done") })).toBe("failed left left");
  });
  it("never updates what it left, and copes with errors", async () => {
    const updated: string[] = [];
    const update = async (a: App) => { updated.push(a.service); return ended("done"); };
    expect(await run([app("a")], { update, notes: async () => notes({ major: true }) })).toBe("left");
    expect(await run([app("a")], { update, download: async () => look({ next: null }) })).toBe("same");
    expect(await run([app("a"), app("b")], { update, look: async (a) => { if (a.service === "a") throw new Error("gone"); return look(); } })).toBe("failed done");
    expect(updated).toEqual(["b"]);
  });
  it("stops between apps", async () => {
    let n = 0;
    expect(await run([app("a"), app("b")], { update: async () => { n++; return ended("done"); } }, () => n > 0)).toBe("done left");
  });
});
