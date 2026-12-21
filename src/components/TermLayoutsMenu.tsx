import { LayoutGrid, Save, Trash2 } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { capture, cleanName, cleanRun, instantiate, MAX_RUN, useSavedLayouts, type SavedLayout } from "../lib/termLayouts";
import type { Layout } from "../lib/termLayout";
import { SessionState, useStore } from "../store";
import { Modal } from "./ui";

/** Terminal tab bar: open a saved layout, or save the one on screen (with a start command per terminal). */
export function TermLayoutsMenu({ s, layout, limit }: { s: SessionState; layout: Layout | null; limit: number }) {
  const sid = s.info.id;
  const { list, save, remove } = useSavedLayouts();
  const [open, setOpen] = useState(false);
  const [saving, setSaving] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const away = (e: MouseEvent) => !box.current?.contains(e.target as Node) && setOpen(false);
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [open]);

  const openLayout = (l: SavedLayout) => {
    const st = useStore.getState();
    const cur = st.sessions[sid];
    if (!cur) return;
    if (cur.terminals.length + l.slots.length > limit) {
      st.toast({ kind: "error", title: "Too many terminals", body: `"${l.name}" needs ${l.slots.length} terminals; this server allows ${limit} and ${cur.terminals.length} are open. Close some first.` });
      return;
    }
    for (const slot of l.slots) st.openTerminal(sid, slot.cwd, slot.root, undefined, slot.run || undefined);
    const fresh = useStore.getState().sessions[sid].terminals.slice(-l.slots.length);
    fresh.forEach((t, i) => { if (l.slots[i].title) st.renameTerminal(sid, t.key, l.slots[i].title); });
    useStore.getState().patch(sid, { termLayout: instantiate(l.tree, fresh.map((t) => t.key)), activeTerminal: fresh[0].key, tab: "terminal" });
    setOpen(false);
  };

  return (
    <div className="tmux-menu" ref={box}>
      <button className="icon-btn" aria-label="Terminal layouts" title="Terminal layouts: save the arrangement you made and open it again" onClick={() => setOpen(!open)}>
        <LayoutGrid size={14} />
      </button>
      {open && (
        <div className="tmux-pop" role="dialog" aria-label="Terminal layouts">
          <b>Terminal layouts</b>
          <p className="faint">Several terminals arranged the way you like, opened again with one click, on any server.</p>
          {list.length === 0 && <div className="faint">None saved yet.</div>}
          {list.map((l) => (
            <div key={l.id} className="tmux-row" style={{ display: "flex", gap: 6, alignItems: "center" }}>
              <button className="tmux-row" style={{ flex: 1, border: 0 }} onClick={() => openLayout(l)}>
                <span>{l.name}</span>
                <span className="faint">{l.slots.length} terminals</span>
              </button>
              <button className="icon-btn" aria-label={`Delete ${l.name}`} title="Delete" onClick={() => remove(l.id)}><Trash2 size={13} /></button>
            </div>
          ))}
          <button className="btn" disabled={!layout} title={layout ? undefined : "Drag a terminal next to another first"} onClick={() => { setSaving(true); setOpen(false); }}>
            <Save size={13} /> Save this layout…
          </button>
        </div>
      )}
      {saving && layout && <SaveDialog s={s} layout={layout} onClose={() => setSaving(false)} onSave={save} />}
    </div>
  );
}

function SaveDialog({ s, layout, onClose, onSave }: { s: SessionState; layout: Layout; onClose: () => void; onSave: (name: string, c: NonNullable<ReturnType<typeof capture>>) => void }) {
  const first = capture(layout, s.terminals, Object.fromEntries(s.terminals.map((t) => [t.key, t.startCmd ?? ""])))!;
  const [name, setName] = useState("");
  const [runs, setRuns] = useState<string[]>(first.slots.map((x) => x.run));
  const ok = cleanName(name).length > 0;
  return (
    <Modal
      title="Save terminal layout"
      subtitle="Opens these terminals in this arrangement on any server."
      onClose={onClose}
      footer={<><button className="btn" onClick={onClose}>Cancel</button><button className="btn primary" disabled={!ok} onClick={() => { onSave(name, { slots: first.slots.map((x, i) => ({ ...x, run: cleanRun(runs[i] ?? "") })), tree: first.tree }); onClose(); }}>Save</button></>}
    >
      <label className="field">
        <span>Name</span>
        <input className="input" autoFocus value={name} maxLength={40} placeholder="e.g. Deploy: logs and shell" onChange={(e) => setName(e.target.value)} />
      </label>
      <div className="field">
        <span>Command to run when each terminal opens (optional)</span>
        {first.slots.map((slot, i) => (
          <div key={i} style={{ display: "flex", gap: 8, alignItems: "center", marginTop: 6 }}>
            <span className="faint" style={{ minWidth: 90 }}>{slot.title}{slot.root ? " (root)" : ""}</span>
            <input className="input mono" value={runs[i] ?? ""} maxLength={MAX_RUN} placeholder="e.g. tail -f /var/log/syslog" onChange={(e) => setRuns(runs.map((r, j) => (j === i ? e.target.value : r)))} />
          </div>
        ))}
      </div>
      <p className="faint">Each command is typed and run for you as soon as its terminal opens, so save only commands you trust.</p>
    </Modal>
  );
}
