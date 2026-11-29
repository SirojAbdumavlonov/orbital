import { Gauge } from "lucide-react";
import { useEffect, useState } from "react";
import { api, asApiError, ContainerLimits, ContainerLimitsState } from "../lib/api";
import { SessionState, useStore } from "../store";
import { Modal, Skeleton } from "./ui";

export interface ContainerDraft { memory: string; cpus: string; restart: string; retries: string }

/** "512", "512M", "1.5G", "2g" → MiB; "" → no limit; anything else → undefined (wrong). */
export function parseMemory(v: string): number | null | undefined {
  const t = v.trim().toUpperCase().replace(/I?B$/, "");
  if (!t) return null;
  const m = /^(\d+(?:\.\d+)?)\s*([MG])?$/.exec(t);
  if (!m) return undefined;
  const mb = Math.round(Number(m[1]) * (m[2] === "G" ? 1024 : 1));
  return mb >= 6 && mb <= 4_194_304 ? mb : undefined;
}

export function toContainerDraft(l: ContainerLimits): ContainerDraft {
  const mem = l.memoryMb == null ? "" : l.memoryMb % 1024 === 0 ? `${l.memoryMb / 1024}G` : `${l.memoryMb}M`;
  return { memory: mem, cpus: l.cpus == null ? "" : String(l.cpus), restart: l.restart ?? "no", retries: l.maxRetries ? String(l.maxRetries) : "" };
}

/** Docker can change a memory/CPU limit but never remove one from an existing container. */
export function removalProblem(current: ContainerLimits, wanted: ContainerLimits): string | null {
  const mem = current.memoryMb != null && wanted.memoryMb == null;
  const cpu = current.cpus != null && wanted.cpus == null;
  if (!mem && !cpu) return null;
  return `Docker can't remove ${mem && cpu ? "the memory and CPU limits" : mem ? "the memory limit" : "the CPU limit"} from an existing container, only change it: set a higher value, or recreate the container without it.`;
}

export function fromContainerDraft(d: ContainerDraft): { limits: ContainerLimits } | { error: string } {
  const memoryMb = parseMemory(d.memory);
  if (memoryMb === undefined) return { error: "Memory is a size like 512M or 2G (at least 6M)." };
  const c = d.cpus.trim();
  const cpus = c === "" ? null : Number(c);
  if (cpus != null && (!Number.isFinite(cpus) || cpus < 0.01 || cpus > 1024)) return { error: "CPUs is a number like 0.5 (half a core) or 2." };
  const r = d.retries.trim();
  const maxRetries = r === "" ? null : Number(r);
  if (maxRetries != null && (!Number.isInteger(maxRetries) || maxRetries < 0 || maxRetries > 1000)) return { error: "Tries go from 0 (keep trying) to 1000." };
  return { limits: { memoryMb, cpus, restart: d.restart, maxRetries: d.restart === "on-failure" ? maxRetries : null } };
}

/** A container's memory and CPU caps and restart policy, changed live with docker update. */
export function ContainerLimitsDialog({ s, id, name, onClose }: { s: SessionState; id: string; name: string; onClose: () => void }) {
  const sid = s.info.id;
  const toast = useStore((x) => x.toast);
  const [st, setSt] = useState<ContainerLimitsState | null>(null);
  const [d, setD] = useState<ContainerDraft>({ memory: "", cpus: "", restart: "no", retries: "" });
  const [busy, setBusy] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  useEffect(() => {
    api.containerLimits(sid, id).then((r) => { setSt(r); setD(toContainerDraft(r.limits)); }).catch((e) => setLoadError(asApiError(e).message));
  }, [sid, id]);
  const parsed = fromContainerDraft(d);
  const error = "error" in parsed ? parsed.error : st ? removalProblem(st.limits, parsed.limits) : null;
  const set = (k: keyof ContainerDraft) => (e: { target: { value: string } }) => setD({ ...d, [k]: e.target.value });

  async function save() {
    if (!("limits" in parsed)) return;
    setBusy(true);
    try {
      await api.setContainerLimits(sid, id, parsed.limits);
      toast({ kind: "success", title: `Limits changed for ${name}`, body: "In effect now; the container kept running." });
      onClose();
    } catch (e) {
      toast({ kind: "error", title: "The limits weren't changed", body: asApiError(e).message });
    } finally {
      setBusy(false);
    }
  }

  return (
    <Modal title={`Limits for ${name}`} subtitle={<span className="mono">{s.profile.name}</span>} onClose={onClose}
      footer={<>
        <span className="spacer" />
        <button className="btn" onClick={onClose}>Cancel</button>
        <button className="btn primary" disabled={busy || !st || !!error} onClick={() => void save()}><Gauge size={13} /> Save</button>
      </>}>
      {loadError && <div className="alert">{loadError}</div>}
      {!st && !loadError && <Skeleton rows={3} />}
      {st && <>
        <div className="limits-grid">
          <label className="field"><span>Memory at most</span><input className="input mono" placeholder="no limit (e.g. 512M, 2G)" value={d.memory} onChange={set("memory")} autoFocus /><small>Above this the container is stopped by the kernel.</small></label>
          <label className="field"><span>CPUs at most</span><input className="input mono" inputMode="decimal" placeholder="no limit (e.g. 0.5, 2)" value={d.cpus} onChange={set("cpus")} /><small>It slows down instead of being stopped.</small></label>
          <label className="field"><span>Start it again</span>
            <select className="input" value={d.restart} onChange={set("restart")}>
              <option value="no">Never</option>
              <option value="on-failure">When it fails</option>
              <option value="unless-stopped">Always, unless I stopped it</option>
              <option value="always">Always, even after I stopped it (at boot)</option>
            </select>
            <small>"Unless I stopped it" also starts it when the server boots.</small>
          </label>
          {d.restart === "on-failure" && <label className="field"><span>Give up after (tries)</span><input className="input mono" inputMode="numeric" placeholder="0 = keep trying" value={d.retries} onChange={set("retries")} /></label>}
        </div>
        {error && <p className="bad-text" style={{ margin: 0 }}>{error}</p>}
        {st.composeProject && <p className="note" style={{ margin: 0 }}>This container belongs to the Compose project <b>{st.composeProject}</b>: the next <span className="mono">docker compose up</span> puts back what its compose file says. To keep these, add them there too (<span className="mono">mem_limit</span>, <span className="mono">cpus</span>, <span className="mono">restart</span>).</p>}
        <p className="limits-now">Changed with <span className="mono">docker update</span>: no restart, the container keeps running.</p>
      </>}
    </Modal>
  );
}
