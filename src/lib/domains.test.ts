import { describe, expect, it } from "vitest";
import type { DnsAccount, DnsZone, Domain } from "./api";
import { daysLeft, domainRows, dueWarnings, expiryLevel } from "./domains";

const saved = (name: string, more: Partial<Domain> = {}): Domain => ({
  id: name, name, registrar: null, loginUrl: null, expires: null, notes: null, dnsHost: null,
  found: { registrar: "Found Registrar", expires: "2027-05-01", nameservers: [], checkedAt: "", error: null },
  ...more,
});
const account: DnsAccount = { id: "n", name: "Shop", kind: "namecheap", createdAt: "", username: "alex" };
const zone = (name: string, expires: string | null): DnsZone => ({ id: name, name, status: "active", nameServers: [], expires });

describe("the domain list", () => {
  it("merges saved domains with connected accounts, soonest expiry first", () => {
    const rows = domainRows(
      [saved("b.example.com", { registrar: "Typed" }), saved("a.example.com")],
      [account],
      { n: [zone("a.example.com", "2027-01-01"), zone("c.example.com", null)] },
    );
    expect(rows.map((r) => [r.name, r.registrar, r.expires, !!r.zone])).toEqual([
      ["a.example.com", "Namecheap", "2027-01-01", true],
      ["b.example.com", "Typed", "2027-05-01", false],
      ["c.example.com", null, null, true],
    ]);
  });
  it("counts days and warns once a day about the ones close to expiry", () => {
    const now = new Date("2026-12-15T12:00:00");
    expect(daysLeft("2026-12-15", now)).toBe(0);
    expect(daysLeft("2026-12-10", now)).toBe(-5);
    expect([expiryLevel(-1), expiryLevel(3), expiryLevel(20), expiryLevel(90)]).toEqual(["expired", "urgent", "soon", "fine"]);
    const rows = domainRows(
      [saved("soon.example.com", { expires: "2026-12-20" }), saved("far.example.com"), saved("old.example.com", { expires: "2026-01-01" })],
      [], {},
    );
    expect(dueWarnings(rows, {}, now).map((w) => w.name)).toEqual(["soon.example.com"]);
    expect(dueWarnings(rows, { "soon.example.com": now.toISOString().slice(0, 10) }, now)).toEqual([]);
  });
});
