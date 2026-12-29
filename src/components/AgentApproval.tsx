import { useEffect, useState } from "react";
import { api, asApiError } from "../lib/api";
import { describeRequest, useAgentRequests } from "../lib/agentAccess";
import { useStore } from "../store";
import { Modal } from "./ui";

/** The window a proposed change waits in. Nothing happens until Approve; the engine counts silence as No. */
export function AgentApproval() {
  const first = useAgentRequests((s) => s.list[0]);
  const more = useAgentRequests((s) => s.list.length - 1);
  const [busy, setBusy] = useState(false);
  const [left, setLeft] = useState(0);
  useEffect(() => {
    if (!first) return;
    const tick = () => setLeft(Math.max(0, Math.ceil((first.expiresAt - Date.now()) / 1000)));
    tick();
    const t = setInterval(tick, 1000);
    return () => clearInterval(t);
  }, [first?.id, first?.expiresAt]);
  if (!first) return null;

  async function answer(approve: boolean) {
    setBusy(true);
    try {
      await api.answerAgentRequest(first!.id, approve);
    } catch (e) {
      useStore.getState().toast({ kind: "error", title: "Couldn't send your answer", body: asApiError(e).message });
    } finally {
      setBusy(false);
    }
  }

  return (
    <Modal
      key={first.id}
      title={`${first.agent} wants to change ${first.server}`}
      subtitle={more > 0 ? `${more} more waiting after this one` : undefined}
      keepOnOutsideClick
      wide
      footer={
        <>
          <span className="hint" style={{ marginRight: "auto" }}>Counts as No in {left} s</span>
          <button className="btn" disabled={busy} onClick={() => void answer(false)}>Refuse</button>
          <button className="btn primary" disabled={busy} autoFocus onClick={() => void answer(true)}>Approve</button>
        </>
      }
    >
      <div className="agent-ask">
        <p className="agent-ask-what"><b>{describeRequest(first)}</b></p>
        <div className="agent-ask-why"><small>Its reason</small><span>{first.reason}</span></div>
        {first.command && <pre className="route-diff mono" aria-label="The command">{first.command}</pre>}
        {first.kind === "editConfig" && (
          <pre className="route-diff mono" aria-label="The change">
            {first.oldText!.split("\n").map((l, i) => <div key={`o${i}`} className="del">- {l}</div>)}
            {first.newText!.split("\n").map((l, i) => <div key={`n${i}`} className="add">+ {l}</div>)}
          </pre>
        )}
        {first.kind === "updateApp" && (
          <div className="agent-ask-why">
            <small>Copied before the update</small>
            <span className="mono">{first.copied.length ? first.copied.join(", ") : "No data outside the container"}</span>
            {first.notCopied.length > 0 && <><small>Not copied, so going back won't undo changes to it</small><span className="mono">{first.notCopied.join(", ")}</span></>}
          </div>
        )}
        <small className="hint">
          {first.kind === "updateApp" && "The app is offline while its data is copied. If the new version doesn't work, the old one and its data come back. "}
          {first.kind === "editConfig" && "Orbital keeps a backup, tests the config, and puts the old file back if the test fails. "}
          {first.kind === "runCommand" && "This runs exactly as shown, with nothing checked beforehand. "}
          {first.kind === "restartService" && "The service is down for a moment. "}
          It will appear in Activity as {first.agent}, approved by you.
        </small>
      </div>
    </Modal>
  );
}
