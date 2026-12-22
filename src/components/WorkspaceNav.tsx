import { Layers, Pencil, Plus, Trash2 } from "lucide-react";
import { useState } from "react";
import { useWorkspaces } from "../lib/workspaces";
import { useStore } from "../store";
import { openContextMenu } from "./ContextMenu";

/** Open a workspace: its terminals start (once) and it takes the main area. */
export function openWorkspace(id: string) {
  useWorkspaces.getState().open(id);
  useStore.getState().showWorkspace(id);
}

/** The sidebar's list of workspaces, with a button to start a new one. */
export function WorkspaceNav() {
  const list = useWorkspaces((x) => x.list);
  const shown = useStore((x) => x.wsShown);
  const [naming, setNaming] = useState<"new" | string | null>(null);
  const finish = (name: string) => {
    const was = naming;
    setNaming(null);
    if (!name.trim()) return;
    if (was === "new") openWorkspace(useWorkspaces.getState().create(name));
    else if (was) useWorkspaces.getState().rename(was, name);
  };
  return (
    <div className="ws-nav">
      <div className="ws-nav-head">
        <span>Workspaces</span>
        <button className="icon-btn" aria-label="New workspace" title="New workspace: terminals from several servers in one place" onClick={() => setNaming("new")}><Plus size={13} /></button>
      </div>
      {list.map((w) => (
        naming === w.id ? (
          <input key={w.id} className="input ws-name" autoFocus defaultValue={w.name} aria-label="Workspace name" onFocus={(e) => e.target.select()} onBlur={(e) => finish(e.target.value)} onKeyDown={(e) => { if (e.key === "Enter") e.currentTarget.blur(); if (e.key === "Escape") setNaming(null); }} />
        ) : (
          <button
            key={w.id}
            className={`nav-item ${shown === w.id ? "on" : ""}`}
            title={`${w.name}: ${w.terms.length} terminal${w.terms.length === 1 ? "" : "s"}`}
            onClick={() => openWorkspace(w.id)}
            onContextMenu={(e) => openContextMenu(e, [
              { label: "Rename", icon: Pencil, run: () => setNaming(w.id) },
              { label: "Delete workspace", icon: Trash2, run: () => useWorkspaces.getState().remove(w.id) },
            ])}
          >
            <Layers size={15} /> <span className="ws-nav-name">{w.name}</span> <small>{w.terms.length}</small>
          </button>
        )
      ))}
      {naming === "new" && (
        <input className="input ws-name" autoFocus placeholder="Name, e.g. Production" aria-label="Workspace name" onBlur={(e) => finish(e.target.value)} onKeyDown={(e) => { if (e.key === "Enter") e.currentTarget.blur(); if (e.key === "Escape") setNaming(null); }} />
      )}
    </div>
  );
}
