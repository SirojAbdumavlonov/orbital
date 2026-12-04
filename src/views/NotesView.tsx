import { NotebookPen, Plus, Search, Trash2 } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { confirm } from "../components/ui";
import { relativeTime } from "../lib/format";
import { useKept } from "../lib/kept";
import { findNotes, Note, noteName, useNotes } from "../lib/notes";
import { SessionState } from "../store";

/** Notes about this server, each with a title: what runs where, how to deploy, who to call. Saved on this computer as you type. */
export function NotesView({ s }: { s: SessionState }) {
  const pid = s.profile.id;
  const saved = useNotes((x) => x.byProfile[pid]);
  const [notes, setNotes] = useState<Note[] | null>(null);
  const [sel, setSel] = useKept<string>(`${s.info.id}:notes:sel`, "");
  const [q, setQ] = useKept(`${s.info.id}:notes:q`, "");
  const latest = useRef<Note[] | null>(null);
  latest.current = notes;
  const [failed, setFailed] = useState(false);
  useEffect(() => { useNotes.getState().load(pid).then(setNotes, () => setFailed(true)); }, [pid]);
  // Saved half a second after you stop typing, and at once when you leave the tab.
  useEffect(() => {
    if (!notes || notes === saved) return;
    const t = setTimeout(() => useNotes.getState().save(pid, notes), 500);
    return () => clearTimeout(t);
  }, [notes]);
  useEffect(() => () => { if (latest.current) useNotes.getState().save(pid, latest.current); }, [pid]);

  if (failed) return <div className="empty"><div><h3>Couldn't read the notes</h3><p>Open the tab again to retry.</p></div></div>;
  if (!notes) return null;
  const shown = findNotes(notes, q);
  const cur = shown.find((n) => n.id === sel) ?? shown[0];
  const change = (patch: Partial<Note>) => cur && setNotes(notes.map((n) => (n.id === cur.id ? { ...n, ...patch, updated: Date.now() } : n)));
  const add = () => {
    const n = { id: crypto.randomUUID(), title: "", text: "", updated: Date.now() };
    setNotes([n, ...notes]);
    setSel(n.id);
    setQ("");
  };
  const remove = async () => {
    if (!cur) return;
    if ((cur.title.trim() || cur.text.trim()) && !(await confirm({ title: `Delete "${noteName(cur)}"?`, body: "The note can't be brought back.", confirmLabel: "Delete", danger: true }))) return;
    const rest = notes.filter((n) => n.id !== cur.id);
    setNotes(rest);
    useNotes.getState().save(pid, rest);
    setSel("");
  };

  return (
    <div className="view notes-view">
      <div className="notes-head">
        <NotebookPen size={15} className="faint" />
        <b>Notes about {s.profile.name}</b>
        <span className="spacer" />
        <span className="faint">{cur?.updated ? `Saved ${relativeTime(Math.floor(cur.updated / 1000))}` : "Saved on this computer as you type"}</span>
        <button className="btn" onClick={add}><Plus size={13} /> New note</button>
      </div>
      <div className="notes-body">
        {notes.length > 0 && (
          <nav className="notes-list">
            <div className="search"><Search size={13} /><input className="input" placeholder="Search notes" value={q} onChange={(e) => setQ(e.target.value)} /></div>
            {shown.map((n) => <button key={n.id} className={`nav-item ${cur?.id === n.id ? "on" : ""}`} onClick={() => setSel(n.id)}><span className="grow">{noteName(n)}</span></button>)}
            {shown.length === 0 && <p className="faint">No note has that.</p>}
          </nav>
        )}
        {cur ? (
          <div className="notes-edit">
            <div className="notes-title-row">
              <input className="input" aria-label="Title" placeholder="Title (optional)" value={cur.title} onChange={(e) => change({ title: e.target.value })} />
              <button className="icon-btn" aria-label="Delete note" title="Delete this note" onClick={() => void remove()}><Trash2 size={14} /></button>
            </div>
            <textarea key={cur.id} className="notes-text" aria-label="Note" value={cur.text} onChange={(e) => change({ text: e.target.value })} placeholder={"What runs on this server, how to deploy it, where the logs are, who to call…"} spellCheck />
          </div>
        ) : (
          <div className="empty"><div><h3>{notes.length ? "No note has that" : "No notes yet"}</h3><p>Keep a note per topic: deploys, logs, who to call.</p><button className="btn primary" onClick={add}><Plus size={13} /> New note</button></div></div>
        )}
      </div>
      <p className="faint notes-hint">Kept only on this computer, encrypted. Anyone using your computer account can still read them here, so keep passwords in a password manager.</p>
    </div>
  );
}
