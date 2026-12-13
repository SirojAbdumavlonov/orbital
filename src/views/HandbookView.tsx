import { Play } from "lucide-react";
import { GUIDES } from "../lib/guides";
import { useTour } from "../lib/tour";
import { isSsh, useStore } from "../store";

/** The Handbook: short guided tours over the real screens. */
export function HandbookView() {
  const sessions = useStore((s) => s.sessions);
  const hasServer = Object.values(sessions).some((s) => !s.lost && isSsh(s));
  const start = useTour((t) => t.start);
  return (
    <div className="view">
      <div className="scroll">
        <div className="settings help">
          <p className="faint" style={{ margin: "0 0 14px" }}>
            Each guide points at the real buttons and explains one step at a time. Use ← → to move, Esc to stop. Clicks still work while a tour is showing, so you can try each step as you read it.
          </p>
          <div className="handbook-grid">
            {GUIDES.map((g) => {
              const blocked = g.needsServer && !hasServer;
              return (
                <section key={g.id} className="guide-card" data-guide={g.id}>
                  <h4>{g.title}</h4>
                  <p>{g.summary}</p>
                  <ol>{g.steps.map((s) => <li key={s.title}>{s.title}</li>)}</ol>
                  <div className="row" style={{ gap: 8, alignItems: "center" }}>
                    <button className="btn primary" disabled={blocked} onClick={() => start(g)}><Play size={13} /> Start the tour</button>
                    {blocked && <span className="faint" style={{ fontSize: 12 }}>Connect to a server first.</span>}
                  </div>
                </section>
              );
            })}
          </div>
        </div>
      </div>
    </div>
  );
}
