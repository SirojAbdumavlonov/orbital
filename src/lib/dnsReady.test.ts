import { describe, expect, it } from "vitest";
import { DnsCheck, ResolverAnswer } from "./api";
import { cacheLeft, readiness, staleAnswer } from "./dnsReady";

const ans = (resolver: string, status: string, values: string[], error: string | null = null): ResolverAnswer => ({ resolver, status, values, ok: false, error });
const check = (answers: ResolverAnswer[]): DnsCheck => ({ name: "stats.example.com", type: "A", expected: ["198.51.100.7"], answers, verified: false, checkedAt: "" });

describe("readiness", () => {
  it("points here when one resolver confirms and the other hasn't caught up", () => {
    expect(readiness(check([ans("Cloudflare", "NOERROR", ["198.51.100.7"]), ans("Google", "ERROR", [], "timed out")]))).toEqual({ state: "here", lagging: ["Google"] });
    expect(readiness(check([ans("Cloudflare", "NOERROR", ["198.51.100.7"]), ans("Google", "NXDOMAIN", [])]))).toEqual({ state: "here", lagging: ["Google"] });
    expect(readiness(check([ans("Cloudflare", "NOERROR", ["198.51.100.7"]), ans("Google", "NOERROR", ["198.51.100.7"])]))).toEqual({ state: "here", lagging: [] });
  });
  it("says elsewhere only for a different address", () => {
    expect(readiness(check([ans("Cloudflare", "NOERROR", ["198.51.100.7"]), ans("Google", "NOERROR", ["203.0.113.9"])]))).toEqual({ state: "elsewhere", others: ["203.0.113.9"] });
  });
  it("no record, or nobody could be asked", () => {
    expect(readiness(check([ans("Cloudflare", "NXDOMAIN", []), ans("Google", "NXDOMAIN", [])]))).toEqual({ state: "none" });
    expect(readiness(check([ans("Cloudflare", "ERROR", [], "offline"), ans("Google", "ERROR", [], "offline")]))).toEqual({ state: "unknown", error: "offline" });
  });
});

describe("an old answer still cached", () => {
  const check = (answers: { values: string[]; ttl?: number }[], verified = false) => ({
    name: "www.example.com", type: "A" as const, expected: ["203.0.113.10"], verified, checkedAt: "",
    answers: answers.map((a, i) => ({ resolver: `r${i}`, status: "NOERROR", ok: a.values.includes("203.0.113.10"), error: null, ...a })),
  });
  it("names the old address and the longest cache time left", () => {
    expect(staleAnswer(check([{ values: ["198.51.100.4"], ttl: 1200 }, { values: ["198.51.100.4"], ttl: 3100 }]))).toEqual({ old: ["198.51.100.4"], secs: 3100 });
    expect(staleAnswer(check([{ values: ["203.0.113.10"], ttl: 60 }, { values: ["198.51.100.4"] }]))).toEqual({ old: ["198.51.100.4"], secs: null });
  });
  it("is nothing once every resolver is right", () => {
    expect(staleAnswer(check([{ values: ["203.0.113.10"] }], true))).toBeNull();
    expect(staleAnswer(check([{ values: [] }]))).toBeNull();
  });
  it("says the time in words", () => {
    expect(cacheLeft(20)).toBe("under a minute");
    expect(cacheLeft(3100)).toBe("about 52 minutes");
    expect(cacheLeft(14400)).toBe("about 4 hours");
  });
});
