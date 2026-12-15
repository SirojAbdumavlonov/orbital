import { AlertTriangle, ChevronRight } from "lucide-react";
import { reasonTarget, useSessionHealth } from "../lib/health";
import { useStore } from "../store";

const SHOWN = 3;

/** What needs attention on this server, under its tabs; each item opens where it is looked into. */
export function AttentionBar({ sid }: { sid: string }) {
  const h = useSessionHealth(sid);
  if (h.level !== "warn" && h.level !== "bad") return null;
  const open = (reason: string) => {
    const to = reasonTarget(reason);
    const st = useStore.getState();
    if ("tool" in to) st.openTool(sid, to.tool);
    else st.setTab(sid, to.tab);
  };
  const more = h.reasons.length - SHOWN;
  return (
    <div className={`attention ${h.level}`} role="status">
      <AlertTriangle size={16} />
      <b>{h.reasons.length === 1 ? "1 thing needs attention" : `${h.reasons.length} things need attention`}</b>
      <div className="attention-list">
        {h.reasons.slice(0, SHOWN).map((r) => <button key={r} className="attention-item" onClick={() => open(r)} title={r}><span>{r}</span></button>)}
        {more > 0 && <span className="faint">+{more}</span>}
      </div>
      <button className="btn" onClick={() => useStore.getState().openTool(sid, "checkup")}>Review<ChevronRight size={13} /></button>
    </div>
  );
}
