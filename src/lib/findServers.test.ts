import { expect, it } from "vitest";
import { savedAs } from "./findServers";
import type { FoundServer, Profile } from "./api";

const p = (id: string, host: string, jumpProfileId: string | null = null) => ({ id, host, jumpProfileId, protocol: "sftp" }) as Profile;
const f = (host: string | null, ...also: string[]): FoundServer => ({ name: "x", host, also, online: true, detail: "linux" });

it("knows a saved server by any of its names", () => {
  const saved = [p("a", "Web-1.tail1234.ts.net"), p("b", "192.0.2.10", "other")];
  expect(savedAs(f("100.64.0.7", "web-1.tail1234.ts.net"), saved)?.id).toBe("a");
  expect(savedAs(f(null), saved)).toBeNull();
});

it("does not take the same private address in another network for it", () => {
  const saved = [p("b", "192.0.2.10", "other")];
  expect(savedAs(f("192.0.2.10"), saved, "pve")).toBeNull();
  expect(savedAs(f("192.0.2.10"), [...saved, p("c", "192.0.2.10", "pve")], "pve")?.id).toBe("c");
});
