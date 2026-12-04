import { RefreshCw } from "lucide-react";
import { ReactNode } from "react";
import { api } from "../lib/api";
import { useRemote } from "../lib/remote";
import { SessionState } from "../store";
import { Skeleton } from "./ui";

/** Network → Interfaces: addresses, routes and DNS servers. Read-only. */
export function Interfaces({ s, modeSwitch }: { s: SessionState; modeSwitch: ReactNode }) {
  const { data, error, loading, reload } = useRemote(() => api.netInfo(s.info.id), [s.info.id]);
  return (
    <div className="view">
      <div className="toolbar view-toolbar">
        {modeSwitch}
        <span className="spacer" />
        <button className="icon-btn" aria-label="Refresh" onClick={reload}><RefreshCw size={14} className={loading ? "spin" : ""} /></button>
      </div>
      <div className="scroll">
        {error && <div className="alert" style={{ margin: 16 }}>{error.message}</div>}
        {!data && !error && <Skeleton rows={4} />}
        {data && (
          <>
            <table className="table">
              <thead><tr><th>Interface</th><th>State</th><th>Addresses</th><th>MAC</th><th className="num">MTU</th></tr></thead>
              <tbody>
                {data.interfaces.map((i) => (
                  <tr key={i.name}>
                    <td className="mono">{i.name}</td>
                    <td><span className={`badge ${i.up ? "ok" : ""}`}>{i.up ? "up" : "down"}</span></td>
                    <td className="mono">{i.addresses.map((a) => <div key={a}>{a}</div>)}</td>
                    <td className="mono faint">{i.mac || "—"}</td>
                    <td className="num faint">{i.mtu || "—"}</td>
                  </tr>
                ))}
              </tbody>
            </table>
            <div className="section-title">Routes</div>
            <table className="table">
              <thead><tr><th>To</th><th>Via</th><th>Interface</th></tr></thead>
              <tbody>{data.routes.map((r, n) => <tr key={n}><td className="mono">{r.to}</td><td className="mono">{r.via || "—"}</td><td className="mono faint">{r.interface}</td></tr>)}</tbody>
            </table>
            <div className="section-title">DNS servers</div>
            <p className="mono" style={{ padding: "0 16px" }}>{data.dns.join(", ") || "—"}</p>
          </>
        )}
      </div>
    </div>
  );
}
