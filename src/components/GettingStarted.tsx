import { Check, X } from "lucide-react";
import { useGuide, guideSteps, GuideStep } from "../lib/guide";
import { useWatched } from "../lib/serverWatch";
import { useStoreKeys } from "../store";

/** Home's first-run checklist: add a server, connect, see its health, open a tool. Ticks itself off. */
export function GettingStarted() {
  const g = useGuide();
  const { profiles, sessions, setEditing, connect, setActive, setTab, openTool } = useStoreKeys("profiles", "sessions", "setEditing", "connect", "setActive", "setTab", "openTool");
  const watched = useWatched((w) => Object.keys(w.byProfile).length > 0);
  if (!g.ready || g.hidden) return null;
  const steps = guideSteps(g, profiles.length, watched);
  const done = steps.filter((s) => s.done).length;
  const current = steps.find((s) => !s.done);
  const live = Object.values(sessions).find((s) => !s.lost);

  const go = (s: GuideStep) => {
    if (s.id === "add") return setEditing("new");
    if (s.id === "connect") {
      const p = profiles.find((x) => (x.protocol ?? "sftp") === "sftp") ?? profiles[0];
      return p && void connect(p.id);
    }
    if (live) {
      setActive(live.info.id);
      if (s.id === "health") setTab(live.info.id, "monitor");
      else if (s.id === "alerts") openTool(live.info.id, "alerts");
      else requestAnimationFrame(() => [...document.querySelectorAll<HTMLElement>(".tab-add")].find((b) => b.offsetParent)?.click());
    }
  };
  const label = { add: "Add a server", connect: "Connect", health: "Open Monitor", tool: "Open the + menu", alerts: "Set up alerts" };

  return (
    <section className="guide" aria-label="Getting started">
      <div className="guide-head">
        <b>{current ? "Getting started" : "You're all set"}</b>
        <span className="faint">{done} of {steps.length}</span>
        <span className="spacer" />
        <button className="icon-btn" aria-label="Hide the guide" title="Hide the guide" onClick={() => g.set({ hidden: true })}><X size={14} /></button>
      </div>
      <div className="guide-bar" role="progressbar" aria-valuemin={0} aria-valuemax={steps.length} aria-valuenow={done}><span style={{ transform: `scaleX(${done / steps.length})` }} /></div>
      {current ? (
        <ol className="guide-steps">
          {steps.map((s) => (
            <li key={s.id} className={s.done ? "done" : s.id === current.id ? "now" : ""}>
              <span className="guide-dot">{s.done && <Check size={12} />}</span>
              <div><b>{s.title}</b>{s.id === current.id && <p>{s.hint}</p>}</div>
              {s.id === current.id && (s.id === "add" || s.id === "connect" || live) && <button className="btn primary" onClick={() => go(s)}>{label[s.id]}</button>}
            </li>
          ))}
        </ol>
      ) : (
        <p className="faint" style={{ margin: "8px 0 0" }}>Press ⌘K (Ctrl+K) any time to find a server, tool or file, and ⌘/ (Ctrl+/) for every shortcut.</p>
      )}
    </section>
  );
}
