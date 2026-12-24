import type { Certificate, NginxSite, TlsReport } from "./api";

// What a certificate is used for and whether it will go on working. Pure; tested.

type C = Pick<Certificate, "name" | "domains">;

/** Does a certificate's name (or `*.example.com`) cover `name`? */
export const covers = (pattern: string, name: string) =>
  pattern.startsWith("*.") ? name.includes(".") && name.slice(name.indexOf(".") + 1).toLowerCase() === pattern.slice(2).toLowerCase() : pattern.toLowerCase() === name.toLowerCase();

const stock = (file: string) => /(^|\/)(default|default\.conf|nginx\.conf)$/.test(file);
export const usesCert = (c: C, site: Pick<NginxSite, "sslCertificate">) => !!site.sslCertificate?.includes(`/live/${c.name}/`);

/** Names nginx serves without HTTPS although this certificate covers them (the engine decides again: `certbot::waiting_for_https`). */
export function waiting(c: C, sites: NginxSite[]): string[] {
  const secure = new Set(sites.filter((x) => x.ssl).flatMap((x) => x.serverNames.map((n) => n.toLowerCase())));
  const names = sites.filter((x) => !x.ssl && !stock(x.file)).flatMap((x) => x.serverNames.map((n) => n.toLowerCase()));
  return [...new Set(names)].filter((n) => /^[a-z0-9.-]+\.[a-z0-9-]+$/.test(n) && !secure.has(n) && c.domains.some((d) => covers(d, n)));
}

export type RenewalProblem = "manual" | "noReload";
/** Why a renewal would fail, or work without visitors getting the new certificate. */
export function renewalProblem(c: Certificate, sites: NginxSite[] | null): RenewalProblem | null {
  if (c.authenticator === "manual") return "manual";
  return c.reloads === false && sites?.some((x) => usesCert(c, x)) ? "noReload" : null;
}

/** The certificate that new names would be added to: all of its names are among those asked for. */
export function extended<T extends C>(certs: T[], names: string[]): { cert: T; added: string[] } | null {
  const asked = names.map((n) => n.toLowerCase());
  const part = certs.filter((c) => c.domains.length > 0 && c.domains.every((d) => asked.includes(d)));
  const cert = part.sort((a, b) => b.domains.length - a.domains.length)[0];
  return cert ? { cert, added: asked.filter((n) => !cert.domains.includes(n)) } : null;
}

/** The certificate that was just issued for `names`: it covers them all, and of several the newest. */
export function issuedFor<T extends C & Pick<Certificate, "expires">>(certs: T[], names: string[]): T | null {
  const all = certs.filter((c) => names.length > 0 && names.every((n) => c.domains.some((d) => covers(d, n))));
  return all.sort((a, b) => Date.parse(b.expires ?? "") - Date.parse(a.expires ?? ""))[0] ?? null;
}

export type Live = "ok" | "other" | "old" | "untrusted";
/** What a visitor gets for `name`, compared with the certificate on the server. */
export function liveState(name: string, c: Certificate, r: TlsReport): Live {
  const leaf = r.chain[0];
  if (!leaf || !leaf.names.some((n) => covers(n, name))) return "other";
  const expires = c.expires ? Date.parse(c.expires) / 1000 : null;
  if (expires !== null && Math.abs(expires - leaf.notAfter) > 60) return leaf.notAfter < expires ? "old" : "other";
  return r.trusted ? "ok" : "untrusted";
}
