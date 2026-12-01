import { describe, expect, it } from "vitest";
import type { LocalKey, ProfileInput } from "./api";
import { accountChanged, advancedSummary, defaultSignIn } from "./profileForm";

const key = (name: string) => ({ name, path: `~/.ssh/${name}`, encrypted: false }) as LocalKey;
const form = { name: "", host: "a", port: 22, username: "u", authMethod: "key", sudoMode: "auto", protocol: "sftp" } as ProfileInput;

describe("adding a server", () => {
  it("suggests the usual key, or a password without keys", () => {
    expect(defaultSignIn([key("work"), key("id_rsa"), key("id_ed25519")])).toEqual({ authMethod: "key", keyPath: "~/.ssh/id_ed25519" });
    expect(defaultSignIn([key("work")]).keyPath).toBe("~/.ssh/work");
    expect(defaultSignIn([])).toEqual({ authMethod: "password", keyPath: null });
  });
  it("knows when a saved password no longer belongs", () => {
    for (const c of [{ host: "b" }, { port: 2222 }, { username: "root" }, { protocol: "ftp" as const }]) expect(accountChanged(form, { ...form, ...c }), JSON.stringify(c)).toBe(true);
    for (const c of [{ name: "n" }, { host: "A " }, { jumpProfileId: "x" }, { authMethod: "agent" as const }]) expect(accountChanged(form, { ...form, ...c }), JSON.stringify(c)).toBe(false);
  });
  it("sums up what's under Advanced, and nothing when all is as usual", () => {
    expect(advancedSummary(form, 22, null)).toEqual([]);
    expect(advancedSummary({ ...form, port: 2222, sudoMode: "never", groupName: "Staging" }, 22, "bastion")).toEqual(["port 2222", "through bastion", "no admin access", "in Staging"]);
    expect(advancedSummary({ ...form, protocol: "s3", port: 9000, initialPath: "bucket" }, 443, null)).toEqual([]);
  });
});
