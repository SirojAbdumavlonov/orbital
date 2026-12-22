import { useState } from "react";
import { addGroup, moveGroup, moveServers, useGroupFolders } from "../lib/groupFolders";
import { groupChanges } from "../lib/groupPlan";
import { groupPath, parentPath } from "../lib/groups";
import { useStore } from "../store";
import { Modal } from "./ui";

/** A new group (name, where, which servers), or the name and servers of one that exists (`group`). */
export function HomeGroupDialog({ group, inside = "", paths, onClose, onDone }: { group?: string; inside?: string; paths: string[]; onClose: () => void; onDone?: (path: string) => void }) {
  const profiles = useStore((x) => x.profiles);
  const [name, setName] = useState(() => group?.split("/").pop() ?? "");
  const [parent, setParent] = useState(inside);
  const [ticked, setTicked] = useState(() => new Set(group === undefined ? [] : profiles.filter((p) => groupPath(p.groupName) === group).map((p) => p.id)));
  const [find, setFind] = useState("");
  // Where the group will be: a rename keeps it inside the same group.
  const path = groupPath(`${group === undefined ? parent : parentPath(group)}/${name}`);
  const renamed = group !== undefined && path !== group;
  const taken = path !== group && useGroupFolders.getState().folders.concat(paths).includes(path);
  const slash = group !== undefined && name.includes("/");
  const ok = !!groupPath(name) && !taken && !slash;
  const q = find.trim().toLowerCase();
  const shown = profiles.filter((p) => !q || `${p.name} ${p.host} ${p.groupName ?? ""}`.toLowerCase().includes(q));
  const save = () => {
    if (!ok) return;
    if (group === undefined) addGroup(path);
    void (async () => {
      await moveServers(groupChanges(profiles, group ?? path, ticked));
      // Everything inside the group comes along under the new name.
      if (renamed) await moveGroup(group, path);
      onDone?.(path);
    })();
    onClose();
  };
  const toggle = (id: string) => setTicked((t) => { const n = new Set(t); if (!n.delete(id)) n.add(id); return n; });
  return (
    <Modal
      title={group === undefined ? "New group" : `Edit ${group}`}
      onClose={onClose}
      footer={<>
        <button className="btn" onClick={onClose}>Cancel</button>
        <button className="btn primary" disabled={!ok} onClick={save}>{group === undefined ? "Create group" : "Save"}</button>
      </>}
    >
      <label className="field">
        <span>Name</span>
        <input className="input" autoFocus value={name} placeholder="Production" onChange={(e) => setName(e.target.value)} onKeyDown={(e) => e.key === "Enter" && save()} />
        {taken && <span className="hint bad-text">There is already a group with this name here.</span>}
        {slash && <span className="hint bad-text">A name can't contain /. To move a group, right-click it in the sidebar.</span>}
      </label>
      {group === undefined && paths.length > 0 && (
        <label className="field">
          <span>Inside</span>
          <select className="input" value={parent} onChange={(e) => setParent(e.target.value)}>
            <option value="">No group (top level)</option>
            {paths.map((p) => <option key={p} value={p}>{p}</option>)}
          </select>
        </label>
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
