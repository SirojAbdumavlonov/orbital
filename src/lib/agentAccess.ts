import { useEffect, useState } from "react";
import { create } from "zustand";
import { useStore } from "../store";
import { AgentAccessState, AgentLevel, AgentRequest, api, asApiError } from "./api";

/** Changes AI agents are waiting to make; the engine pushes the whole list each time it changes. */
export const useAgentRequests = create<{ list: AgentRequest[] }>(() => ({ list: [] }));

export function useAgentRequestWatch() {
  useEffect(() => {
    api.agentAccessWatch((list) => useAgentRequests.setState({ list })).catch(() => {});
  }, []);
}

export const AGENTS = [
  { id: "claude-code", name: "Claude Code", where: "Run this in a terminal:" },
  { id: "codex", name: "Codex", where: "Add this to ~/.codex/config.toml:" },
  { id: "cursor", name: "Cursor", where: "Add this to ~/.cursor/mcp.json (or Settings, MCP):" },
] as const;
export type AgentId = (typeof AGENTS)[number]["id"];

/** What to run or paste to connect an agent. Contains the token: shown only to the user, on this page. */
export function connectText(agent: AgentId, st: Pick<AgentAccessState, "port" | "token">): string {
  const url = `http://127.0.0.1:${st.port}/mcp/${agent}`;
  const auth = `Bearer ${st.token ?? ""}`;
  if (agent === "claude-code") return `claude mcp add --transport http orbital ${url} --header "Authorization: ${auth}"`;
  if (agent === "codex") return `[mcp_servers.orbital]\nurl = "${url}"\nhttp_headers = { Authorization = "${auth}" }\ntool_timeout_sec = 180`;
  return JSON.stringify({ mcpServers: { orbital: { url, headers: { Authorization: auth } } } }, null, 2);
}

export const LEVEL_TEXT: Record<AgentLevel, string> = { off: "Off", look: "Look only", propose: "Look and propose changes" };

/** What the window says the agent wants, in plain words. */
export function describeRequest(r: AgentRequest): string {
  switch (r.kind) {
    case "restartService": return `Restart ${r.target}`;
    case "reloadService": return `Reload ${r.target}`;
    case "restartContainer": return `Restart container ${r.target}`;
    case "editConfig": return `Change ${r.target}`;
    case "runCommand": return r.sudo ? "Run a command as root" : "Run a command";
  }
}

/** Settings → AI agents: the state from the engine and the agent whose connect text is shown. */
export function useAgentAccess() {
  const [st, setSt] = useState<AgentAccessState | null>(null);
  const [agent, setAgent] = useState<AgentId>("claude-code");
  useEffect(() => { api.agentAccessState().then(setSt, () => {}); }, []);
  const fail = (e: unknown) => useStore.getState().toast({ kind: "error", title: "Couldn't change that", body: asApiError(e).message });
  return {
    st, agent, setAgent,
    turn: (on: boolean) => api.setAgentAccess(on).then(setSt, fail),
    level: (profileId: string, l: AgentLevel) => api.setAgentLevel(profileId, l).then(setSt, fail),
  };
}
