import { AGENT_TOOLS, EXAMPLE_PROMPTS } from "../lib/agentAccess";

/** How to use it once an agent is connected: what it can do, what to ask, what happens to a change. */
export function AgentUsage() {
  return (
    <div className="agent-usage">
      <h4 className="settings-sub">Using it</h4>
      <ol className="agent-steps">
        <li>Set a server above to <b>Look only</b> or <b>Look and propose changes</b>, and open that server in Orbital.</li>
        <li>Run the command above once. Then ask your agent in plain words; it finds the servers you opened.</li>
        <li>A change it wants to make appears in Orbital with the exact text or command. Nothing happens until you press Approve.</li>
        <li>Everything it read, asked for or was refused is in Activity, under the agent's name.</li>
      </ol>
      <h4 className="settings-sub">Try asking</h4>
      <ul className="agent-prompts">
        {EXAMPLE_PROMPTS.map((p) => <li key={p}>“{p}”</li>)}
      </ul>
      <h4 className="settings-sub">What an agent can do</h4>
      <dl className="agent-tools">
        {AGENT_TOOLS.map((t) => (
          <div key={t.name}>
            <dt className="mono">{t.name}</dt>
            <dd>{t.what}{t.asks && <span className="agent-asks"> Asks you first.</span>}</dd>
          </div>
        ))}
      </dl>
    </div>
  );
}
