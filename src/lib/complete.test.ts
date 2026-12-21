import { describe, expect, it } from "vitest";
import { complete, pathQuery } from "./complete";

const none = { session: [], history: [] };
const labels = (line: string, ctx = none, entries: { name: string; folder: boolean }[] = []) => complete(line, ctx, entries).map((c) => c.label);

describe("terminal completion", () => {
  it("completes commands, subcommands and options, also after sudo and a pipe", () => {
    expect(labels("syst")).toContain("systemctl");
    expect(labels("sudo systemctl re")).toEqual(["restart", "reload"]);
    expect(labels("cat x | gr")).toContain("grep");
    expect(labels("docker compose up -")).toEqual(["-d", "--build"]);
    expect(complete("git sta", none)[0]).toMatchObject({ insert: "tus", kind: "subcommand" });
  });

  it("offers files for an absolute path, hidden ones only after a dot", () => {
    expect(pathQuery("cat /etc/ng")).toEqual({ dir: "/etc", prefix: "ng" });
    expect(pathQuery("ls /")).toEqual({ dir: "/", prefix: "" });
    expect(pathQuery("cat \"/etc/a")).toBeNull();
    const entries = [{ name: "nginx", folder: true }, { name: ".secret", folder: false }, { name: "hosts", folder: false }];
    expect(labels("cd /etc/", none, entries)).toEqual(["nginx/", "hosts"]);
    expect(labels("cd /etc/.s", none, entries)).toEqual([".secret"]);
  });

  it("adds lines from history, typing only what is missing", () => {
    const got = complete("docker lo", { session: [], history: ["docker logs -f api"] });
    expect(got.map((c) => c.label)).toEqual(["logs", "docker logs -f api"]);
    expect(got[1].insert).toBe("gs -f api");
  });

  it("stays quiet for an empty line or one kept out of history", () => {
    expect(labels("")).toEqual([]);
    expect(labels(" git")).toEqual([]);
  });
});
