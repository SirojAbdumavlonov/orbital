import { describe, expect, it } from "vitest";
import type { CloudflareAccount, DnsZone, Domain } from "./api";
import { daysLeft, domainRows, dueWarnings, expiryLevel } from "./domains";

const saved = (name: string, more: Partial<Domain> = {}): Domain => ({
  id: name, name, registrar: null, loginUrl: null, expires: null, notes: null, dnsHost: null,
  found: { registrar: "Found Registrar", expires: "2027-05-01", nameservers: [], checkedAt: "", error: null },
  ...more,
});

describe("the domain list", () => {
  it("lists saved domains, soonest expiry first, typed details winning over found ones", () => {
    const rows = domainRows([saved("b.example.com", { registrar: "Typed" }), saved("a.example.com", { expires: "2027-01-01" }), saved("c.example.com", { found: { registrar: null, expires: null, nameservers: [], checkedAt: "", error: null } })]);
    expect(rows.map((r) => [r.name, r.registrar, r.expires])).toEqual([
      ["a.example.com", "Found Registrar", "2027-01-01"],
      ["b.example.com", "Typed", "2027-05-01"],
      ["c.example.com", null, null],
    ]);
  });
  it("adds the domains of connected accounts, one row per name", () => {
    const account: CloudflareAccount = { id: "cf", name: "Personal", createdAt: "" };
    const zone = (name: string, status = "active"): DnsZone => ({ id: name, name, status, nameServers: [] });
    const rows = domainRows([saved("a.example.com")], [account, { ...account, id: "broken" }], { cf: [zone("a.example.com"), zone("new.example.com"), zone("wait.example.com", "pending")], broken: { error: "refused" } });
    expect(rows.map((r) => [r.name, !!r.saved, r.zone?.account.id, r.dnsAt])).toEqual([
      ["a.example.com", true, "cf", "Cloudflare"],
      ["new.example.com", false, "cf", "Cloudflare"],
      ["wait.example.com", false, "cf", null],
    ]);
  });
  it("counts days and warns once a day about the ones close to expiry", () => {
    const now = new Date("2026-12-15T12:00:00");
    expect(daysLeft("2026-12-15", now)).toBe(0);
    expect(daysLeft("2026-12-10", now)).toBe(-5);
    expect([expiryLevel(-1), expiryLevel(3), expiryLevel(20), expiryLevel(90)]).toEqual(["expired", "urgent", "soon", "fine"]);
    const rows = domainRows([saved("soon.example.com", { expires: "2026-12-20" }), saved("far.example.com"), saved("old.example.com", { expires: "2026-01-01" })]);
    expect(dueWarnings(rows, {}, now).map((w) => w.name)).toEqual(["soon.example.com"]);
    expect(dueWarnings(rows, { "soon.example.com": now.toISOString().slice(0, 10) }, now)).toEqual([]);
  });
});
