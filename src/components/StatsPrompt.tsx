import { BarChart3 } from "lucide-react";
import { useEffect, useState } from "react";
import { create } from "zustand";
import { needsNotice, STATS_WHAT, useStats } from "../lib/stats";
import { isDemoSite } from "../lib/platform";
import { Modal } from "./ui";

/**
 * The notice that anonymous statistics are on, shown once, before anything is
 * sent (also to people who said yes to the shorter list earlier). Someone who
 * said no is never shown it and stays off.
 */
/** Whether the notice is on screen now (other launch dialogs wait for it). */
export const useStatsAsking = create<boolean>(() => false);

export function StatsPrompt() {
  const state = useStats((s) => s.state);
  const [busy, setBusy] = useState(false);
  const noticed = useStats((s) => s.noticed);
  const show = !isDemoSite && needsNotice(state, noticed);
  useEffect(() => {
    useStatsAsking.setState(show, true);
  }, [show]);
  if (!show) return null;
  const answer = async (on: boolean) => {
    setBusy(true);
    await useStats.getState().set(on).catch(() => {});
    useStats.getState().acknowledge();
    setBusy(false);
  };
  return (
    <Modal
      title="Orbital shares anonymous statistics"
      keepOnOutsideClick
      onClose={() => void answer(true)}
      footer={
        <>
          <button className="btn" disabled={busy} onClick={() => answer(false)}>Turn off</button>
          <button className="btn primary" disabled={busy} onClick={() => answer(true)}>OK</button>
        </>
      }
    >
      <div className="stats-ask">
        <BarChart3 size={22} />
        <div>
          <p>It helps us see how many people use Orbital and what goes wrong. Nothing about your servers leaves this computer.</p>
          <p className="faint">{STATS_WHAT}</p>
          <p className="faint">You can turn this off any time in Settings → Privacy. Nothing has been sent yet.</p>
        </div>
      </div>
    </Modal>
  );
}
