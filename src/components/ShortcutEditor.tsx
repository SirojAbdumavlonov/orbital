import { RotateCcw } from "lucide-react";
import { useEffect, useState } from "react";
import { capture, comboLabel, comboOf, comboProblem, readKeymap, SHORTCUTS, useKeymap, type ShortcutId } from "../lib/keymap";

/** Settings → Shortcuts: click one, press the new keys. Esc leaves it as it was. */
export function ShortcutEditor() {
  const { map, set, reset } = useKeymap();
  const [waiting, setWaiting] = useState<ShortcutId | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const plain = readKeymap(null);
  useEffect(() => {
    if (!waiting) return;
    capture.on = true;
    const keys = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Escape") return setWaiting(null);
      const combo = comboOf(e);
      if (!combo) return;
      const why = comboProblem(waiting, combo, useKeymap.getState().map);
      setProblem(why);
      if (why) return;
      set(waiting, combo);
      setWaiting(null);
    };
    const away = () => setWaiting(null);
    window.addEventListener("keydown", keys, true);
    window.addEventListener("mousedown", away);
    window.addEventListener("blur", away);
    return () => {
      capture.on = false;
      window.removeEventListener("keydown", keys, true);
      window.removeEventListener("mousedown", away);
      window.removeEventListener("blur", away);
    };
  }, [waiting, set]);
  const changed = SHORTCUTS.some((s) => map[s.id] !== plain[s.id]);
  return (
    <div className="shortcut-editor">
      {SHORTCUTS.map((s) => (
        <div key={s.id} className="shortcut-row">
          <span>{s.title}</span>
          {map[s.id] !== plain[s.id] && <button className="icon-btn" aria-label={`Restore ${s.title}`} title={`Back to ${comboLabel(plain[s.id])}`} onClick={() => { const why = comboProblem(s.id, plain[s.id], map); setProblem(why); if (!why) set(s.id, null); }}><RotateCcw size={12} /></button>}
          <button className={`shortcut-key ${waiting === s.id ? "waiting" : ""}`} aria-label={`Change ${s.title}`} onMouseDown={(e) => e.stopPropagation()} onClick={() => { setProblem(null); setWaiting(s.id); }}>
            {waiting === s.id ? "Press keys…" : <kbd>{comboLabel(map[s.id])}</kbd>}
          </button>
        </div>
      ))}
      {problem && <p className="shortcut-problem" role="alert">{problem}</p>}
      {changed && <button className="btn" onClick={() => { reset(); setProblem(null); }}>Restore all shortcuts</button>}
    </div>
  );
}
