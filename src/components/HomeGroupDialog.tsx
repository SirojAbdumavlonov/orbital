import { useState } from "react";
import { addGroup, moveServers, useGroupFolders } from "../lib/groupFolders";
import { groupChanges } from "../lib/groupPlan";
import { groupPath } from "../lib/groups";
import { useStore } from "../store";
import { Modal } from "./ui";

/** A new group (name, where, which servers), or the servers of one that exists (`group`). */
export function HomeGroupDialog({ group, inside = "", paths, onClose }: { group?: string; inside?: string; paths: string[]; onClose: () => void }) {
  const profiles = useStore((x) => x.profiles);
  const [name, setName] = useState("");
  const [parent, setParent] = useState(inside);
  const [ticked, setTicked] = useState(() => new Set(group === undefined ? [] : profiles.filter((p) => groupPath(p.groupName) === group).map((p) => p.id)));
  const [find, setFind] = useState("");
  const path = group ?? groupPath(`${parent}/${name}`);
  const taken = group === undefined && useGroupFolders.getState().folders.concat(paths).includes(path);
  const ok = group !== undefined || (!!groupPath(name) && !taken);
  const q = find.trim().toLowerCase();
  const shown = profiles.filter((p) => !q || `${p.name} ${p.host} ${p.groupName ?? ""}`.toLowerCase().includes(q));
  const save = () => {
    if (!ok) return;
    addGroup(path);
    void moveServers(groupChanges(profiles, path, ticked));
    onClose();
  };
  const toggle = (id: string) => setTicked((t) => { const n = new Set(t); if (!n.delete(id)) n.add(id); return n; });
  return (
    <Modal
      title={group === undefined ? "New group" : `Servers in ${group}`}
      onClose={onClose}
      footer={<>
        <button className="btn" onClick={onClose}>Cancel</button>
        <button className="btn primary" disabled={!ok} onClick={save}>{group === undefined ? "Create group" : "Save"}</button>
      </>}
    >
      {group === undefined && (
        <>
          <label className="field">
            <span>Name</span>
            <input className="input" autoFocus value={name} placeholder="Production" onChange={(e) => setName(e.target.value)} onKeyDown={(e) => e.key === "Enter" && save()} />
            {taken && <span className="hint bad-text">There is already a group with this name here.</span>}
          </label>
          {paths.length > 0 && (
            <label className="field">
              <span>Inside</span>
              <select className="input" value={parent} onChange={(e) => setParent(e.target.value)}>
                <option value="">No group (top level)</option>
                {paths.map((p) => <option key={p} value={p}>{p}</option>)}
              </select>
            </label>
          )}
        </>
      )}
      <div className="field">
        <span>Servers</span>
        {profiles.length > 8 && <input className="input" placeholder="Filter servers" value={find} onChange={(e) => setFind(e.target.value)} />}
        <div className="group-picks">
          {shown.map((p) => (
            <label key={p.id} className="check">
              <input type="checkbox" checked={ticked.has(p.id)} onChange={() => toggle(p.id)} />
              <span>{p.name}</span>
              <small className="faint">{groupPath(p.groupName)}</small>
            </label>
          ))}
        </div>
        <span className="hint">You can also drag a server's tile onto a group on this page.</span>
      </div>
    </Modal>
  );
}
