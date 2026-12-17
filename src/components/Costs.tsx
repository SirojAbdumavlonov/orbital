import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { cleanCurrency, loadPrices, money, savePrices, summarize, totals, verdict, VERDICT_TEXT, type Load, type Price } from "../lib/costs";
import { useStore } from "../store";
import { Modal } from "./ui";

/** What each server costs a month, beside how much of it was used in the last 30 days. */
export function CostsDialog({ onClose }: { onClose: () => void }) {
  const profiles = useStore((x) => x.profiles).filter((p) => (p.protocol ?? "sftp") === "sftp");
  const [prices, setPrices] = useState(loadPrices);
  const [currency, setCurrency] = useState(() => Object.values(loadPrices())[0]?.currency ?? "$");
  const [loads, setLoads] = useState<Record<string, Load | null>>({});
  const ids = profiles.map((p) => p.id).join(" ");
  useEffect(() => {
    let alive = true;
    const to = Math.floor(Date.now() / 1000);
    for (const id of ids ? ids.split(" ") : []) {
      api.metricHistory(id, to - 30 * 86400, to, 720)
        .then(([, points]) => { if (alive) setLoads((all) => ({ ...all, [id]: summarize(points) })); })
        .catch(() => { if (alive) setLoads((all) => ({ ...all, [id]: null })); });
    }
    return () => { alive = false; };
  }, [ids]);

  function update(next: Record<string, Price>) {
    setPrices(next);
    savePrices(next);
  }
  function setAmount(id: string, text: string) {
    const amount = Number(text.replace(",", "."));
    const next = { ...prices };
    if (text && amount > 0 && isFinite(amount)) next[id] = { amount, currency: cleanCurrency(currency) };
    else delete next[id];
    update(next);
  }
  function changeCurrency(text: string) {
    setCurrency(text);
    update(Object.fromEntries(Object.entries(prices).map(([id, p]) => [id, { ...p, currency: cleanCurrency(text) }])));
  }

  const counted = profiles.flatMap((p) => (prices[p.id] ? [{ id: p.id, ...prices[p.id] }] : []));
  const idle = counted.filter((p) => verdict(loads[p.id] ?? null) === "idle");
  const pct = (n: number) => `${Math.round(n)}%`;
  return (
    <Modal wide title="What your servers cost" subtitle="Type what each one costs a month. Usage is what Orbital measured over the last 30 days, while it was connected." onClose={onClose}
      footer={<>
        <label className="cost-currency"><span>Currency</span><input value={currency} maxLength={6} onChange={(e) => changeCurrency(e.target.value)} /></label>
        <span className="spacer" />
        <button className="btn" onClick={onClose}>Done</button>
      </>}>
      {profiles.length === 0 ? <p className="faint">You have no SSH servers saved.</p> : (
        <div className="panel-table">
          <table className="table cost-table">
            <thead><tr><th>Server</th><th>Per month</th><th className="num">CPU</th><th className="num">Memory</th><th></th></tr></thead>
            <tbody>{profiles.map((p) => {
              const l = loads[p.id] ?? null;
              const v = verdict(l);
              return (
                <tr key={p.id}>
                  <td data-no-i18n>{p.name}</td>
                  <td><input className="cost-input" inputMode="decimal" aria-label={`${p.name} per month`} defaultValue={prices[p.id]?.amount ?? ""} placeholder="0" onChange={(e) => setAmount(p.id, e.target.value)} /></td>
                  <td className="num">{l ? pct(l.cpu) : "—"}</td>
                  <td className="num">{l ? pct(l.mem) : "—"}</td>
                  <td className={v === "idle" || v === "busy" ? "warn-text" : "faint"}>{p.id in loads ? VERDICT_TEXT[v] : "…"}</td>
                </tr>
              );
            })}</tbody>
          </table>
        </div>
      )}
      {counted.length > 0 && (
        <p className="cost-total">
          <span>Together:</span> <strong data-no-i18n>{totals(counted).map(money).join(" + ")}</strong> <span>a month</span>
          {idle.length > 0 && <> <span className="faint">· barely used:</span> <strong data-no-i18n>{totals(idle).map(money).join(" + ")}</strong></>}
        </p>
      )}
    </Modal>
  );
}
