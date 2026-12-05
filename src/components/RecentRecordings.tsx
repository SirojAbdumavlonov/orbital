import { Video } from "lucide-react";
import { api } from "../lib/api";
import { duration } from "../lib/cast";
import { moveTo } from "../lib/kept";
import { usePanes } from "../lib/panes";
import { useRemote } from "../lib/remote";
import { useStore } from "../store";

const SHOWN = 5;

/** This server's newest terminal recordings, on the Terminal tab before a shell is open. */
export function RecentRecordings({ server }: { server: string }) {
  // Recordings are titled "user@host: folder" (the connection's label).
  const all = useRemote(() => api.recordings(), [server]).data;
  const mine = (all ?? []).filter((r) => r.title.startsWith(`${server}: `)).sort((a, b) => b.started - a.started);
  const open = (name: string | null) => {
    if (name) {
      moveTo("recordings:sel", name);
      usePanes.getState().show("page:recordings");
    }
    useStore.getState().setGlobalView("recordings");
  };
  if (!mine.length) {
    return (
      <section className="term-recordings">
        <button className="btn ghost" style={{ alignSelf: "center" }} onClick={() => open(null)}><Video size={13} /> Terminal recordings</button>
      </section>
    );
  }
  return (
    <section className="term-recordings" aria-label="Terminal recordings">
      <div className="term-recordings-head">
        <Video size={13} />
        <span>Recent recordings</span>
        <button className="btn ghost" onClick={() => open(null)}>All recordings</button>
      </div>
      {mine.slice(0, SHOWN).map((r) => (
        <button key={r.name} className="term-recording" title="Play this recording" onClick={() => open(r.name)}>
          <span className="mono">{r.title.slice(server.length + 2)}</span>
          <span className="faint">{new Date(r.started * 1000).toLocaleString()}</span>
          <span className="mono faint">{duration(r.seconds)}</span>
        </button>
      ))}
    </section>
  );
}
