import { DnsCheck } from "./api";

export type Readiness =
  /** At least one resolver sees this server's address and none sees another. */
  | { state: "here"; lagging: string[] }
  /** A resolver sees a different address. */
  | { state: "elsewhere"; others: string[] }
  /** No record yet (or it hasn't spread to any resolver). */
  | { state: "none" }
  /** No resolver could be asked. */
  | { state: "unknown"; error: string };

/**
 * Does a name point at this server? One slow or not-yet-updated resolver
 * doesn't make it "no": a new record takes a while to reach every resolver,
 * and Let's Encrypt asks the domain's own name servers anyway.
 */
export function readiness(c: DnsCheck): Readiness {
  const expected = new Set(c.expected);
  const answered = c.answers.filter((a) => a.status === "NOERROR" && a.values.length > 0);
  const others = [...new Set(answered.flatMap((a) => a.values).filter((v) => !expected.has(v)))];
  if (others.length > 0) return { state: "elsewhere", others };
  const confirmed = answered.filter((a) => a.values.some((v) => expected.has(v)));
  if (confirmed.length > 0) {
    return { state: "here", lagging: c.answers.filter((a) => !confirmed.includes(a)).map((a) => a.resolver) };
  }
  if (c.answers.length > 0 && c.answers.every((a) => a.error)) return { state: "unknown", error: c.answers[0].error ?? "no answer" };
  return { state: "none" };
}

/**
 * Resolvers still give an old answer (another address): which one, and the
 * most seconds any of them will keep it cached. After that they ask the
 * domain's own servers again; if the answer is still old then, the record
 * itself hasn't changed.
 */
export function staleAnswer(c: DnsCheck): { old: string[]; secs: number | null } | null {
  if (c.verified || c.expected.length === 0) return null;
  const expected = new Set(c.expected);
  const wrong = c.answers.filter((a) => a.status === "NOERROR" && a.values.length > 0 && !a.values.some((v) => expected.has(v)));
  if (wrong.length === 0) return null;
  const ttls = wrong.map((a) => a.ttl).filter((t): t is number => typeof t === "number");
  return { old: [...new Set(wrong.flatMap((a) => a.values))], secs: ttls.length ? Math.max(...ttls) : null };
}

/** `about 52 minutes`, `under a minute`. */
export function cacheLeft(secs: number): string {
  if (secs < 60) return "under a minute";
  const m = Math.round(secs / 60);
  if (m < 90) return `about ${m} minute${m === 1 ? "" : "s"}`;
  const h = Math.round(secs / 3600);
  return `about ${h} hour${h === 1 ? "" : "s"}`;
}
