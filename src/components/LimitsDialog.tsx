import { Gauge } from "lucide-react";
import { useEffect, useState } from "react";
import { api, asApiError, LimitsState, ServiceLimits } from "../lib/api";
import { withSafetyOverride } from "../lib/remote";
import { SessionState, useStore } from "../store";
import { Modal, Skeleton } from "./ui";

/** The form's text fields, empty meaning "no limit". */
export interface LimitsDraft { restart: string; restartSec: string; memoryMax: string; cpuQuota: string; tasksMax: string; nofile: string; nice: string }

export const emptyDraft: LimitsDraft = { restart: "", restartSec: "", memoryMax: "", cpuQuota: "", tasksMax: "", nofile: "", nice: "" };

export function toDraft(l: ServiceLimits): LimitsDraft {
  const t = (v: string | number | null | undefined) => (v == null ? "" : String(v));
  return { restart: t(l.restart), restartSec: t(l.restartSec), memoryMax: t(l.memoryMax), cpuQuota: t(l.cpuQuota), tasksMax: t(l.tasksMax), nofile: t(l.nofile), nice: t(l.nice) };
}

/** The draft as limits, or the first field that's wrong. */
export function fromDraft(d: LimitsDraft): { limits: ServiceLimits } | { error: string } {
  const num = (v: string) => (v.trim() === "" ? null : Number(v.trim()));
  const mem = d.memoryMax.trim().toUpperCase();
  if (mem && !/^([1-9][0-9]{0,6}[MGT]|[1-9][0-9]?%)$/.test(mem)) return { error: "Memory is a size like 512M or 2G, or a share like 40%." };
  if (/^\d+M$/.test(mem) && Number(mem.slice(0, -1)) < 16) return { error: "A memory cap under 16M would kill almost any program at start." };
  let cpu = d.cpuQuota.trim();
  if (/^\d+$/.test(cpu)) cpu += "%";
  if (cpu && !/^[1-9][0-9]{0,4}%$/.test(cpu)) return { error: "CPU is a percentage of one core: 50% is half a core, 200% two cores." };
  const ints: [keyof LimitsDraft, number, number, string][] = [
    ["restartSec", 0, 3600, "Wait between 0 and 3600 seconds between restarts."],
    ["tasksMax", 8, 1_000_000, "Allow at least 8 tasks."],
    ["nofile", 64, 1_048_576, "Open files go from 64 to 1048576."],
    ["nice", -20, 19, "Priority goes from -20 (first) to 19 (last)."],
  ];
  for (const [k, lo, hi, msg] of ints) {
    const n = num(d[k]);
    if (n != null && (!Number.isInteger(n) || n < lo || n > hi)) return { error: msg };
  }
  return {
    limits: {
      restart: d.restart || null,
      restartSec: num(d.restartSec),
      memoryMax: mem || null,
      cpuQuota: cpu || null,
      tasksMax: num(d.tasksMax),
      nofile: num(d.nofile),
      nice: num(d.nice),
    },
  };
}

const isEmpty = (l: ServiceLimits) => Object.values(l).every((v) => v == null || v === "");

/** systemd's value for display: "infinity" → "none", microseconds → seconds. */
export function shownValue(key: string, v: string): string {
  if (v === "infinity" || v === "" || v === "18446744073709551615") return "none";
  if (key === "MemoryMax" && /^\d+$/.test(v)) {
    const n = Number(v);
    return n >= 1 << 30 ? `${(n / (1 << 30)).toFixed(1).replace(/\.0$/, "")}G` : `${Math.round(n / (1 << 20))}M`;
  }
  if (key === "CPUQuotaPerSecUSec") {
    const m = /^([\d.]+)(ms|s)$/.exec(v);
    if (m) return `${Math.round(Number(m[1]) * (m[2] === "s" ? 100 : 0.1))}%`;
  }
  return v;
}

const NAMES: Record<string, string> = { Restart: "Restart", RestartUSec: "Wait", MemoryMax: "Memory", CPUQuotaPerSecUSec: "CPU", TasksMax: "Tasks", LimitNOFILE: "Open files", Nice: "Priority" };

/**
 * Limits for one service: restart it when it fails, cap its memory and CPU,
 * and the like, as one drop-in file Orbital owns. The unit file isn't touched.
 */
export function LimitsDialog({ s, unit, onClose }: { s: SessionState; unit: string; onClose: () => void }) {
  const sid = s.info.id;
  const toast = useStore((x) => x.toast);
  const [st, setSt] = useState<LimitsState | null>(null);
  const [d, setD] = useState<LimitsDraft>(emptyDraft);
  const [restartNow, setRestartNow] = useState(true);
  const [busy, setBusy] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);

  useEffect(() => {
    api.serviceLimits(sid, unit).then((r) => { setSt(r); setD(toDraft(r.ours)); }).catch((e) => setLoadError(asApiError(e).message));
  }, [sid, unit]);

  const parsed = fromDraft(d);
  const error = "error" in parsed ? parsed.error : null;
  const set = (k: keyof LimitsDraft) => (e: { target: { value: string } }) => setD({ ...d, [k]: e.target.value });

  async function save(limits: ServiceLimits) {
    setBusy(true);
    try {
      const r = await withSafetyOverride((force) => api.setServiceLimits(sid, unit, limits, restartNow && !!st?.active, force), `limits for ${unit}`);
      if (r) {
        setSt(r);
        toast({ kind: "success", title: isEmpty(limits) ? `Limits removed from ${unit}` : `Limits set for ${unit}`, body: st?.active && !restartNow ? "They apply from the next restart." : undefined });
        onClose();
      }
    } catch (e) {
      toast({ kind: "error", title: "The limits weren't changed", body: asApiError(e).message });
    } finally {
      setBusy(false);
    }
  }

  const has = st && !isEmpty(st.ours);
  return (
    <Modal title={`Limits for ${unit}`} subtitle={<span className="mono">{s.profile.name}</span>} onClose={onClose}
      footer={<>
        {has && <button className="btn danger" disabled={busy} onClick={() => void save({})}>Remove all</button>}
        <span className="spacer" />
        <button className="btn" onClick={onClose}>Cancel</button>
        <button className="btn primary" disabled={busy || !st || !!error} onClick={() => "limits" in parsed && void save(parsed.limits)}><Gauge size={13} /> Save</button>
      </>}>
      {loadError && <div className="alert">{loadError}</div>}
      {!st && !loadError && <Skeleton rows={4} />}
      {st && <>
        <div className="limits-grid">
          <label className="field"><span>Restart</span>
            <select className="input" value={d.restart} onChange={set("restart")}>
              <option value="">As the unit says</option>
              <option value="on-failure">When it fails</option>
              <option value="always">Always, even after a clean exit</option>
              <option value="on-abnormal">When it crashes or hangs</option>
              <option value="no">Never</option>
            </select>
          </label>
          <label className="field"><span>Wait before restarting (seconds)</span><input className="input mono" inputMode="numeric" placeholder="5" value={d.restartSec} onChange={set("restartSec")} /></label>
          <label className="field"><span>Memory at most</span><input className="input mono" placeholder="512M, 2G or 40%" value={d.memoryMax} onChange={set("memoryMax")} /><small>Above this the kernel stops it (and Restart starts it again).</small></label>
          <label className="field"><span>CPU at most</span><input className="input mono" placeholder="50% = half a core" value={d.cpuQuota} onChange={set("cpuQuota")} /><small>It slows down instead of being stopped.</small></label>
          <label className="field"><span>Processes and threads at most</span><input className="input mono" inputMode="numeric" placeholder="512" value={d.tasksMax} onChange={set("tasksMax")} /></label>
          <label className="field"><span>Open files at most</span><input className="input mono" inputMode="numeric" placeholder="65536" value={d.nofile} onChange={set("nofile")} /><small>Raise it for busy web and database servers.</small></label>
          <label className="field"><span>Priority (nice)</span><input className="input mono" inputMode="numeric" placeholder="0; 10 = yield to others" value={d.nice} onChange={set("nice")} /></label>
        </div>
        {error && <p className="bad-text" style={{ margin: 0 }}>{error}</p>}
        <p className="limits-now">
          In effect now: {st.effective.filter(([k]) => NAMES[k]).map(([k, v]) => `${NAMES[k]} ${shownValue(k, v)}`).join(" · ")}
        </p>
        {st.otherDropins.length > 0 && <p className="limits-now">Other settings files for this service, which Orbital's file (90-…) overrides where they set the same thing: <span className="mono">{st.otherDropins.join(", ")}</span></p>}
        {st.active && <label className="check"><input type="checkbox" checked={restartNow} onChange={(e) => setRestartNow(e.target.checked)} /> Restart {unit} now so the limits apply (otherwise from its next restart)</label>}
        <p className="limits-now">Saved in <span className="mono">/etc/systemd/system/{unit}.d/90-orbital-limits.conf</span>; the unit file itself isn't changed.</p>
      </>}
    </Modal>
  );
}
