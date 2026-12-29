import { ArrowRight } from "lucide-react";
import { useMemo, useState } from "react";
import { api, asApiError, FileEntry } from "../lib/api";
import { joinPath, parentPath } from "../lib/format";
import { newNames, NO_RULE, renameSteps } from "../lib/renameMany";
import { useStore } from "../store";
import { Modal } from "./ui";

/** New names for the selected files, shown before anything is renamed. */
export function RenameMany({ sid, entries, taken, onClose, onDone }: { sid: string; entries: FileEntry[]; taken: string[]; onClose(): void; onDone(): void }) {
  const [rule, setRule] = useState(NO_RULE);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const list = useMemo(() => newNames(entries.map((e) => e.name), rule, taken), [entries, rule, taken]);
  const changed = list.filter((r) => r.from !== r.to).length;
  const bad = list.some((r) => r.problem);
  const field = (key: "find" | "replace" | "before" | "after", label: string, first = false) => (
    <label>{label}<input className="input mono" autoFocus={first} spellCheck={false} value={rule[key]} onChange={(e) => setRule({ ...rule, [key]: e.target.value })} /></label>
  );

  async function go() {
    const dir = parentPath(entries[0].path);
    const steps = renameSteps(list, taken);
    setBusy(true);
    setError(null);
    let done = 0;
    try {
      for (const [from, to] of steps) { await api.rename(sid, joinPath(dir, from), joinPath(dir, to)); done++; }
      useStore.getState().toast({ kind: "success", title: `${changed} renamed` });
      onDone();
    } catch (e) {
      // What has a new name keeps it, so the list this window was opened with no longer fits.
      const m = asApiError(e).message;
      if (!done) { setError(m); setBusy(false); return; }
      useStore.getState().toast({ kind: "error", title: `Stopped after ${done} of ${steps.length} renames`, body: `${steps[done][0]}: ${m}` });
      onDone();
    }
  }

  return (
    <Modal wide title={`Rename ${entries.length} items`} onClose={onClose}
      footer={<><button className="btn" onClick={onClose}>Cancel</button><button className="btn primary" disabled={!changed || bad || busy} onClick={() => void go()}>{busy ? "Renaming…" : `Rename ${changed}`}</button></>}>
      {error && <div className="alert">{error}</div>}
      <div className="owner-row rename-rule">{field("find", "Find", true)}{field("replace", "Replace with")}</div>
      <div className="owner-row rename-rule">
        {field("before", "Put before the name")}{field("after", "Put after the name")}
        <label>Count from<input className="input" type="number" min={0} max={99999} value={rule.start} onChange={(e) => setRule({ ...rule, start: Math.max(0, Math.min(99999, Math.floor(Number(e.target.value) || 0))) })} /></label>
      </div>
      <p className="hint">Write <span className="mono">{"{n}"}</span> where a number should go. The ending, such as .jpg, stays.</p>
      <div className="rename-list mono" translate="no">
        {list.slice(0, 200).map((r) => (
          <div key={r.from} className={r.from === r.to && !r.problem ? "faint" : ""}>
            <span>{r.from}</span><ArrowRight size={12} className="faint" /><span className={r.problem ? "bad" : ""}>{r.to}{r.problem && <small> {r.problem}</small>}</span>
          </div>
        ))}
        {list.length > 200 && <div className="faint">and {list.length - 200} more</div>}
      </div>
    </Modal>
  );
}
