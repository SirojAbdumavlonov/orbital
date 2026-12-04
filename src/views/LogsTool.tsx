import { useKept } from "../lib/kept";
import { SessionState } from "../store";
import { LogSearchView } from "./LogSearchView";
import { LogsView } from "./LogsView";

/** Logs: follow one live, or search the journal and /var/log. */
export function LogsTool({ s }: { s: SessionState }) {
  const [mode, setMode] = useKept<"follow" | "search">(`${s.info.id}:logs:mode`, "follow");
  return (
    <div className="logs-tool">
      <div className="logs-mode">
        <div className="segmented">
          <button className={mode === "follow" ? "on" : ""} onClick={() => setMode("follow")}>Follow a log</button>
          <button className={mode === "search" ? "on" : ""} onClick={() => setMode("search")}>Search logs</button>
        </div>
        <span className="faint">A service's own log is also in the Services tab: pick the service.</span>
      </div>
      {mode === "follow" ? <LogsView s={s} /> : <LogSearchView s={s} />}
    </div>
  );
}
