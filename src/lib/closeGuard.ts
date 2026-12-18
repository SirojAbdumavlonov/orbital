import { useEffect } from "react";
import type { TermTab } from "../store";
import { useStore } from "../store";
import { useSettings } from "./settings";
import { isApp } from "./platform";
import { confirm } from "../components/ui";
import { tr } from "../i18n/translate";

/** Terminals on one server that closing would end (mirrors `tray::Losable`). */
export interface Losable { name: string; n: number }

/** The terminals closing would end, per server: those not in tmux (tmux sessions keep running on the server and can be picked up again). Pure; tested. */
export function losable(sessions: { name: string; terminals: Pick<TermTab, "launch">[] }[]): Losable[] {
  return sessions
    .map((s) => ({ name: s.name, n: s.terminals.filter((t) => t.launch?.kind !== "tmux").length }))
    .filter((x) => x.n > 0);
}

/** What losing them means, in a sentence. Null when nothing would be lost. Pure; tested. */
export function lostWarning(lost: Losable[]): string | null {
  const total = lost.reduce((a, x) => a + x.n, 0);
  if (!total) return null;
  const where = lost.length === 1 ? ` on ${lost[0].name}` : ` on ${lost.length} servers`;
  return `${total} open terminal${total === 1 ? "" : "s"}${where} will close, and whatever runs in ${total === 1 ? "it" : "them"} stops.`;
}

export function closeWarning(sessions: { name: string; terminals: Pick<TermTab, "launch">[] }[]): string | null {
  return lostWarning(losable(sessions));
}

const mine = () => losable(Object.values(useStore.getState().sessions).map((s) => ({ name: s.profile.name, terminals: s.terminals })));

/**
 * Once per window. The main window hides instead of closing while Orbital stays in the
 * tray (setting `keepRunning`), which ends nothing. A window that really closes asks first
 * when that would end running terminals (setting `confirmClose`), and so does quitting.
 */
export function useCloseGuard() {
  useEffect(() => {
    if (!isApp) return;
    const offs: (() => void)[] = [];
    let gone = false;
    const keep = (u: () => void) => { if (gone) u(); else offs.push(u); };
    void Promise.all([import("@tauri-apps/api/window"), import("@tauri-apps/api/core")]).then(([{ getCurrentWindow }, { invoke }]) => {
      const win = getCurrentWindow();
      const main = win.label === "main";
      const sync = () => void invoke("tray_sync", { enabled: useSettings.getState().keepRunning, open: tr("Open Orbital"), quit: tr("Quit Orbital") }).catch(() => {});
      if (main) sync();
      keep(useSettings.subscribe((s, prev) => { if (s.keepRunning !== prev.keepRunning) sync(); }));

      // Quitting from the tray happens outside any one window, so Rust keeps count.
      let told = "[]";
      const report = () => {
        const sessions = mine();
        const now = JSON.stringify(sessions);
        if (now === told) return;
        told = now;
        void invoke("report_terminals", { sessions }).catch(() => {});
      };
      void invoke("report_terminals", { sessions: mine() }).catch(() => {});
      keep(useStore.subscribe((s, prev) => { if (s.sessions !== prev.sessions) report(); }));

      let asking = false;
      void win.listen<Losable[]>("quit-requested", async (e) => {
        if (asking) return;
        const why = lostWarning(e.payload);
        asking = true;
        try {
          const ok = !why || !useSettings.getState().confirmClose
            || await confirm({ title: "Quit Orbital?", body: `${why} Terminals opened in tmux keep running. You can turn this question off in Settings → Terminal.`, confirmLabel: "Quit", danger: true });
          if (ok) await invoke("quit_now");
        } finally {
          asking = false;
        }
      }).then(keep, () => {});

      void win.onCloseRequested(async (e) => {
        if (main && await invoke<boolean>("hide_to_tray").catch(() => false)) {
          e.preventDefault();
          return;
        }
        if (!useSettings.getState().confirmClose) return;
        const why = lostWarning(mine());
        if (!why) return;
        const ok = await confirm({ title: "Close Orbital's window?", body: `${why} Terminals opened in tmux keep running. You can turn this question off in Settings → Terminal.`, confirmLabel: "Close", danger: true });
        if (!ok) e.preventDefault();
      }).then(keep, () => {});
    }, () => {});
    return () => { gone = true; offs.forEach((u) => u()); };
  }, []);
}

/** Whether closing one tab should ask first. Terminals follow `confirmClose` (tmux ones keep running, so never); tool tabs follow `confirmTabClose`. Pure; tested. */
export function asksBeforeClosing(kind: "terminal" | "tool", settings: { confirmClose: boolean; confirmTabClose: boolean }, launch?: TermTab["launch"]): boolean {
  if (kind === "tool") return settings.confirmTabClose;
  return settings.confirmClose && launch?.kind !== "tmux";
}

/** Asks when the settings say so; true means go ahead and close. */
export async function okToCloseTab(kind: "terminal" | "tool", name: string, launch?: TermTab["launch"]): Promise<boolean> {
  if (!asksBeforeClosing(kind, useSettings.getState(), launch)) return true;
  return confirm(kind === "terminal"
    ? { title: `Close ${name}?`, body: "The shell ends, and whatever is running in it stops. Run it in tmux to keep a command going after you close the tab.", confirmLabel: "Close terminal", danger: true }
    : { title: `Close the ${name} tab?`, confirmLabel: "Close tab" });
}
