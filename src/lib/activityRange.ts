// Activity → a time range: quick choices, or from/to dates and times
// (`datetime-local` values, this computer's time). Pure; tested.

export type ActivityWhen = "any" | "hour" | "today" | "day" | "week" | "custom";

export const WHEN_LABEL: Record<ActivityWhen, string> = {
  any: "Any time", hour: "Last hour", today: "Today", day: "Last 24 hours", week: "Last 7 days", custom: "From… to…",
};

/** The query's `since`/`until` (ISO, UTC) for a choice; `from`/`to` are "YYYY-MM-DDTHH:MM" local. */
export function activityBounds(when: ActivityWhen, from: string, to: string, now = new Date()): { since?: string; until?: string } {
  const ago = (ms: number) => new Date(now.getTime() - ms).toISOString();
  switch (when) {
    case "hour": return { since: ago(3600_000) };
    case "day": return { since: ago(86_400_000) };
    case "week": return { since: ago(7 * 86_400_000) };
    case "today": {
      const d = new Date(now);
      d.setHours(0, 0, 0, 0);
      return { since: d.toISOString() };
    }
    case "custom": {
      const at = (v: string) => (v && !Number.isNaN(new Date(v).getTime()) ? new Date(v).toISOString() : undefined);
      // A "to" without a time means the whole of that day.
      const end = to && /T/.test(to) ? at(to) : to ? at(`${to}T23:59:59.999`) : undefined;
      return { since: at(from), until: end };
    }
    default: return {};
  }
}
