import { create } from "zustand";
import type { AiProgram, ExplainSubject } from "./api";

/** "Ask AI": what's being asked about, while its window is open. */
export interface AskSubject {
  /** The server it's on, when there is one an AI program could look at. */
  server: { profileId: string; name: string } | null;
  /** Details and log lines to explain; null for a question of your own. */
  explain: ExplainSubject | null;
}
export const useAskAi = create<{ subject: AskSubject | null; open: (s: AskSubject) => void; close: () => void }>((set) => ({
  subject: null,
  open: (subject) => set({ subject }),
  close: () => set({ subject: null }),
}));

/** The conversation with an AI program at the window's right edge: one at a time. */
export interface AiRun { id: number; program: AiProgram; server: string; question: string }
export const useAiPanel = create<{ run: AiRun | null; start: (r: Omit<AiRun, "id">) => void; close: () => void }>((set, get) => ({
  run: null,
  start: (r) => set({ run: { ...r, id: (get().run?.id ?? 0) + 1 } }),
  close: () => set({ run: null }),
}));

/**
 * program: your own AI program, opened beside the page. chat: text to paste in any chat.
 * key: an API key or a model of your own, answered in the window.
 */
export type Way = "program" | "chat" | "key";
const WAY = "orbital.askWay";

/** The way used last, if it can be used now; otherwise the easiest one. Pure; tested. */
export function pickWay(last: string | null, can: { program: boolean; chat: boolean }): Way {
  if (!can.chat) return "program";
  if (last === "chat" || last === "key") return last;
  return can.program ? "program" : "chat";
}
export const lastWay = () => { try { return localStorage.getItem(WAY); } catch { return null; } };
export const keepWay = (w: Way) => { try { localStorage.setItem(WAY, w); } catch { /* not remembered */ } };

const LANGUAGE: Record<string, string> = { ru: " Answer in Russian.", uz: " Answer in Uzbek." };

/**
 * The first question for an AI program. It says where to look, never what a log
 * says: the program reads that itself, through Orbital. Pure; tested.
 */
export function firstQuestion(s: AskSubject, language: string): string {
  if (!s.explain || !s.server) return "";
  // Names come from the server: on one line, without quotes that could end ours.
  const name = (t: string) => JSON.stringify(t.replace(/[\p{C}\s]+/gu, " ").replace(/["\\]/g, "").trim().slice(0, 200));
  const what = {
    service: `the service ${name(s.explain.name)}: read its state and recent log`,
    container: `the container ${name(s.explain.name)}: read its state and recent log`,
    log: `the logs about ${name(s.explain.name)}`,
    error: `why Orbital showed the error ${name(s.explain.name)}`,
  }[s.explain.kind];
  return `On the server ${name(s.server.name)}, look at ${what}. Tell me in plain words what is wrong, if anything, and the safest way to fix it.${LANGUAGE[language] ?? ""}`;
}

/** What is sent: a question typed from nothing says which server it's about. Pure; tested. */
export function sentQuestion(s: AskSubject, typed: string): string {
  const q = typed.trim();
  return s.explain || !s.server ? q : `This is about the server ${JSON.stringify(s.server.name.replace(/[\p{C}"\\]+/gu, " "))} in Orbital. ${q}`;
}

/** Everything to paste in a chat. Pure; tested. */
export const chatText = (instructions: string, text: string) => `${instructions}\n\n---\n\n${text.trim()}\n`;
