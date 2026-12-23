import { useMemo, useState } from "react";
import { api, asApiError, type DockerStorage, type PruneChoice } from "../lib/api";
import { prunePreview, stoppedOnes } from "../lib/dockerPrune";
import { bytes } from "../lib/format";
import { runJob } from "../lib/jobs";
import { useRemote } from "../lib/remote";
import type { SessionState } from "../store";
import { Modal, Skeleton } from "./ui";

const AGES: [number | null, string][] = [[null, "Any age"], [24, "1 day"], [168, "7 days"], [720, "30 days"]];

/** Docker → Prune…: everything unused in one go, with what it would remove shown first. Volumes are never part of it. */
export function DockerPrune({ s, onClose, onDone }: { s: SessionState; onClose(): void; onDone(st: DockerStorage | null): void }) {
  const sid = s.info.id;
  const { data, error } = useRemote(() => Promise.all([api.listContainers(sid), api.dockerStorage(sid)]), [sid]);
  const [choice, setChoice] = useState<PruneChoice>({ containers: true, images: "untagged", networks: true, buildCache: true, olderHours: null });
  const [busy, setBusy] = useState(false);
  const set = (c: Partial<PruneChoice>) => setChoice({ ...choice, ...c });
  const p = useMemo(() => (data ? prunePreview(choice, data[0], data[1]) : null), [data, choice]);
  const upTo = choice.olderHours ? "up to " : "";
  const nothing = !p || (!p.containers.length && !p.images.length && !p.networks.length && !p.cache);
  const spareVolumes = data?.[1].volumes.filter((v) => !v.usedBy.length).length ?? 0;

  async function run() {
    setBusy(true);
    // The job shows how it goes; the dialog doesn't have to stay for it.
    onClose();
    try {
      const r = await runJob((on) => api.dockerPrune(sid, choice, on), {
        key: `images:${sid}`,
        title: "Docker prune",
        sid,
        quietHere: false,
        done: (r) => (r.failed.length ? { failed: `${bytes(r.reclaimed)} freed, but not everything went: ${r.failed.join("; ")}` } : `Docker prune: ${bytes(r.reclaimed)} freed`),
      });
      onDone(r.storage);
    } catch {
      // The job reports the error; part of it may still have gone.
      onDone(null);
    }
  }

  return (
    <Modal
      title="Docker prune"
      subtitle="Removes what Docker keeps but nothing uses. Running containers and volumes are never touched."
      onClose={onClose}
      footer={<>
        <button className="btn" onClick={onClose}>Cancel</button>
        <button className="btn danger" disabled={busy || nothing} onClick={() => void run()}>{nothing ? "Nothing to remove" : p.bytes ? `Remove ${upTo}${bytes(p.bytes)}` : "Remove"}</button>
      </>}
    >
      {error && <div className="alert">{asApiError(error).message}</div>}
      {!data && !error && <Skeleton rows={4} />}
      {data && p && (
        <div className="prune">
          <label className="prune-row">
            <input type="checkbox" checked={choice.containers} onChange={(e) => set({ containers: e.target.checked })} />
            <span><b>Stopped containers</b><small>{stoppedOnes(data[0]).length ? <span className="mono">{stoppedOnes(data[0]).map((c) => c.names.split(",")[0]).join(", ")}</span> : "None"}</small><small>Files written only inside them, and their logs, are deleted.</small></span>
          </label>
          <div className="prune-row">
            <input type="checkbox" aria-label="Images" checked={choice.images !== "none"} onChange={(e) => set({ images: e.target.checked ? "untagged" : "none" })} />
            <span>
              <b>Images</b>
              <div className="segmented">
                <button className={choice.images === "untagged" ? "on" : ""} onClick={() => set({ images: "untagged" })}>Untagged</button>
                <button className={choice.images === "unused" ? "on" : ""} onClick={() => set({ images: "unused" })}>All unused</button>
              </div>
              <small>{choice.images === "unused" ? "Every image no container uses. One you need later is downloaded again; one built only here has to be built again." : "Left over from rebuilds and newer pulls."}{choice.images !== "none" && ` ${p.images.length} now.`}</small>
            </span>
          </div>
          <label className="prune-row">
            <input type="checkbox" checked={choice.networks} onChange={(e) => set({ networks: e.target.checked })} />
            <span><b>Unused networks</b><small>{p.networks.length ? <span className="mono">{p.networks.join(", ")}</span> : choice.networks ? "None" : "Compose creates its own again when needed."}</small></span>
          </label>
          <label className="prune-row">
            <input type="checkbox" checked={choice.buildCache} onChange={(e) => set({ buildCache: e.target.checked })} />
            <span><b>Build cache</b><small>{bytes(data[1].buildCache ?? 0)} · the next build here takes longer.</small></span>
          </label>
          <div className="prune-age">
            <span>Created at least</span>
            <div className="segmented" aria-label="Age">
              {AGES.map(([h, label]) => <button key={label} className={choice.olderHours === h ? "on" : ""} onClick={() => set({ olderHours: h })}>{label}</button>)}
            </div>
          </div>
          {choice.olderHours && <p className="faint">Docker goes by when something was created, not when it was last used, so less than shown may go.</p>}
          <p className="faint">{spareVolumes ? `${spareVolumes} unused volume${spareVolumes === 1 ? "" : "s"} stay: they may hold data. Delete them one by one under Images & volumes.` : "Volumes stay: they hold data."}</p>
        </div>
      )}
    </Modal>
  );
}
