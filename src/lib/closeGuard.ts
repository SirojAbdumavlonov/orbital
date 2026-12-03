import { useEffect } from "react";
import type { TermTab } from "../store";
import { useStore } from "../store";
import { useSettings } from "./settings";
import { isApp } from "./platform";
import { confirm } from "../components/ui";

/**
 * What closing this window would end: its terminals that aren't in tmux (tmux sessions keep
 * running on the server and can be picked up again). Null when nothing would be lost. Pure; tested.
 */
export function closeWarning(sessions: { name: string; terminals: Pick<TermTab, "launch">[] }[]): string | null {
  const lost = sessions
    .map((s) => ({ name: s.name, n: s.terminals.filter((t) => t.launch?.kind !== "tmux").length }))
    .filter((x) => x.n > 0);
  const total = lost.reduce((a, x) => a + x.n, 0);
  if (!total) return null;
  const where = lost.length === 1 ? ` on ${lost[0].name}` : ` on ${lost.length} servers`;
  return `${total} open terminal${total === 1 ? "" : "s"}${where} will close, and whatever runs in ${total === 1 ? "it" : "them"} stops.`;
}

/** Once per window: asks before the window closes when that would end running terminals (setting `confirmClose`). */
export function useCloseGuard() {
  useEffect(() => {
    if (!isApp) return;
    let off: (() => void) | undefined;
    let gone = false;
    void import("@tauri-apps/api/window").then(({ getCurrentWindow }) =>
      getCurrentWindow().onCloseRequested(async (e) => {
        if (!useSettings.getState().confirmClose) return;
        const sessions = Object.values(useStore.getState().sessions).map((s) => ({ name: s.profile.name, terminals: s.terminals }));
        const why = closeWarning(sessions);
        if (!why) return;
        const ok = await confirm({ title: "Close Orbital's window?", body: `${why} Terminals opened in tmux keep running. You can turn this question off in Settings → Terminal.`, confirmLabel: "Close", danger: true });
        if (!ok) e.preventDefault();
      }),
    ).then((u) => { if (gone) u(); else off = u; }, () => {});
    return () => { gone = true; off?.(); };
  }, []);
}
