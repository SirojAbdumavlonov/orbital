import { ArrowDownToLine, ChevronRight, Cpu, FilePen, LogIn, Package, Power, RefreshCw, Server, TriangleAlert, Wrench } from "lucide-react";
import { useMemo } from "react";
import { Skeleton } from "../components/ui";
import { api } from "../lib/api";
import { useKept } from "../lib/kept";
import { useRemote } from "../lib/remote";
import { mergeTimeline, TimelineItem, TimelineKind } from "../lib/timeline";
import { SessionState, useStore } from "../store";

const RANGES = [1, 6, 24, 168] as const;
const GROUPS: { id: string; label: string; kinds: TimelineKind[] }[] = [
  { id: "all", label: "Everything", kinds: [] },
  { id: "trouble", label: "Trouble", kinds: [] },
  { id: "changes", label: "Changes", kinds: ["change", "package", "file"] },
  { id: "services", label: "Services", kinds: ["service", "failed", "boot", "oom"] },
  { id: "signins", label: "Sign-ins", kinds: ["signin"] },
];
const ICON: Record<TimelineKind, typeof Cpu> = {
  boot: Power, failed: TriangleAlert, service: Server, oom: TriangleAlert, package: Package, signin: LogIn, file: FilePen, change: Wrench, spike: Cpu,
};

export function TimelineView({ s }: { s: SessionState }) {
  const sid = s.info.id;
  const openFile = useStore((x) => x.openFile);
  const [hours, setHours] = useKept<number>(`${sid}:timeline:hours`, 24);
  const [group, setGroup] = useKept(`${sid}:timeline:group`, "all");
  const { data, error, loading, reload } = useRemote(async () => {
    const to = Math.floor(Date.now() / 1000);
    const from = to - hours * 3600;
    const [server, changes, history] = await Promise.all([
      api.serverEvents(sid, hours),
      api.metricEvents(s.profile.id, from, to).catch(() => []),
      api.metricHistory(s.profile.id, from, to, 720).catch(() => [60, []] as [number, never[]]),
    ]);
    return { partial: server.partial, items: mergeTimeline(server.events, changes, history[1], history[0]) };
  }, [sid, hours]);

  const shown = useMemo(() => {
    const g = GROUPS.find((x) => x.id === group);
    return (data?.items ?? []).filter((i) => !g || g.id === "all" || (g.id === "trouble" ? i.bad : g.kinds.includes(i.kind)));
  }, [data, group]);

  const days = useMemo(() => {
    const out: { day: string; items: TimelineItem[] }[] = [];
    for (const i of shown) {
      const day = new Date(i.t * 1000).toLocaleDateString(undefined, { weekday: "long", day: "numeric", month: "long" });
      if (out[out.length - 1]?.day !== day) out.push({ day, items: [] });
      out[out.length - 1].items.push(i);
    }
    return out;
  }, [shown]);

  const trouble = data?.items.filter((i) => i.bad).length ?? 0;

  return (
    <div className="timeline">
      <div className="timeline-bar">
        <div className="segmented">
          {RANGES.map((h) => <button key={h} className={hours === h ? "on" : ""} onClick={() => setHours(h)}>{h === 168 ? "7 days" : `${h} h`}</button>)}
        </div>
        <div className="segmented">
          {GROUPS.map((g) => <button key={g.id} className={group === g.id ? "on" : ""} onClick={() => setGroup(g.id)}>{g.label}{g.id === "trouble" && trouble > 0 ? <span className="seg-count">{trouble}</span> : null}</button>)}
        </div>
        <span className="spacer" />
        <button className="icon-btn" aria-label="Read again" title="Read again" onClick={() => reload()}><RefreshCw size={14} className={loading ? "spin" : ""} /></button>
      </div>
      {error && <div className="alert">{error.message}</div>}
      {data?.partial && <div className="notice">The server's journal needs administrator rights, so service failures and sign-ins are missing.</div>}
      {!data && !error && <Skeleton />}
      {data && shown.length === 0 && <p className="faint timeline-empty"><ArrowDownToLine size={14} /> Nothing recorded in this time.</p>}
      {days.map((d) => (
        <section key={d.day}>
          <h4>{d.day}</h4>
          <ol>
            {d.items.map((i, n) => {
              const Icon = ICON[i.kind];
              const file = i.kind === "file" ? i.detail : null;
              return (
                <li key={`${i.t}:${n}`} className={i.bad ? "bad" : ""}>
                  <time>{new Date(i.t * 1000).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" })}</time>
                  <Icon size={14} />
                  <div>
                    <span>{i.title}</span>
                    {i.detail && !file && <small>{i.detail}</small>}
                  </div>
                  {file && <button className="icon-btn" aria-label="Open the file" title="Open the file" onClick={() => void openFile(sid, file)}><ChevronRight size={14} /></button>}
                </li>
              );
            })}
          </ol>
        </section>
      ))}
    </div>
  );
}
