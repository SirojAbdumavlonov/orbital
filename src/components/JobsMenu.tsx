import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Animated } from "./ui";
import { CheckCircle2, CircleSlash, Clock, ListChecks, Loader2, RotateCcw, Square, X, XCircle } from "lucide-react";
import { stopJob, useJobs } from "../lib/jobs";
import { dismissTransfer, retryTransfer, transferOfKey, transferTitle, useTransfers } from "../lib/transfers";
import { goTo, reachable } from "../store";
import { elapsed } from "./JobProgress";

/**
 * Sidebar item listing recent jobs on every server: what is running now (with
 * its current step) and what finished, with how long it took. Clicking one
 * goes back to where it was started. Shown once there has been a job.
 */
export function JobsMenu() {
  const jobs = useJobs((s) => s.jobs);
  const clear = useJobs((s) => s.clearFinished);
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const pop = useRef<HTMLDivElement>(null);
  const queue = useTransfers((s) => s.items);
  const waiting = queue.filter((t) => t.status === "waiting");
  const running = jobs.filter((j) => j.status === "running").length + waiting.length;
  const [, tick] = useState(0);

  useEffect(() => {
    if (!open) return;
    const t = setInterval(() => tick((n) => n + 1), 1000);
    const away = (e: MouseEvent) => ![box.current, pop.current].some((el) => el?.contains(e.target as Node)) && setOpen(false);
    const esc = (e: KeyboardEvent) => e.key === "Escape" && setOpen(false);
    document.addEventListener("mousedown", away);
    document.addEventListener("keydown", esc);
    return () => {
      clearInterval(t);
      document.removeEventListener("mousedown", away);
      document.removeEventListener("keydown", esc);
    };
  }, [open]);

  if (jobs.length === 0 && waiting.length === 0) return null;
  // The list sits beside the sidebar, which clips whatever leaves it, so it is drawn on <body>.
  const at = () => {
    const button = box.current?.getBoundingClientRect();
    const side = box.current?.closest(".sidebar")?.getBoundingClientRect();
    return button && side ? { left: side.right + 8, bottom: window.innerHeight - button.bottom } : undefined;
  };
  return (
    <div className="jobs-menu" ref={box}>
      <button className={`nav-item ${open ? "on" : ""}`} onClick={() => setOpen(!open)} aria-expanded={open}>
        {running ? <Loader2 size={15} className="spin amber" /> : <ListChecks size={15} />} Jobs
        {running > 0 && <span className="count">{running}</span>}
      </button>
      {open && createPortal(
        <div className="jobs-pop" role="dialog" aria-label="Jobs" ref={pop} style={at()}>
          <div className="jobs-pop-head">
            <b>Jobs</b>
            <span className="spacer" />
            {jobs.some((j) => j.status !== "running") && <button className="link" title="Finished jobs are also cleared by themselves (Settings → General)" onClick={clear}>Clear finished</button>}
          </div>
          <Animated as="ul">
            {waiting.map((t) => (
              <li key={t.id}>
                <div className="jobs-row waiting">
                  <Clock size={14} />
                  <span className="jobs-text">
                    <span className="jobs-title">{transferTitle(t)}</span>
                    <span className="jobs-sub faint">Waiting for a free slot</span>
                  </span>
                </div>
                <button className="row-btn jobs-stop" title="Take it out of the queue" aria-label={`Cancel ${transferTitle(t)}`} onClick={() => dismissTransfer(t.id)}>
                  <X size={12} />
                </button>
              </li>
            ))}
            {jobs.map((j) => {
              const Icon = j.status === "running" ? Loader2 : j.status === "done" ? CheckCircle2 : j.status === "stopped" ? CircleSlash : XCircle;
              const canGo = reachable(j.loc);
              return (
                <li key={j.id}>
                  <button
                    className={`jobs-row ${j.status}`}
                    disabled={!canGo}
                    title={canGo ? "Go to where it was started" : "Connect to its server to go there"}
                    onClick={() => {
                      goTo(j.loc);
                      setOpen(false);
                    }}
                  >
                    <Icon size={14} className={j.status === "running" ? "spin" : undefined} />
                    <span className="jobs-text">
                      <span className="jobs-title">{j.title}</span>
                      <span className="jobs-sub faint">
                        {[j.server, j.status === "running" ? j.step ?? "Working…" : j.outcome].filter(Boolean).join(" · ")}
                      </span>
                    </span>
                    <span className="faint jobs-time" title={new Date(j.started).toLocaleString()}>{j.ended && Date.now() - j.ended > 3_600_000 ? new Date(j.started).toLocaleDateString(undefined, { day: "numeric", month: "short" }) : elapsed((j.ended ?? Date.now()) - j.started)}</span>
                  </button>
                  {j.status === "failed" && transferOfKey(j.key)?.status === "failed" && (
                    <button className="row-btn jobs-stop" title="Try it again" aria-label={`Retry ${j.title}`} onClick={() => retryTransfer(transferOfKey(j.key)!.id)}>
                      <RotateCcw size={12} />
                    </button>
                  )}
                  {j.status === "running" && j.jobId !== undefined && (
                    <button className="row-btn danger jobs-stop" title="Stop it: the command on the server is ended" aria-label={`Stop ${j.title}`} onClick={() => void stopJob(j)}>
                      <Square size={12} />
                    </button>
                  )}
                </li>
              );
            })}
          </Animated>
        </div>,
        document.body,
      )}
    </div>
  );
}
