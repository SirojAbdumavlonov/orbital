import { describe, expect, it } from "vitest";
import engine from "../../crates/orbital-core/src/agent_access.rs?raw";
import { AGENT_TOOLS, connectText } from "./agentAccess";

describe("agent usage guide", () => {
  it("describes every tool the engine offers, and only those", () => {
    const offered = [...engine.matchAll(/tool\("([a-z_]+)"/g)].map((m) => m[1]);
    offered.push("list_servers");
    expect([...new Set(AGENT_TOOLS.map((t) => t.name))].sort()).toEqual([...new Set(offered)].sort());
  });
  it("marks the tools that change a server as asking first", () => {
    const asks = AGENT_TOOLS.filter((t) => t.asks).map((t) => t.name).sort();
    expect(asks).toEqual(["edit_config", "restart_container", "restart_service", "run_command", "update_app"]);
  });
  it("builds the connect command for each agent", () => {
    const st = { port: 47391, token: "orb_x" };
    expect(connectText("claude-code", st)).toContain("claude mcp add --transport http orbital http://127.0.0.1:47391/mcp/claude-code");
    expect(connectText("gemini", st)).toContain("gemini mcp add --scope user --transport http orbital http://127.0.0.1:47391/mcp/gemini");
    expect(connectText("codex", st)).toContain("[mcp_servers.orbital]");
    expect(connectText("cursor", st)).toContain("mcpServers");
  });
});
