import { expect, it } from "vitest";
import type { Certificate, NginxSite, TlsReport } from "./api";
import { covers, extended, issuedFor, liveState, renewalProblem, waiting } from "./certs";

const cert = (name: string, domains: string[], more: Partial<Certificate> = {}): Certificate => ({ name, domains, expires: "2027-03-24T06:18:59Z", daysLeft: 89, valid: true, keyType: null, certificatePath: null, privateKeyPath: null, status: "", reloads: true, ...more });
const site = (file: string, serverNames: string[], ssl = false, sslCertificate: string | null = null) => ({ file, line: 1, serverNames, listens: [], ssl, sslCertificate, root: null, redirect: null, locations: [] }) as NginxSite;

it("a wildcard covers one level", () => {
  expect(covers("*.example.com", "a.example.com")).toBe(true);
  expect(covers("*.example.com", "a.b.example.com") || covers("*.example.com", "example.com")).toBe(false);
});

it("finds names served without the HTTPS they could have", () => {
  const c = cert("example.com", ["example.com", "www.example.com"]);
  const plain = site("/etc/nginx/sites-enabled/a", ["example.com", "www.example.com", "_", "other.test"]);
  expect(waiting(c, [plain])).toEqual(["example.com", "www.example.com"]);
  expect(waiting(c, [plain, site("/etc/nginx/sites-enabled/a", ["example.com"], true)])).toEqual(["www.example.com"]);
  expect(waiting(c, [site("/etc/nginx/sites-enabled/default", ["example.com"])])).toEqual([]);
});

it("tells which renewals won't work", () => {
  const used = [site("/a", ["example.com"], true, "/etc/letsencrypt/live/example.com/fullchain.pem")];
  const c = cert("example.com", ["example.com"], { reloads: false });
  expect(renewalProblem(c, used)).toBe("noReload");
  expect(renewalProblem(c, [])).toBe(null);
  expect(renewalProblem(c, null)).toBe(null);
  expect(renewalProblem({ ...c, reloads: true }, used)).toBe(null);
  expect(renewalProblem({ ...c, authenticator: "manual" }, null)).toBe("manual");
});

it("says which certificate gets the new names", () => {
  const certs = [cert("a", ["example.com"]), cert("b", ["example.com", "x.example.com"]), cert("c", ["example.com", "gone.example.com"])];
  expect(extended(certs, ["example.com", "WWW.example.com"])).toMatchObject({ cert: { name: "a" }, added: ["www.example.com"] });
  expect(extended(certs, ["x.example.com", "example.com"])).toMatchObject({ cert: { name: "b" }, added: [] });
  expect(extended(certs, ["new.example.com"])).toBe(null);
});

it("finds the certificate just issued", () => {
  const old = cert("a", ["example.com", "www.example.com"], { expires: "2026-12-30T00:00:00Z" });
  const fresh = cert("a-0001", ["example.com", "www.example.com"]);
  const names = ["example.com", "www.example.com"];
  expect(issuedFor([old, fresh, cert("b", ["example.com"])], names)?.name).toBe("a-0001");
  expect(issuedFor([cert("b", ["example.com"])], names)).toBe(null);
  expect(issuedFor([old], [])).toBe(null);
});

it("compares what visitors get with the certificate on the server", () => {
  const c = cert("example.com", ["example.com"]);
  const at = Date.parse(c.expires!) / 1000;
  const r = (names: string[], notAfter = at, trusted = true) => ({ trusted, chain: [{ names, notAfter }] }) as unknown as TlsReport;
  expect(liveState("example.com", c, r(["example.com"]))).toBe("ok");
  expect(liveState("example.com", c, r(["api.example.net"], at, false))).toBe("other");
  expect(liveState("example.com", c, r(["example.com"], at - 60 * 86400))).toBe("old");
  expect(liveState("example.com", c, r(["example.com"], at + 60 * 86400))).toBe("other");
  expect(liveState("example.com", c, r(["example.com"], at, false))).toBe("untrusted");
});
