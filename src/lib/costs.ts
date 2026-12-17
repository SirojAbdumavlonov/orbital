/** What each server costs a month, and whether it looks worth it. Kept on this computer. */
export interface Price { amount: number; currency: string }

const KEY = "orbital.costs";

export function loadPrices(): Record<string, Price> {
  try {
    const raw: unknown = JSON.parse(localStorage.getItem(KEY) ?? "{}");
    const out: Record<string, Price> = {};
    if (raw && typeof raw === "object") {
      for (const [id, v] of Object.entries(raw as Record<string, Partial<Price>>)) {
        if (typeof v?.amount === "number" && v.amount > 0 && isFinite(v.amount)) out[id] = { amount: v.amount, currency: cleanCurrency(v.currency ?? "") };
      }
    }
    return out;
  } catch {
    return {};
  }
}

export function savePrices(p: Record<string, Price>) {
  try { localStorage.setItem(KEY, JSON.stringify(p)); } catch { /* private mode */ }
}

export const cleanCurrency = (s: string) => s.trim().slice(0, 6) || "$";

/** What was measured on a server over the last 30 days. */
export interface Load { cpu: number; cpuPeak: number; mem: number; memPeak: number; days: number }

export function summarize(points: { t: number; cpu: number | null; mem: number }[]): Load | null {
  if (!points.length) return null;
  let cpu = 0, cpuN = 0, cpuPeak = 0, mem = 0, memPeak = 0;
  const days = new Set<number>();
  for (const p of points) {
    if (p.cpu != null) { cpu += p.cpu; cpuN++; cpuPeak = Math.max(cpuPeak, p.cpu); }
    mem += p.mem;
    memPeak = Math.max(memPeak, p.mem);
    days.add(Math.floor(p.t / 86400));
  }
  return { cpu: cpuN ? cpu / cpuN : 0, cpuPeak, mem: mem / points.length, memPeak, days: days.size };
}

export type Verdict = "unknown" | "idle" | "roomy" | "busy" | "fine";

/** Only says something once the server was looked at on a few different days. */
export function verdict(l: Load | null): Verdict {
  if (!l || l.days < 3) return "unknown";
  if (l.cpu >= 70 || l.mem >= 88) return "busy";
  if (l.cpu < 5 && l.mem < 30 && l.cpuPeak < 40) return "idle";
  if (l.cpu < 20 && l.mem < 50 && l.cpuPeak < 70 && l.memPeak < 70) return "roomy";
  return "fine";
}

export const VERDICT_TEXT: Record<Verdict, string> = {
  unknown: "Not enough measurements yet",
  idle: "Barely used: could you cancel it?",
  roomy: "A smaller plan would probably do",
  busy: "Working hard: may need a bigger plan",
  fine: "About the right size",
};

/** Monthly totals, one per currency, largest first. */
export function totals(prices: Price[]): Price[] {
  const by = new Map<string, number>();
  for (const p of prices) by.set(p.currency, (by.get(p.currency) ?? 0) + p.amount);
  return [...by].map(([currency, amount]) => ({ currency, amount })).sort((a, b) => b.amount - a.amount);
}

export function money(p: Price): string {
  const n = p.amount.toLocaleString(undefined, { maximumFractionDigits: 2 });
  return /^[^\p{L}]$/u.test(p.currency) ? `${p.currency}${n}` : `${n} ${p.currency}`;
}
