import { describe, expect, it } from "vitest";
import type { DnsRecord } from "./api";
import { coveringZone, planNames } from "./siteDns";

const HERE = "203.0.113.10";
const rec = (type: string, name: string, content: string, proxied = false): DnsRecord => ({ id: `${type}-${name}-${content}`, type, name, content, ttl: 300, proxied, proxiable: true, priority: null, comment: null });
const plan = (records: DnsRecord[], names = ["example.com", "www.example.com"], own = [HERE]) => planNames(names, records, HERE, own).map((p) => p.state);

describe("DNS records a new website needs", () => {
  it("creates missing records and leaves right ones alone", () => {
    expect(plan([])).toEqual(["create", "create"]);
    expect(plan([rec("A", "example.com", HERE), rec("CNAME", "www.example.com", "example.com")])).toEqual(["ok", "ok"]);
    expect(plan([rec("TXT", "example.com", "v=spf1 -all"), rec("A", "shop.example.com", HERE)])).toEqual(["create", "create"]);
  });
  it("changes another address, and takes the proxy off", () => {
    const [root, www] = planNames(["example.com", "www.example.com"], [rec("A", "example.com", "198.51.100.4"), rec("CNAME", "www.example.com", "example.com", true)], HERE, [HERE]);
    expect(root).toMatchObject({ state: "change", from: "198.51.100.4", input: { type: "A", content: HERE, proxied: false } });
    expect(www).toMatchObject({ state: "change", proxied: true, input: { type: "CNAME", content: "example.com", proxied: false } });
    expect(plan([rec("A", "example.com", HERE, true)], ["example.com"])).toEqual(["change"]);
  });
  it("never replaces an alias, several addresses or another server's IPv6", () => {
    expect(plan([rec("CNAME", "example.com", "shops.example.net")], ["example.com"])).toEqual(["blocked"]);
    expect(plan([rec("A", "example.com", HERE), rec("A", "example.com", "198.51.100.4")], ["example.com"])).toEqual(["blocked"]);
    const v6 = [rec("A", "example.com", HERE), rec("AAAA", "example.com", "2001:db8::1")];
    expect(plan(v6, ["example.com"])).toEqual(["blocked"]);
    expect(plan(v6, ["example.com"], [HERE, "2001:db8::1"])).toEqual(["ok"]);
  });
  it("finds the domain a name belongs to", () => {
    const account = { id: "a", name: "Personal", createdAt: "" };
    const zone = (name: string, status = "active") => ({ account, zone: { id: name + status, name, status, nameServers: [] } });
    const all = [zone("example.com", "pending"), zone("example.com"), zone("shop.example.com")];
    expect(coveringZone("www.shop.example.com", all)?.zone.name).toBe("shop.example.com");
    expect(coveringZone("example.com", all)?.zone.status).toBe("active");
    expect(coveringZone("notexample.com", all)).toBeNull();
  });
});
