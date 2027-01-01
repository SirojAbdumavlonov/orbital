import { useEffect } from "react";
import { create } from "zustand";
import { tr } from "../i18n";
import { isSsh, SessionState, useStore } from "../store";
import { AiSession, api } from "./api";
import { useSettings } from "./settings";

// AI programs (Claude Code, Codex, …) running in tmux on the servers that are
// connected. Each server with one is asked how they are doing now and then,
// whichever tab is open, and a message says when one finishes or needs an answer.

interface Watched {
  list: AiSession[];
  /** When each pane began working without a break, as far as Orbital saw (ms). */
  busySince: Record<string, number>;
}
interface AiSessionStore {
  servers: Record<string, Watched>;
}
export const useAiSessions = create<AiSessionStore>(() => ({ servers: {} }));

/** Shorter work is not announced: typing into its terminal looks like a few seconds of work too. */
const WORTH_SAYING_MS = 15_000;
const WATCH_MS = 10_000;
/** With nothing working, how long until the next look. */
const IDLE_MS = 45_000;

export type News = { kind: "waiting" | "done" | "ended"; session: AiSession };

/** What is worth telling between two looks at a server, and since when each one works. */
export function compareLooks(before: Watched | undefined, list: AiSession[], now: number): { next: Watched; news: News[] } {
  const busySince: Record<string, number> = {};
  const news: News[] = [];
  for (const s of list) {
    const was = before?.list.find((x) => x.pane === s.pane && x.session === s.session);
    const since = was && before?.busySince[s.pane];
    if (s.state === "working") {
      busySince[s.pane] = since ?? now;
    } else if (s.state === "waiting") {
      if (was?.state !== "waiting") news.push({ kind: "waiting", session: s });
      // Answering goes on with the same work: what it took so far still counts.
      if (since) busySince[s.pane] = since;
    } else if (was && since && now - since >= WORTH_SAYING_MS) {
      news.push({ kind: s.state === "ended" ? "ended" : "done", session: s });
    }
  }
  return { next: { list, busySince }, news };
}

/** The terminal tab that shows this session, if one is open. */
export const terminalOf = (s: SessionState, a: AiSession) =>
  s.terminals.find((t) => t.launch?.kind === "tmux" && t.launch.session === a.session && (t.launch.window ?? a.window) === a.window);

/** Show its terminal: the tab it already has, or a new one. */
export function openAiSession(sid: string, a: AiSession) {
  const st = useStore.getState();
  const s = st.sessions[sid];
  if (!s) return;
  st.setActive(sid);
  const open = terminalOf(s, a);
  if (open) st.patch(sid, { tab: "terminal", activeTerminal: open.key, termLayout: null });
  else st.openTerminal(sid, null, false, { kind: "tmux", session: a.session, window: a.window, name: a.name });
}

const folderName = (path: string) => path.split("/").filter(Boolean).pop() ?? "/";

function inView(sid: string, a: AiSession): boolean {
  const st = useStore.getState();
  const s = st.sessions[sid];
  if (!s || st.active !== sid || st.globalView || !document.hasFocus() || document.visibilityState !== "visible") return false;
  return s.tab === "tool:aisessions" || (s.tab === "terminal" && terminalOf(s, a)?.key === s.activeTerminal);
}

/** Takes in a fresh list: from the watch, or from the page after a change there. */
export function tookLook(sid: string, list: AiSession[]) {
  const { next, news } = compareLooks(useAiSessions.getState().servers[sid], list, Date.now());
  useAiSessions.setState((x) => ({ servers: { ...x.servers, [sid]: next } }));
  const server = useStore.getState().sessions[sid]?.profile.name;
  if (!server || !useSettings.getState().aiSessionNotices) return;
  for (const { kind, session } of news) {
    if (inView(sid, session)) continue;
    const title = tr(kind === "waiting" ? `${session.name} is waiting for your answer` : kind === "ended" ? `${session.name} has ended` : `${session.name} has finished`);
    const body = `${server} · ${folderName(session.folder)}`;
    useStore.getState().toast({ kind: kind === "waiting" ? "info" : "success", title, body, action: { label: "Open", run: () => openAiSession(sid, session) } });
    if (!document.hasFocus() || document.visibilityState !== "visible") void api.notify(title, body).catch(() => {});
  }
}

/** Looks after every connected server, also while the window is hidden: that is when the messages matter. */
export function useAiSessionWatch() {
  useEffect(() => {
    const due = new Map<string, number>();
    const asking = new Set<string>();
    const look = () => {
      const { sessions } = useStore.getState();
      const { servers } = useAiSessions.getState();
      for (const sid of Object.keys(servers)) {
        if (!sessions[sid]) {
          useAiSessions.setState((x) => ({ servers: Object.fromEntries(Object.entries(x.servers).filter(([k]) => k !== sid)) }));
        }
      }
      for (const [sid, s] of Object.entries(sessions)) {
        // Another window of Orbital looks after the connections it opened.
        if (s.lost || s.attached || !isSsh(s) || asking.has(sid)) continue;
        const known = servers[sid];
        // One look after connecting, if the server has tmux; then only servers where something runs.
        if (known ? !known.list.some((a) => a.state !== "ended") : !s.tools?.some((t) => t.id === "tmux")) continue;
        if (Date.now() < (due.get(sid) ?? 0)) continue;
        asking.add(sid);
        const wait = (list: AiSession[]) => due.set(sid, Date.now() + (list.some((a) => a.state === "working") ? WATCH_MS : IDLE_MS) - 1000);
        void api.aiSessions(sid).then((list) => { tookLook(sid, list); wait(list); }, () => wait(known?.list ?? [])).finally(() => asking.delete(sid));
      }
    };
    const t = setInterval(look, WATCH_MS / 2);
    return () => clearInterval(t);
  }, []);
}
