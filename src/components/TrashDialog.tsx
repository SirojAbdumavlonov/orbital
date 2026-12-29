import { File, Folder, RotateCcw, Trash2 } from "lucide-react";
import { useState } from "react";
import { api, asApiError, TrashItem } from "../lib/api";
import { baseName, bytes, parentPath, relativeTime } from "../lib/format";
import { useRemote } from "../lib/remote";
import { useStore } from "../store";
import { confirm, Modal, Skeleton } from "./ui";

/** What was deleted in Files and can still be put back. */
export function TrashDialog({ sid, onChanged, onClose }: { sid: string; onChanged(): void; onClose(): void }) {
  const toast = useStore((s) => s.toast);
  const { data, error, reload } = useRemote(() => api.trashList(sid), [sid]);
  const [busy, setBusy] = useState(false);
  const total = data?.reduce((n, i) => n + (i.bytes ?? 0), 0) ?? 0;

  async function act(run: () => Promise<void>, failed: string) {
    setBusy(true);
    try {
      await run();
      onChanged();
    } catch (e) {
      toast({ kind: "error", title: failed, body: asApiError(e).message });
    }
    await reload();
    setBusy(false);
  }
  const back = (i: TrashItem) => act(async () => {
    await api.trashRestore(sid, i, i.path);
    toast({ kind: "success", title: `${baseName(i.path)} is back`, body: i.path });
  }, `Couldn't put ${baseName(i.path)} back`);
  async function gone(list: TrashItem[]) {
    const one = list.length === 1 ? list[0] : null;
    const ok = await confirm({
      title: one ? `Delete ${baseName(one.path)} for good?` : "Empty the trash?",
      body: one ? <><span className="mono">{one.path}</span> can't be brought back after this.</> : <>{list.length} items ({bytes(total)}) are deleted from the server. This can't be undone.</>,
      confirmLabel: one ? "Delete" : "Empty the trash",
      danger: true,
    });
    if (ok) await act(() => api.trashEmpty(sid, list), "Couldn't delete it");
  }

  return (
    <Modal
      wide
      title="Trash"
      subtitle="What you delete in Files stays on the server for 30 days, and takes space there until then."
      onClose={onClose}
      footer={<>
        {!!data?.length && <button className="btn left" disabled={busy} onClick={() => void gone(data)}><Trash2 size={13} /> Empty the trash ({bytes(total)})</button>}
        <button className="btn primary" autoFocus onClick={onClose}>Close</button>
      </>}
    >
      {error && <div className="alert">{error.message}</div>}
      {!data && !error && <Skeleton rows={5} />}
      {data?.length === 0 && <div className="empty"><p>The trash is empty.</p></div>}
      {!!data?.length && (
        <div className="trash-list">
          {data.map((i) => (
            <div key={`${i.root}${i.id}`} className="trash-row">
              {i.dir ? <Folder size={15} color="var(--amber)" /> : <File size={15} className="faint" />}
              <span className="grow"><b>{baseName(i.path)}</b><small className="mono" title={i.path}>{parentPath(i.path)}</small></span>
              <span className="faint">{i.bytes === null ? "" : bytes(i.bytes)}</span>
              <span className="faint">{relativeTime(i.deleted)}</span>
              <button className="btn" disabled={busy} onClick={() => void back(i)}><RotateCcw size={13} /> Put back</button>
              <button className="icon-btn" disabled={busy} title="Delete for good" aria-label={`Delete ${baseName(i.path)} for good`} onClick={() => void gone([i])}><Trash2 size={14} /></button>
            </div>
          ))}
        </div>
      )}
    </Modal>
  );
}
