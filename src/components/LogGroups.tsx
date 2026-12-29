import type { LogGroup } from "../lib/logGroups";

/** Each kind of message once, the most frequent first, with its newest line. */
export function LogGroups({ groups }: { groups: LogGroup[] }) {
  if (!groups.length) return <div className="logs"><span className="faint">No lines match.</span></div>;
  return (
    <div className="logs log-groups" translate="no">
      {groups.slice(0, 500).map((g) => (
        <div key={g.shape} className={g.level ? `lv-${g.level}` : undefined}><b>{g.count.toLocaleString()}×</b><span>{g.last}</span></div>
      ))}
    </div>
  );
}
