import { describe, expect, it } from "vitest";
import type { Container, DockerStorage, PruneChoice } from "./api";
import { prunePreview } from "./dockerPrune";

const c = (names: string, state: string) => ({ id: names, names, image: "", state, status: "", ports: "", createdAt: "", composeProject: null }) as Container;
const containers = [c("web", "running"), c("job", "exited"), c("held", "paused")];
const img = (id: string, reference: string | null, size: number, usedBy: string[]) => ({ id, reference, size, created: "", usedBy, running: false });
const st: DockerStorage = {
  installed: true, error: null, buildCache: 50, volumes: [],
  images: [img("1", "web:1", 10, ["web"]), img("2", "job:1", 20, ["job"]), img("3", null, 30, []), img("4", "old:1", 40, []), img("4", "old:2", 40, [])],
  networks: [{ id: "a", name: "bridge", driver: "", scope: "", project: null, usedBy: [], builtin: true }, { id: "b", name: "jobs", driver: "", scope: "", project: null, usedBy: ["job"], builtin: false }],
};
const none: PruneChoice = { containers: false, images: "none", networks: false, buildCache: false, olderHours: null };

describe("what a prune would remove", () => {
  it("counts what only the stopped containers used when they go too", () => {
    const p = prunePreview({ ...none, containers: true, images: "unused", networks: true, buildCache: true }, containers, st);
    expect(p.containers).toEqual(["job"]);
    expect(p.images.map((i) => i.id)).toEqual(["2", "3", "4", "4"]);
    expect(p.networks).toEqual(["jobs"]);
    expect(p.bytes).toBe(20 + 30 + 40 + 50);
  });
  it("leaves it alone when they stay", () => {
    const p = prunePreview({ ...none, images: "unused", networks: true }, containers, st);
    expect(p.images.map((i) => i.id)).toEqual(["3", "4", "4"]);
    expect(p.networks).toEqual([]);
    expect(prunePreview({ ...none, images: "untagged" }, containers, st).bytes).toBe(30);
    expect(prunePreview(none, containers, st).bytes).toBe(0);
  });
});
