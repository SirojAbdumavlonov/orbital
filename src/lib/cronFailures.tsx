import { confirm } from "../components/ui";
import { useStore } from "../store";
import { api, asApiError, type CronReport } from "./api";

/** "exit 127" → "exit 127, command not found". Pure; tested. */
export function failedText(how: string): string {
  const [kind, n] = how.split(" ");
  if (kind === "signal") return n === "9" ? "stopped by signal 9, often out of memory" : `stopped by signal ${n}`;
  return n === "126" ? "exit 126, not allowed to run" : n === "127" ? "exit 127, command not found" : `exit ${n}`;
}

/** Asks first, then has the server's cron record which jobs fail. The new report, or null. */
export async function recordCronFailures(sid: string): Promise<CronReport | null> {
  const ok = await confirm({
    title: "Record failed cron jobs?",
    body: <>Cron notes when a job starts, but not whether it worked. Orbital adds one line to <span className="mono">/etc/default/cron</span> so it also notes the jobs that fail, and restarts cron. Jobs that are running carry on.</>,
    confirmLabel: "Record failed jobs",
  });
  if (!ok) return null;
  const { toast } = useStore.getState();
  try {
    const r = await api.cronRecordFailures(sid);
    toast({ kind: "success", title: "Cron now records failed jobs", body: "From the next run on." });
    return r;
  } catch (e) {
    toast({ kind: "error", title: "Cron wasn't changed", body: asApiError(e).message.replace(/^Invalid input: /, "") });
    return null;
  }
}
