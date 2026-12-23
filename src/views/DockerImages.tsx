import { DockerPrune } from "../components/DockerPrune";
import { Download, Eraser, FolderOpen, HardDrive, Network, Layers, RefreshCw, Search, Trash2 } from "lucide-react";
import { ReactNode, useEffect, useMemo, useState } from "react";
import { confirm, Modal, Rows, Skeleton } from "../components/ui";
import { api, asApiError, DockerImage, DockerStorage, ImageAction } from "../lib/api";
import { bytes } from "../lib/format";
import { runJob } from "../lib/jobs";
import { useKept } from "../lib/kept";
import { SessionState, useStore } from "../store";

const short = (id: string) => id.replace(/^sha256:/, "").slice(0, 12);

/**
 * Docker → Images & volumes: what Docker stores on the server, what uses it,
 * and the clean-ups. Volumes hold data, so they're removed one by one, only
 * when no container uses them, after typing the name.
 */
export function DockerImages({ s, modeSwitch }: { s: SessionState; modeSwitch: ReactNode }) {
  const sid = s.info.id;
  const toast = useStore((x) => x.toast);
  const [st, setSt] = useState<DockerStorage | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState(false);
  const [q, setQ] = useKept(`${sid}:dockerImages:q`, "");
  const [pulling, setPulling] = useState(false);
  const [pruning, setPruning] = useState(false);

  async function load() {
    setLoading(true);
    try {
      setSt(await api.dockerStorage(sid));
      setError(null);
    } catch (e) {
      setError(asApiError(e).message);
    } finally {
      setLoading(false);
    }
  }
  useEffect(() => { void load(); }, [sid]);

  async function run(action: ImageAction, title: string) {
    setBusy(true);
    try {
      const r = await runJob((p) => api.imageAction(sid, action, p), {
        key: `images:${sid}`,
        title,
        sid,
        done: (r) => (r.reclaimed != null ? `${title}: ${bytes(r.reclaimed)} freed` : `${title}: done`),
      });
      setSt(r.storage);
    } catch {
      // The job reports the error.
    } finally {
      setBusy(false);
    }
  }

  async function prune(kind: "dangling" | "unused" | "cache") {
    if (!st) return;
    const what = {
      dangling: { title: "Remove untagged images?", body: <>Images without a name that no container uses ({bytes(st ? danglingBytes(st) : 0)}). They're left over from rebuilds and pulls of newer versions.</>, action: { kind: "pruneDangling" } as ImageAction, label: "Remove untagged images" },
      unused: { title: "Remove every unused image?", body: <>Every image no container uses, named or not ({bytes(unusedBytes(st))}). A container you create later from one of them downloads it again.</>, action: { kind: "pruneUnused" } as ImageAction, label: "Remove unused images" },
      cache: { title: "Empty the build cache?", body: <>Layers kept to speed up <span className="mono">docker build</span> ({bytes(st.buildCache ?? 0)}). The next build on this server takes longer.</>, action: { kind: "pruneBuildCache" } as ImageAction, label: "Empty build cache" },
    }[kind];
    if (!(await confirm({ title: what.title, body: what.body, confirmLabel: what.label, danger: true }))) return;
    await run(what.action, what.label);
  }

  async function removeImage(i: DockerImage) {
    const name = i.reference ?? short(i.id);
    if (!(await confirm({ title: `Remove ${name}?`, body: <>The image ({bytes(i.size)}) is deleted from this server. It can be pulled again from its registry.</>, confirmLabel: "Remove image", danger: true }))) return;
    await run({ kind: "remove", id: i.id }, `Remove ${name}`);
  }

  async function removeVolume(name: string, size: number | null) {
    const ok = await confirm({
      title: `Delete volume ${name}?`,
      body: <>Every file in it{size != null ? ` (${bytes(size)})` : ""} is deleted for good: databases, uploads, whatever the containers kept there. There is no undo. Download the folder first if you might need it.</>,
      confirmLabel: "Delete volume",
      danger: true,
      requireText: name,
    });
    if (!ok) return;
    setBusy(true);
    try {
      setSt(await api.removeVolume(sid, name));
      toast({ kind: "success", title: `Volume ${name} deleted` });
    } catch (e) {
      toast({ kind: "error", title: "The volume wasn't deleted", body: asApiError(e).message });
    } finally {
      setBusy(false);
    }
  }

  const needle = q.trim().toLowerCase();
  const images = useMemo(() => (st?.images ?? []).filter((i) => !needle || (i.reference ?? "").toLowerCase().includes(needle) || i.id.includes(needle) || i.usedBy.some((u) => u.toLowerCase().includes(needle))), [st, needle]);
  const networks = useMemo(() => (st?.networks ?? []).filter((n) => !needle || n.name.toLowerCase().includes(needle) || (n.project ?? "").toLowerCase().includes(needle) || n.usedBy.some((u) => u.toLowerCase().includes(needle))), [st, needle]);
  const unusedNets = (st?.networks ?? []).filter((n) => !n.builtin && n.usedBy.length === 0);
  const volumes = useMemo(() => (st?.volumes ?? []).filter((v) => !needle || v.name.toLowerCase().includes(needle) || (v.project ?? "").toLowerCase().includes(needle) || v.usedBy.some((u) => u.toLowerCase().includes(needle))), [st, needle]);
  const imageTotal = uniqueBytes(st?.images ?? []);
  const volumeTotal = (st?.volumes ?? []).reduce((n, v) => n + (v.size ?? 0), 0);

  return (
    <div className="view">
      <div className="toolbar">
        {modeSwitch}
        <div className="search"><Search size={14} /><input className="input" placeholder="Find an image or volume" value={q} onChange={(e) => setQ(e.target.value)} /></div>
        <span className="spacer" />
        <button className="btn" disabled={busy} title="Remove unused containers, images, networks and build cache in one go" onClick={() => setPruning(true)}><Eraser size={13} /> Prune…</button>
        <button className="btn" disabled={busy} onClick={() => setPulling(true)}><Download size={13} /> Pull image…</button>
        <button className="icon-btn" aria-label="Refresh" onClick={() => void load()}><RefreshCw size={14} className={loading ? "spin" : ""} /></button>
      </div>
      {pruning && <DockerPrune s={s} onClose={() => setPruning(false)} onDone={(x) => (x ? setSt(x) : void load())} />}
      {error && <div className="alert" style={{ margin: 12 }}>{error}</div>}
      {st?.error && <div className="alert" style={{ margin: 12 }}>Docker said: <span className="mono">{st.error}</span></div>}
      <div className="scroll docker-storage">
        {!st && loading && <Skeleton rows={8} />}
        {st && (
          <div className="storage-cards">
            <div className="card storage-card">
              <div className="faint"><Layers size={13} /> Images</div>
              <b>{bytes(imageTotal)}</b>
              <span className="faint">{st.images.length} images · {bytes(unusedBytes(st))} unused</span>
              <div className="actions">
                <button className="btn" disabled={busy || danglingBytes(st) === 0} onClick={() => void prune("dangling")}>Remove untagged ({bytes(danglingBytes(st))})</button>
                <button className="btn danger" disabled={busy || unusedBytes(st) === 0} onClick={() => void prune("unused")}>Remove unused</button>
              </div>
            </div>
            <div className="card storage-card">
              <div className="faint"><HardDrive size={13} /> Volumes</div>
              <b>{bytes(volumeTotal)}</b>
              <span className="faint">{st.volumes.length} volumes · {st.volumes.filter((v) => v.usedBy.length === 0).length} not used by any container</span>
            </div>
            <div className="card storage-card">
              <div className="faint">Build cache</div>
              <b>{bytes(st.buildCache ?? 0)}</b>
              <span className="faint">Layers kept for faster builds</span>
              <div className="actions"><button className="btn" disabled={busy || !st.buildCache} onClick={() => void prune("cache")}>Empty cache</button></div>
            </div>
          </div>
        )}

        <h4 className="section-title">Images</h4>
        <div className="panel-table">
          <table className="table">
            <thead><tr><th>Image</th><th>ID</th><th className="num">Size</th><th>Created</th><th>Used by</th><th /></tr></thead>
            <Rows>
              {images.map((i) => (
                <tr key={i.id + (i.reference ?? "")}>
                  <td className="mono nowrap">{i.reference ?? <span className="faint">untagged</span>}</td>
                  <td className="mono faint">{short(i.id)}</td>
                  <td className="num">{bytes(i.size)}</td>
                  <td className="faint nowrap">{i.created}</td>
                  <td>{i.usedBy.length ? <span className={i.running ? "ok-text" : "muted"}>{i.usedBy.join(", ")}</span> : <span className="faint">nothing</span>}</td>
                  <td className="row-actions">
                    {i.reference && <button className="icon-btn" title={`Pull ${i.reference} again (a newer version, if there is one)`} aria-label="Pull again" disabled={busy} onClick={() => void run({ kind: "pull", reference: i.reference! }, `Pull ${i.reference}`)}><Download size={13} /></button>}
                    <button className="icon-btn" title={i.usedBy.length ? "A container uses this image" : "Remove this image"} aria-label="Remove image" disabled={busy || i.usedBy.length > 0} onClick={() => void removeImage(i)}><Trash2 size={13} /></button>
                  </td>
                </tr>
              ))}
            </Rows>
          </table>
        </div>
        {st && images.length === 0 && <p className="faint" style={{ padding: "0 16px" }}>{st.images.length ? "No images match." : "No images on this server."}</p>}

        <h4 className="section-title">Volumes</h4>
        <div className="panel-table">
          <table className="table">
            <thead><tr><th>Volume</th><th>Project</th><th className="num">Size</th><th>Used by</th><th /></tr></thead>
            <Rows>
              {volumes.map((v) => (
                <tr key={v.name}>
                  <td className="mono nowrap" title={v.mountpoint}>{v.name}</td>
                  <td className="faint">{v.project ?? "—"}</td>
                  <td className="num">{v.size != null ? bytes(v.size) : <span className="faint" title="Measuring needs root (sudo)">?</span>}</td>
                  <td>{v.usedBy.length ? v.usedBy.join(", ") : <span className="faint">nothing</span>}</td>
                  <td className="row-actions">
                    {v.mountpoint && <button className="icon-btn" title="Show its files (to look at or download them)" aria-label="Show files" onClick={() => useStore.getState().showFolder(sid, v.mountpoint)}><FolderOpen size={13} /></button>}
                    <button className="icon-btn" title={v.usedBy.length ? `${v.usedBy.join(", ")} uses it` : "Delete this volume and its data"} aria-label="Delete volume" disabled={busy || v.usedBy.length > 0} onClick={() => void removeVolume(v.name, v.size)}><Trash2 size={13} /></button>
                  </td>
                </tr>
              ))}
            </Rows>
          </table>
        </div>
        {st && volumes.length === 0 && <p className="faint" style={{ padding: "0 16px" }}>{st.volumes.length ? "No volumes match." : "No volumes on this server."}</p>}
        <div className="section-head">
          <h4 className="section-title"><Network size={13} /> Networks</h4>
          <span className="spacer" />
          <button className="btn ghost" disabled={busy || unusedNets.length === 0} onClick={async () => {
            if (await confirm({ title: "Remove unused networks?", body: <>Custom networks no container is attached to: <span className="mono">{unusedNets.map((n) => n.name).join(", ")}</span>. Compose creates its own again on the next <span className="mono">up</span>.</>, confirmLabel: "Remove unused networks", danger: true })) void run({ kind: "pruneNetworks" }, "Remove unused networks");
          }}>Remove unused ({unusedNets.length})</button>
        </div>
        <div className="panel-table">
          <table className="table">
            <thead><tr><th>Network</th><th>Driver</th><th>Project</th><th>Containers</th><th /></tr></thead>
            <Rows>
              {networks.map((n) => (
                <tr key={n.id}>
                  <td className="mono nowrap">{n.name}{n.builtin && <span className="faint" style={{ fontFamily: "var(--sans)" }}> · Docker's own</span>}</td>
                  <td className="faint">{n.driver}{n.scope !== "local" ? ` · ${n.scope}` : ""}</td>
                  <td className="faint">{n.project ?? "—"}</td>
                  <td>{n.usedBy.length ? n.usedBy.join(", ") : <span className="faint">none</span>}</td>
                  <td className="row-actions">
                    {!n.builtin && <button className="icon-btn" aria-label="Remove network" title={n.usedBy.length ? `${n.usedBy.join(", ")} is attached` : "Remove this network"} disabled={busy || n.usedBy.length > 0} onClick={async () => {
                      if (await confirm({ title: `Remove network ${n.name}?`, body: "No container is attached to it. Compose recreates its project networks on the next up.", confirmLabel: "Remove network", danger: true })) void run({ kind: "removeNetwork", name: n.name }, `Remove ${n.name}`);
                    }}><Trash2 size={13} /></button>}
                  </td>
                </tr>
              ))}
            </Rows>
          </table>
        </div>
        <p className="footnote">Volumes are never cleaned up in bulk: delete one only when you're sure its data isn't needed.</p>
      </div>
      {pulling && <PullDialog onClose={() => setPulling(false)} onPull={(ref) => { setPulling(false); void run({ kind: "pull", reference: ref }, `Pull ${ref}`); }} />}
    </div>
  );
}

function PullDialog({ onClose, onPull }: { onClose: () => void; onPull: (ref: string) => void }) {
  const [ref, setRef] = useState("");
  const ok = /^[a-z0-9][a-z0-9._\-/:]{0,200}(@sha256:[0-9a-f]{64})?$/.test(ref.trim()) && !/[:/]$/.test(ref.trim());
  return (
    <Modal title="Pull an image" onClose={onClose}
      footer={<><span className="spacer" /><button className="btn" onClick={onClose}>Cancel</button><button className="btn primary" disabled={!ok} onClick={() => onPull(ref.trim())}><Download size={13} /> Pull</button></>}>
      <label className="field">Image
        <input className="input mono" autoFocus placeholder="nginx:1.27 or ghcr.io/owner/app:v2" value={ref} onChange={(e) => setRef(e.target.value)} onKeyDown={(e) => { if (e.key === "Enter" && ok) onPull(ref.trim()); }} />
      </label>
      <p className="faint" style={{ margin: 0, fontSize: 12.5 }}>Without a tag, Docker takes <span className="mono">latest</span>. Private registries need <span className="mono">docker login</span> on the server first.</p>
    </Modal>
  );
}

/** One image can carry several tags; count its bytes once. */
export function uniqueBytes(images: DockerImage[]): number {
  const seen = new Map<string, number>();
  for (const i of images) seen.set(i.id, i.size);
  return [...seen.values()].reduce((a, b) => a + b, 0);
}
export const danglingBytes = (st: DockerStorage) => uniqueBytes(st.images.filter((i) => !i.reference && i.usedBy.length === 0));
export const unusedBytes = (st: DockerStorage) => uniqueBytes(st.images.filter((i) => !st.images.some((j) => j.id === i.id && j.usedBy.length > 0)));
