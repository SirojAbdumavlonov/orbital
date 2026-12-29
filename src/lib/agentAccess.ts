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
  { id: "gemini", name: "Gemini CLI", where: "Run this in a terminal:" },
  { id: "cursor", name: "Cursor", where: "Add this to ~/.cursor/mcp.json (or Settings, MCP):" },
] as const;
export type AgentId = (typeof AGENTS)[number]["id"];

/** What to run or paste to connect an agent. Contains the token: shown only to the user, on this page. */
export function connectText(agent: AgentId, st: Pick<AgentAccessState, "port" | "token">): string {
  const url = `http://127.0.0.1:${st.port}/mcp/${agent}`;
  const auth = `Bearer ${st.token ?? ""}`;
  if (agent === "claude-code") return `claude mcp add --transport http orbital ${url} --header "Authorization: ${auth}"`;
  if (agent === "gemini") return `gemini mcp add --scope user --transport http orbital ${url} --header "Authorization: ${auth}"`;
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
    case "updateApp": return `Update ${r.target}`;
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

/** The tools an agent gets, in words for the user; `asks` ones wait for Approve. Kept in step with the engine's list by a test. */
export const AGENT_TOOLS: { name: string; what: string; asks: boolean }[] = [
  { name: "list_servers", what: "Which servers you opened to it, and whether it may propose changes there.", asks: false },
  { name: "server_status", what: "CPU, memory, load, uptime and system.", asks: false },
  { name: "list_services", what: "systemd services and their state, failed ones first.", asks: false },
  { name: "service_logs", what: "Recent log lines of a service.", asks: false },
  { name: "list_containers", what: "Docker containers and their state.", asks: false },
  { name: "container_logs", what: "Recent log lines of a container.", asks: false },
  { name: "container_details", what: "Why a container behaves as it does: exit code, health checks, restarts, ports, volumes, limits. Environment variables by name only.", asks: false },
  { name: "read_compose", what: "The Compose files of an app (likely secrets hidden).", asks: false },
  { name: "disk_space", what: "Disks, with space and inode use.", asks: false },
  { name: "diagnose_website", what: "Why a website isn't answering: DNS, nginx, the app behind it, ports.", asks: false },
  { name: "read_config", what: "A web server config file (keys and passwords hidden).", asks: false },
  { name: "search_logs", what: "Find a word in all of the server's logs.", asks: false },
  { name: "recent_changes", what: "What changed lately: restarts, failures, packages, sign-ins, edited files.", asks: false },
  { name: "top_processes", what: "What uses the most CPU and memory.", asks: false },
  { name: "open_ports", what: "Open ports, the program behind each, and the firewall.", asks: false },
  { name: "list_certificates", what: "Certificates, when they expire, and whether they renew.", asks: false },
  { name: "list_cron_jobs", what: "Scheduled jobs and timers, with failed runs.", asks: false },
  { name: "pending_updates", what: "Waiting updates, security ones, and whether a restart is needed.", asks: false },
  { name: "sign_ins", what: "Who signed in, and failed attempts.", asks: false },
  { name: "security_audit", what: "Weak spots in accounts, permissions, SSH and open ports.", asks: false },
  { name: "folder_sizes", what: "How much space each folder takes.", asks: false },
  { name: "image_updates", what: "Which containers have a newer image.", asks: false },
  { name: "app_updates", what: "How the last app updates ended.", asks: false },
  { name: "restart_service", what: "Restart or reload a service.", asks: true },
  { name: "restart_container", what: "Restart a container.", asks: true },
  { name: "edit_config", what: "Replace one piece of text in a web server config; Orbital keeps a backup, tests it and puts the old file back if the test fails.", asks: true },
  { name: "update_app", what: "Update a Docker Compose app. Orbital copies its data first and puts the old version back if the new one doesn't work.", asks: true },
  { name: "run_command", what: "Run a shell command, only for what nothing else covers. You see the exact command.", asks: true },
];

export const EXAMPLE_PROMPTS = [
  "Why is shop.example.com returning 502 on web-01?",
  "Which services have failed on my servers, and what do their logs say?",
  "The disk on db-01 is filling up. What is using it?",
  "Update the apps on web-01 one at a time, the safest first.",
  "Fix the nginx upstream port in the shop site config.",
];
