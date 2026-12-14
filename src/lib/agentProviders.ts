import type { AgentProvider } from "./api";

/** The AI services the Telegram agent can use (all must support function calls). */
export const AGENT_PROVIDERS: Record<Exclude<AgentProvider, "none">, { label: string; company: string; keyFrom: string; placeholder: string }> = {
  claude: { label: "Claude", company: "Anthropic", keyFrom: "console.anthropic.com → API keys", placeholder: "sk-ant-…" },
  openai: { label: "ChatGPT", company: "OpenAI", keyFrom: "platform.openai.com → API keys", placeholder: "sk-…" },
  gemini: { label: "Gemini", company: "Google", keyFrom: "aistudio.google.com → API keys", placeholder: "API key" },
  grok: { label: "Grok", company: "xAI", keyFrom: "console.x.ai → API keys", placeholder: "xai-…" },
  deepseek: { label: "DeepSeek", company: "DeepSeek", keyFrom: "platform.deepseek.com → API keys", placeholder: "sk-…" },
  mistral: { label: "Mistral", company: "Mistral", keyFrom: "console.mistral.ai → API keys", placeholder: "API key" },
  openrouter: { label: "OpenRouter", company: "OpenRouter", keyFrom: "openrouter.ai → Keys", placeholder: "sk-or-…" },
};

export const providerInfo = (p: string | null | undefined) => AGENT_PROVIDERS[(p as Exclude<AgentProvider, "none">) ?? "claude"] ?? AGENT_PROVIDERS.claude;
