import { useEffect } from "react";
import { api, DnsZone } from "./api";
import { domainRows, dueWarnings, expiryText } from "./domains";
import { useStore } from "../store";

const KEY = "orbital.domainWarned";
const EVERY = 6 * 3600_000;
const STALE = 24 * 3600_000;

/**
 * Look up saved domains once a day and say which ones are about to expire.
 * Uses only the saved list (public lookups): no provider token is read, so
 * nothing ever asks for Touch ID by itself.
 */
async function check() {
  let saved = await api.domains();
  for (const d of saved.filter((d) => !d.found.checkedAt || Date.now() - Date.parse(d.found.checkedAt) > STALE)) {
    const fresh = await api.refreshDomain(d.id);
    saved = saved.map((x) => (x.id === fresh.id ? fresh : x));
  }
  const zones: Record<string, DnsZone[]> = {};
  let warned: Record<string, string> = {};
  try { warned = JSON.parse(localStorage.getItem(KEY) ?? "{}"); } catch { /* start again */ }
  for (const w of dueWarnings(domainRows(saved, [], zones), warned)) {
    const body = w.registrar ? `Renew it at ${w.registrar}.` : "Renew it at your registrar.";
    const title = `${w.name}: ${expiryText(w.days)}`;
    useStore.getState().toast({ kind: "error", title, body, action: { label: "Show domains", run: () => useStore.getState().setGlobalView("domains") } });
    if (!document.hasFocus()) void api.notify(title, body).catch(() => {});
    warned[w.name] = new Date().toISOString().slice(0, 10);
  }
  localStorage.setItem(KEY, JSON.stringify(warned));
}

export function useDomainWatch() {
  useEffect(() => {
    const run = () => void check().catch(() => {});
    const first = window.setTimeout(run, 10_000);
    const every = window.setInterval(run, EVERY);
    return () => { clearTimeout(first); clearInterval(every); };
  }, []);
}
