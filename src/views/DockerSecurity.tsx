import { RefreshCw } from "lucide-react";
import { ReactNode } from "react";
import { Skeleton } from "../components/ui";
import { api } from "../lib/api";
import { useRemote } from "../lib/remote";
import { SessionState } from "../store";

const BADGE = { high: "bad", medium: "warn", low: "" } as const;
const LABEL = { high: "High", medium: "Medium", low: "Low" } as const;

/** What running containers are allowed to do to the server. Read-only. */
export function DockerSecurity({ s, modeSwitch }: { s: SessionState; modeSwitch: ReactNode }) {
  const { data, error, loading, reload } = useRemote(() => api.dockerAudit(s.info.id), [s.info.id]);
  return (
    <div className="view">
      <div className="toolbar view-toolbar">
        {modeSwitch}
        <span className="spacer" />
        {data && <span className="faint">{data.checked} running containers checked</span>}
        <button className="icon-btn" aria-label="Check again" onClick={reload}><RefreshCw size={14} className={loading ? "spin" : ""} /></button>
      </div>
      <div className="scroll">
        {error && <div className="alert" style={{ margin: 16 }}>{error.message}</div>}
        {!data && !error && <Skeleton rows={4} />}
        {data && data.findings.length === 0 && <div className="empty"><div><h3>Nothing risky found</h3><p>No running container has extra power over the server or ports open to the network.</p></div></div>}
        {data && data.findings.length > 0 && (
          <table className="table">
            <thead><tr><th style={{ width: 90 }}>Risk</th><th>Container</th><th>What</th><th>Why it matters</th></tr></thead>
            <tbody>
              {data.findings.map((f, i) => (
                <tr key={i}>
                  <td><span className={`badge ${BADGE[f.level]}`}>{LABEL[f.level]}</span></td>
                  <td className="mono">{f.container}</td>
                  <td>{f.title}</td>
                  <td className="faint">{f.detail}</td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
        {data && <p className="footnote">Read-only. Change these in the compose file or the command that starts the container. Environment variables are not read.</p>}
      </div>
    </div>
  );
}
