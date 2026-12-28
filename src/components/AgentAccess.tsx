import { useEffect, useState } from "react";
import { AgentAccessState, AgentLevel, AiProgram, api, asApiError } from "../lib/api";
import { AGENTS, AgentId, connectText, LEVEL_TEXT } from "../lib/agentAccess";
import { useStore } from "../store";
import { AgentUsage } from "./AgentUsage";

/** How to connect an agent, and which servers it may use. Settings shows it while the door is open. */
export function AgentConnect({ st, agent, level, Row }: {
  st: AgentAccessState; agent: AgentId; level: (profileId: string, l: AgentLevel) => void;
  Row: React.ComponentType<{ title: string; hint?: string; children: React.ReactNode }>;
}) {
  const [shown, setShown] = useState(false);
  const profiles = useStore((s) => s.profiles).filter((p) => (p.protocol ?? "sftp") === "sftp");
  const toast = useStore((s) => s.toast);
  const text = connectText(agent, st);
  const [programs, setPrograms] = useState<AiProgram[]>([]);
  const [busy, setBusy] = useState(false);
  useEffect(() => { api.aiPrograms().then(setPrograms, () => {}); }, []);
  // The ones with a command of their own for this; the others are connected by hand.
  const program = programs.find((p) => p.id === agent && p.id !== "codex");
  async function connect(p: AiProgram) {
    setBusy(true);
    try {
      await api.connectAiProgram(p.id);
      toast({ kind: "success", title: `${p.name} is connected`, body: "Start it again if it is open. Choose below which servers it may use." });
    } catch (e) {
      toast({ kind: "error", title: `Couldn't connect ${p.name}`, body: asApiError(e).message });
    } finally {
      setBusy(false);
    }
  }
  const info = AGENTS.find((a) => a.id === agent)!;
  return (
    <>
      <div className="agent-connect">
        {program && (
          <div className="agent-connect-one">
            <span>{program.name} is on this computer. Orbital can add itself to its settings.</span>
            <button className="btn primary" disabled={busy} onClick={() => void connect(program)}>{busy ? "Connecting…" : `Connect ${program.name}`}</button>
          </div>
        )}
        <small>{program ? <>Or do it yourself. </> : null}{info.where}</small>
        <pre className="route-diff mono">{shown ? text : text.replace(st.token ?? "", "•".repeat(12))}</pre>
        <div className="agent-connect-foot">
          <button className="btn" onClick={() => setShown(!shown)}>{shown ? "Hide the key" : "Show the key"}</button>
          <button className={`btn ${program ? "" : "primary"}`} onClick={() => { void navigator.clipboard?.writeText(text); toast({ kind: "success", title: "Copied" }); }}>Copy</button>
        </div>
      </div>
      <h4 className="settings-sub">Servers an agent can use</h4>
      {profiles.length === 0 && <p className="hint">Add a server first.</p>}
      {profiles.map((p) => (
        <Row key={p.id} title={p.name} hint={`${p.username}@${p.host}`}>
          <div className="segmented">
            {(["off", "look", "propose"] as AgentLevel[]).map((l) => (
              <button key={l} className={(st.levels[p.id] ?? "off") === l ? "on" : ""} aria-pressed={(st.levels[p.id] ?? "off") === l} onClick={() => level(p.id, l)}>{LEVEL_TEXT[l]}</button>
            ))}
          </div>
        </Row>
      ))}
      <p className="hint">An agent can only use a server that is open in Orbital. It can't read keys, passwords or .env files, and what it reads has likely secrets hidden. Everything it does is in Activity. An agent that runs on this computer as you could still use your own SSH keys directly; Orbital can't stop that.</p>
      <AgentUsage />
    </>
  );
}
