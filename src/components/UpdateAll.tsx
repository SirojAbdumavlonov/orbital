import { AlertTriangle, CheckCircle2, CircleArrowUp, Loader2, Square } from "lucide-react";
import { useState } from "react";
import { api, asApiError } from "../lib/api";
import { runJob } from "../lib/jobs";
import { updateOutcome } from "../lib/safeUpdate";
import { App, appKey, AppResult, clearUpdateAll, startUpdateAll, stopUpdateAll, useUpdateAll } from "../lib/updateAll";
import { useStore } from "../store";
import { Modal } from "./ui";

function Now({ r }: { r: AppResult }) {
  switch (r.state) {
    case "waiting": return <span className="faint">Waiting</span>;
    case "looking": return <span><Loader2 size={13} className="spin" /> Downloading and reading what changed</span>;
    case "updating": return <span><Loader2 size={13} className="spin" /> Updating and watching it</span>;
    case "done": return <span className="good"><CheckCircle2 size={13} /> Updated and healthy</span>;
    case "same": return <span className="faint">It already runs the newest image</span>;
    case "left": return <span><AlertTriangle size={13} /> Left for you</span>;
    default: return <span className="bad"><AlertTriangle size={13} /> Not updated</span>;
  }
}

/** Docker → Update all: safe updates of the chosen Compose apps, one after another. */
export function UpdateAll({ sid, apps, onOne, onDone, onClose }: { sid: string; apps: App[]; onOne(a: App): void; onDone(): void; onClose(): void }) {
  const run = useUpdateAll((s) => s.runs[sid]);
  const [off, setOff] = useState<string[]>([]);
  const chosen = apps.filter((a) => !off.includes(appKey(a)));

  async function start() {
    const job = (a: App, title: string) => ({ key: `update:${sid}:${a.project}`, title, sid, quietHere: true });
    const results = await startUpdateAll(sid, chosen, {
      look: (a) => api.safeUpdateLook(sid, a.project, a.service),
      download: (a) => runJob((p) => api.safeUpdateDownload(sid, a.project, a.service, p), { ...job(a, `Downloading ${a.image}`), done: () => "Downloaded" }),
      notes: (l) => api.updateNotes(l.image, l.now, l.next!),
      update: (a) => runJob((p) => api.safeUpdate(sid, a.project, a.service, [], p), { ...job(a, `Updating ${a.service}`), done: (u) => updateOutcome(u, "forward") }),
      say: (e) => asApiError(e).message,
    });
    if (!results.length) return;
    const n = (s: AppResult["state"]) => results.filter((r) => r.state === s).length;
    useStore.getState().toast({ kind: n("failed") ? "error" : n("left") ? "info" : "success", title: `Updated ${n("done")} of ${results.length} apps`, body: n("failed") || n("left") ? "Open Update all to see the others." : undefined });
    onDone();
  }

  return (
    <Modal
      wide
      title="Update all"
      subtitle="One app after another. Each one's data is copied first, and the old version comes back if the new one doesn't work."
      onClose={onClose}
      footer={run ? (
        run.running
          ? <><button className="btn left" disabled={run.stop} onClick={() => stopUpdateAll(sid)}><Square size={12} /> {run.stop ? "Stopping after this app" : "Stop after this app"}</button><button className="btn" onClick={onClose}>Continue in the background</button></>
          : <><button className="btn" onClick={() => clearUpdateAll(sid)}>Start over</button><button className="btn primary" onClick={() => { clearUpdateAll(sid); onClose(); }}>Done</button></>
      ) : (
        <><button className="btn" onClick={onClose}>Cancel</button><button className="btn primary" disabled={!chosen.length} onClick={() => void start()}><CircleArrowUp size={13} /> Update {chosen.length}</button></>
      )}
    >
      <div className="upd">
        {!run && <p className="faint">An update with a new major version, possible breaking changes, or data that can't be copied is left for you to look at. Each app is offline while its data is copied.</p>}
        <div className="upd-all">
          {run ? run.results.map((r) => (
            <div key={appKey(r.app)} className="upd-app">
              <div>
                <b className="mono" translate="no">{r.app.service}</b>
                <small className="faint mono" translate="no">{r.app.project}{r.to ? ` · ${r.from ?? "?"} → ${r.to}` : ""}</small>
                {r.note && <small>{r.note}</small>}
              </div>
              <Now r={r} />
              {(r.state === "left" || r.state === "failed") && !run.running && <button className="btn" onClick={() => onOne(r.app)}>Look at it…</button>}
            </div>
          )) : apps.map((a) => (
            <label key={appKey(a)} className="upd-app">
              <input type="checkbox" checked={!off.includes(appKey(a))} onChange={(e) => setOff(e.target.checked ? off.filter((x) => x !== appKey(a)) : [...off, appKey(a)])} />
              <div><b className="mono" translate="no">{a.service}</b><small className="faint mono" translate="no">{a.project} · {a.image}</small></div>
            </label>
          ))}
          {!run && !apps.length && <p className="faint">No Compose app has a newer image.</p>}
        </div>
      </div>
    </Modal>
  );
}
