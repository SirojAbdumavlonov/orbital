import { Plus, RefreshCw, Trash2 } from "lucide-react";
import { useState } from "react";
import { confirm, Modal, Skeleton } from "../components/ui";
import { api, asApiError, SudoLine, SudoReport } from "../lib/api";
import { useRemote, withSafetyOverride } from "../lib/remote";
import { SessionState, useStore } from "../store";

/** Sudo rules: who may run what as root. Orbital adds and removes only its own rule files, checked by visudo. */
export function SudoView({ s }: { s: SessionState }) {
  const sid = s.info.id;
  const { data, error, loading, reload } = useRemote(() => api.sudoRules(sid), [sid]);
  const [adding, setAdding] = useState(false);
  const toast = useStore((x) => x.toast);

  async function remove(r: SudoLine) {
    if (!(await confirm({ title: `Remove the rule for ${r.who}?`, body: "Orbital's rule file is deleted. Rules written by others stay.", confirmLabel: "Remove rule", danger: true }))) return;
    try {
      if (await withSafetyOverride((force) => api.removeSudoRule(sid, r.file, force), "removing this rule")) {
        toast({ kind: "success", title: "Sudo rule removed" });
        reload();
      }
    } catch (e) {
      toast({ kind: "error", title: "Couldn't remove the rule", body: asApiError(e).message });
    }
  }

  return (
    <div className="view">
      <div className="toolbar view-toolbar">
        <span className="faint" style={{ fontSize: 12.5 }}>Who may run what as root on {s.profile.name}.</span>
        <span className="spacer" />
        <button className="btn primary" disabled={!data?.readable} onClick={() => setAdding(true)}><Plus size={13} /> Add a rule</button>
        <button className="icon-btn" aria-label="Refresh" onClick={reload}><RefreshCw size={14} className={loading ? "spin" : ""} /></button>
      </div>
      <div className="scroll">
        {error && <div className="alert" style={{ margin: 16 }}>{error.message}</div>}
        {!data && !error && <Skeleton rows={5} />}
        {data && !data.readable && <div className="empty"><div><h3>Reading sudo rules needs root</h3><p>Turn on sudo in this server's settings, then reconnect.</p></div></div>}
        {data?.readable && (
          <>
            <table className="table">
              <thead><tr><th>Who</th><th>Rule</th><th>Defined in</th><th /></tr></thead>
              <tbody>
                {data.rules.map((r, i) => (
                  <tr key={i}>
                    <td className="mono">{r.who}{r.noPassword && <span className="badge warn" style={{ marginLeft: 8 }}>no password</span>}</td>
                    <td className="mono muted">{r.text}</td>
                    <td className="mono faint">{r.file}</td>
                    <td style={{ textAlign: "right" }}>{r.ours && <button className="icon-btn" aria-label={`Remove the rule for ${r.who}`} title="Remove this rule" onClick={() => void remove(r)}><Trash2 size={14} /></button>}</td>
                  </tr>
                ))}
              </tbody>
            </table>
            {data.rules.length === 0 && <p className="faint" style={{ padding: "0 16px" }}>No rules found.</p>}
            <p className="footnote">Only rules Orbital added can be removed here; the others are edited in their file with <span className="mono">visudo</span>. When several rules match, the last one sudo reads wins.</p>
          </>
        )}
      </div>
      {adding && data && <RuleDialog sid={sid} report={data} onClose={() => setAdding(false)} onSaved={() => { setAdding(false); reload(); }} />}
    </div>
  );
}

function RuleDialog({ sid, report, onClose, onSaved }: { sid: string; report: SudoReport; onClose: () => void; onSaved: () => void }) {
  const [who, setWho] = useState("");
  const [noPassword, setNoPassword] = useState(false);
  const [all, setAll] = useState(false);
  const [commands, setCommands] = useState("");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const list = commands.split("\n").map((c) => c.trim()).filter(Boolean);

  async function save() {
    setBusy(true);
    setProblem(null);
    try {
      const done = await withSafetyOverride((force) => api.setSudoRule(sid, { who: who.trim(), noPassword, commands: all ? [] : list }, force), "adding this rule");
      if (done) onSaved();
    } catch (e) {
      setProblem(asApiError(e).message.replace(/^Invalid input: /, ""));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Modal title="Add a sudo rule" subtitle="Checked by visudo before it takes effect." keepOnOutsideClick onClose={onClose}
      footer={<><button className="btn" onClick={onClose}>Cancel</button><button className="btn primary" disabled={busy || !who.trim() || (!all && list.length === 0)} onClick={() => void save()}>{busy ? "Saving…" : "Add rule"}</button></>}>
      <div className="form">
        {problem && <div className="alert">{problem}</div>}
        <label className="field">
          <span>User or group</span>
          <input className="input mono" autoFocus value={who} onChange={(e) => setWho(e.target.value)} placeholder="deploy or %developers" />
          <small className="hint">A group starts with %. You sign in as <span className="mono">{report.login}</span>. One rule per user or group: saving again replaces it.</small>
        </label>
        <label className="field">
          <span>Commands they may run as root</span>
          <textarea className="input mono" rows={4} disabled={all} spellCheck={false} value={commands} onChange={(e) => setCommands(e.target.value)} placeholder={"/usr/bin/systemctl restart nginx\n/usr/bin/journalctl -u nginx"} />
          <small className="hint">One per line, with the full path. Only exactly these, with these arguments.</small>
        </label>
        <label className="check"><input type="checkbox" checked={all} onChange={(e) => setAll(e.target.checked)} /><span>Every command (full administrator)</span></label>
        <label className="check"><input type="checkbox" checked={noPassword} onChange={(e) => setNoPassword(e.target.checked)} /><span>Don't ask for a password</span></label>
        {all && noPassword && <div className="notice">Anyone who gets into this account becomes root without knowing a password.</div>}
      </div>
    </Modal>
  );
}
