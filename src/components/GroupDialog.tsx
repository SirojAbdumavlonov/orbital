import { useState } from "react";
import { groupPath } from "../lib/groups";
import { Modal } from "./ui";

export type GroupAsk =
  | { kind: "new"; inside: string }
  | { kind: "rename"; path: string }
  | { kind: "move"; id: string; name: string; current: string };

/** Asks for a new group's name, a group's new path, or the group a server should move to. */
export function GroupDialog({ ask, paths, onDone, onClose }: { ask: GroupAsk; paths: string[]; onDone: (path: string) => void; onClose: () => void }) {
  const [value, setValue] = useState(ask.kind === "rename" ? ask.path : ask.kind === "move" ? ask.current : "");
  const path = ask.kind === "new" ? groupPath(`${ask.inside}/${value}`) : groupPath(value);
  const ok = ask.kind === "move" ? path !== ask.current : ask.kind === "new" ? !!groupPath(value) && !paths.includes(path) : !!path && path !== ask.path && !path.startsWith(`${ask.path}/`);
  const submit = () => {
    if (!ok) return;
    onDone(path);
    onClose();
  };
  const title = ask.kind === "new" ? (ask.inside ? `New group inside ${ask.inside}` : "New group") : ask.kind === "rename" ? "Rename or move group" : `Move ${ask.name}`;
  return (
    <Modal title={title} onClose={onClose} footer={<>
      <button className="btn" onClick={onClose}>Cancel</button>
      <button className="btn primary" disabled={!ok} onClick={submit}>{ask.kind === "new" ? "Create group" : "Save"}</button>
    </>}>
      <label className="field">
        <span>{ask.kind === "new" ? "Name" : "Group"}</span>
        <input className="input" autoFocus list="group-paths" value={value} onChange={(e) => setValue(e.target.value)} onKeyDown={(e) => e.key === "Enter" && submit()} placeholder={ask.kind === "new" ? "development" : "orbital/development"} />
        <span className="hint">
          {ask.kind === "new" ? "A / makes a group inside a group: development/environment." : ask.kind === "move" ? "Pick a group or type a new one. Leave it empty for no group." : "Change the part before the last / to move it, with everything inside, into another group."}
        </span>
      </label>
      {ask.kind !== "new" && <datalist id="group-paths">{paths.map((p) => <option key={p} value={p} />)}</datalist>}
    </Modal>
  );
}
