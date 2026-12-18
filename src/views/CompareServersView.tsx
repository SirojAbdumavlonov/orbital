import { GitCompareArrows } from "lucide-react";
import { useState } from "react";
import { api, type CompareSection } from "../lib/api";
import { useKept } from "../lib/kept";
import { accessServers, onServer, whyNot } from "../lib/serverAccess";
import { SessionState, useStore } from "../store";

const SHOWN = 40;

/** What differs between this server and another of yours. */
export function CompareServersView({ s }: { s: SessionState }) {
  const sid = s.info.id;
  const others = accessServers(useStore((x) => x.profiles)).filter((p) => p.id !== s.profile.id);
  const [other, setOther] = useKept<string>(`${sid}:compare:other`, "");
  const [result, setResult] = useKept<{ name: string; sections: CompareSection[] } | null>(`${sid}:compare:result`, null);
  const [all, setAll] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const chosen = others.find((p) => p.id === other) ?? others[0];

  async function run() {
    if (!chosen || busy) return;
    setBusy(true);
    setError(null);
    const open = () => Object.values(useStore.getState().sessions).find((x) => x.profile.id === chosen.id && !x.lost)?.info.id ?? null;
    try {
      const sections = await onServer(chosen.id, open, (b) => api.compareServers(sid, b));
      setResult({ name: chosen.name, sections });
    } catch (e) {
      setError(whyNot(e));
    }
    setBusy(false);
  }

  const cell = (v: string | null) => (v == null ? <td className="faint">not there</td> : <td className="mono" data-no-i18n>{v}</td>);
  return (
    <div className="page compare-page">
      <div className="compare-bar">
        <GitCompareArrows size={16} />
        <span>Compare <strong data-no-i18n>{s.profile.name}</strong> with</span>
        <select value={chosen?.id ?? ""} disabled={!others.length || busy} onChange={(e) => setOther(e.target.value)}>
          {others.map((p) => <option key={p.id} value={p.id} data-no-i18n>{p.name}</option>)}
        </select>
        <button className="btn primary" disabled={!chosen || busy} onClick={run}>{busy ? "Comparing…" : "Compare"}</button>
      </div>
      {!others.length && <p className="faint">Add a second server to compare this one with it.</p>}
      {error && <div className="notice bad-text">{error}</div>}
      {!result && !error && others.length > 0 && <p className="faint">For when something works on one server and not on the other. Both are only read; nothing is changed.</p>}
      {result?.sections.map((sec) => {
        const rows = all.includes(sec.id) ? sec.rows : sec.rows.slice(0, SHOWN);
        return (
          <section key={sec.id} className="compare-section">
            <h3>{sec.title} <span className="faint">{sec.rows.length ? `${sec.rows.length} different, ${sec.same} the same` : "the same"}</span></h3>
            {rows.length > 0 && (
              <div className="panel-table"><table className="table compare-table">
                <thead><tr><th></th><th data-no-i18n>{s.profile.name}</th><th data-no-i18n>{result.name}</th></tr></thead>
                <tbody>{rows.map((r) => <tr key={r.name}><td data-no-i18n={sec.id !== "system" || undefined}>{r.name}</td>{cell(r.left)}{cell(r.right)}</tr>)}</tbody>
              </table></div>
            )}
            {rows.length < sec.rows.length && <button className="btn" onClick={() => setAll([...all, sec.id])}>Show all {sec.rows.length}</button>}
          </section>
        );
      })}
    </div>
  );
}
