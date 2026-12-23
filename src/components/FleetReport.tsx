import { lastMetrics } from "../lib/liveMetrics";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import { Copy, Download, FileText } from "lucide-react";
import { useEffect, useState } from "react";
import { api, asApiError, SystemInfo } from "../lib/api";
import { COLUMNS, FleetRow, fleetRow, toCsv, toMarkdown } from "../lib/fleetReport";
import { SessionState, useStoreKeys } from "../store";
import { Modal, Skeleton } from "./ui";

/** Every saved server in one table (OS, size, disk, updates, restart needed), to save as CSV or Markdown. */
export function FleetReportDialog({ onClose }: { onClose: () => void }) {
  const { profiles, sessions, toast } = useStoreKeys("profiles", "sessions", "toast");
  const [rows, setRows] = useState<FleetRow[] | null>(null);
  // Servers left out of the report (by name + address), remembered between openings.
  const [left, setLeft] = useState<Set<string>>(() => {
    try { return new Set<string>(JSON.parse(localStorage.getItem("orbital.fleetReport.left") ?? "[]")); } catch { return new Set(); }
  });
  const keyOf = (r: FleetRow) => r.name + r.address;
  const chosen = rows ? rows.filter((r) => !left.has(keyOf(r))) : [];
  function setLeftSaved(next: Set<string>) {
    setLeft(next);
    try { localStorage.setItem("orbital.fleetReport.left", JSON.stringify([...next])); } catch { /* private mode */ }
  }
  function toggle(r: FleetRow) {
    const next = new Set(left);
    if (next.has(keyOf(r))) next.delete(keyOf(r)); else next.add(keyOf(r));
    setLeftSaved(next);
  }

  useEffect(() => {
    const live: Record<string, SessionState> = {};
    for (const x of Object.values(sessions)) if (!x.lost) live[x.profile.id] = x;
    void Promise.all(
      profiles.map(async (p) => {
        const s = live[p.id];
        let info: SystemInfo | null = null;
        if (s && (p.protocol ?? "sftp") === "sftp") info = await api.systemInfo(s.info.id).catch(() => null);
        return fleetRow({ name: p.name, address: `${p.username}@${p.host}${p.port !== 22 ? `:${p.port}` : ""}`, group: p.groupName ?? "", info, metrics: lastMetrics(s?.info.id) ?? null });
      }),
    ).then((r) => setRows(r.sort((a, b) => Number(b.connected) - Number(a.connected) || a.name.localeCompare(b.name))));
  }, []);

  const stamp = new Date().toISOString().slice(0, 10);
  async function saveAs(kind: "csv" | "md") {
    if (!rows || !chosen.length) return;
    const path = await saveDialog({ defaultPath: `servers-${stamp}.${kind}`, title: "Save the report" });
    if (!path) return;
    try {
      await api.saveText(path, kind === "csv" ? toCsv(chosen) : toMarkdown(chosen, new Date()));
      toast({ kind: "success", title: "Report saved", body: path });
    } catch (e) {
      toast({ kind: "error", title: "Couldn't save the report", body: asApiError(e).message });
    }
  }

  const shown = COLUMNS.filter(([k]) => !["address", "kernel", "addresses", "group"].includes(k));
  return (
    <Modal wide title="Server report" subtitle="Tick the servers to include. Numbers come from the connected ones, as they are right now." onClose={onClose}
      footer={<>
        <span className="faint">{rows ? `${chosen.length} of ${rows.length} selected · ${chosen.filter((r) => r.connected).length} connected` : ""}</span>
        <span className="spacer" />
        <button className="btn" disabled={!chosen.length} onClick={() => { if (chosen.length) { void navigator.clipboard?.writeText(toMarkdown(chosen, new Date())).catch(() => {}); toast({ kind: "success", title: "Copied as a Markdown table" }); } }}><Copy size={13} /> Copy as Markdown</button>
        <button className="btn" disabled={!chosen.length} onClick={() => void saveAs("md")}><FileText size={13} /> Save Markdown</button>
        <button className="btn primary" disabled={!chosen.length} onClick={() => void saveAs("csv")}><Download size={13} /> Save CSV</button>
      </>}>
      {!rows ? <Skeleton rows={6} /> : (
        <div className="panel-table fleet-table">
          <table className="table">
            <thead><tr><th style={{ width: 28 }}><input type="checkbox" aria-label="Select all servers" checked={chosen.length === rows.length} ref={(el) => { if (el) el.indeterminate = chosen.length > 0 && chosen.length < rows.length; }} onChange={() => setLeftSaved(chosen.length === rows.length ? new Set(rows.map(keyOf)) : new Set())} /></th>{shown.map(([k, h]) => <th key={k} className={typeof rows[0]?.[k] === "number" ? "num" : ""}>{h}</th>)}</tr></thead>
            <tbody>
              {rows.map((r) => (
                <tr key={keyOf(r)} className={`${r.connected ? "" : "faint"} ${left.has(keyOf(r)) ? "faint" : ""}`}>
                  <td><input type="checkbox" aria-label={`Include ${r.name}`} checked={!left.has(keyOf(r))} onChange={() => toggle(r)} /></td>
                  {shown.map(([k]) => {
                    const v = r[k];
                    const warn = (k === "diskPct" && (v as number) >= 90) || (k === "securityUpdates" && (v as number) > 0) || (k === "rebootRequired" && v === true);
                    const text = v == null ? "—" : typeof v === "boolean" ? (v ? "yes" : "no") : String(v);
                    return <td key={k} className={`${typeof v === "number" ? "num" : ""} ${k === "name" || k === "os" ? "nowrap" : ""}`}>{warn ? <span className="warn-text">{text}</span> : text}</td>;
                  })}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
      <p className="faint" style={{ margin: 0, fontSize: 12 }}>The files also hold each server's SSH address, kernel and IP addresses. Nothing is sent anywhere; you choose where to save.</p>
    </Modal>
  );
}
