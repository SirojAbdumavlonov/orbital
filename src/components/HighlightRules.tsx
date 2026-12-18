import { useRef, useState } from "react";
import { Download, Plus, Trash2, Upload } from "lucide-react";
import { cleanRules, HighlightRule, loadRules, MAX_RULES, parseWords, readRulesFile, rulesFile, RuleKind, saveRules } from "../lib/highlightRules";
import { useStore } from "../store";

const LABEL: Record<RuleKind, string> = { error: "Error (red)", warn: "Warning (yellow)", ok: "Done (green)" };

/** Settings → Terminal: your own words to colour in command output, shareable as a file. */
export function HighlightRules() {
  const [rules, setRules] = useState<{ kind: RuleKind; text: string }[]>(() => loadRules().map((r) => ({ kind: r.kind, text: r.words.join(", ") })));
  const file = useRef<HTMLInputElement>(null);
  const toast = useStore((s) => s.toast);

  function commit(next: { kind: RuleKind; text: string }[]) {
    setRules(next);
    saveRules(next.map((r) => ({ kind: r.kind, words: parseWords(r.text) })));
  }
  const edit = (i: number, patch: Partial<{ kind: RuleKind; text: string }>) => commit(rules.map((r, j) => (j === i ? { ...r, ...patch } : r)));

  function exportRules() {
    const a = document.createElement("a");
    a.href = URL.createObjectURL(new Blob([rulesFile(loadRules())], { type: "application/json" }));
    a.download = "orbital-highlight-rules.json";
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 1000);
  }

  async function importFile(f: File | undefined) {
    if (!f) return;
    const r = readRulesFile(await f.text());
    if (!r.ok) return toast({ kind: "error", title: "Couldn't read that file", body: r.why });
    const merged: HighlightRule[] = cleanRules([...loadRules(), ...r.rules]);
    saveRules(merged);
    setRules(merged.map((x) => ({ kind: x.kind, text: x.words.join(", ") })));
    toast({ kind: "success", title: `${r.rules.length} rule${r.rules.length === 1 ? "" : "s"} added`, body: "They only colour text on screen. Remove any you don't want." });
  }

  return (
    <div className="hl-rules">
      {rules.map((r, i) => (
        <div key={i} className="hl-rule">
          <select className="input" value={r.kind} onChange={(e) => edit(i, { kind: e.target.value as RuleKind })} aria-label="Colour">
            {(Object.keys(LABEL) as RuleKind[]).map((k) => <option key={k} value={k}>{LABEL[k]}</option>)}
          </select>
          <input className="input mono" placeholder="OOM killed, connection lost" value={r.text} onChange={(e) => edit(i, { text: e.target.value })} aria-label="Words to colour" />
          <button className="btn ghost" title="Remove" aria-label="Remove rule" onClick={() => commit(rules.filter((_, j) => j !== i))}><Trash2 size={13} /></button>
        </div>
      ))}
      <div className="hl-actions">
        <button className="btn" disabled={rules.length >= MAX_RULES} onClick={() => commit([...rules, { kind: "error", text: "" }])}><Plus size={13} /> Add a rule</button>
        <button className="btn ghost" disabled={!rules.some((r) => parseWords(r.text).length)} onClick={exportRules}><Download size={13} /> Export</button>
        <button className="btn ghost" onClick={() => file.current?.click()}><Upload size={13} /> Import</button>
        <input ref={file} type="file" accept="application/json,.json" hidden onChange={(e) => { void importFile(e.target.files?.[0]); e.target.value = ""; }} />
      </div>
    </div>
  );
}
