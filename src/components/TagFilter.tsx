import { X } from "lucide-react";
import { allTags, useTags } from "../lib/tags";

/** A row of the tags in use: click to narrow the server lists (sidebar and Home) to servers with all the chosen ones. Nothing when no server has a tag. */
export function TagFilter() {
  const by = useTags((x) => x.byProfile);
  const chosen = useTags((x) => x.chosen);
  const toggle = useTags((x) => x.toggle);
  const clear = useTags((x) => x.clear);
  const tags = allTags(by);
  if (!tags.length) return null;
  return (
    <div className="tag-filter" role="group" aria-label="Filter servers by tag">
      {tags.map((t) => (
        <button key={t} className={`chip ${chosen.includes(t) ? "on" : ""}`} aria-pressed={chosen.includes(t)} onClick={() => toggle(t)}>{t}</button>
      ))}
      {chosen.length > 0 && <button className="icon-btn" aria-label="Show all servers" title="Clear the tag filter" onClick={clear}><X size={12} /></button>}
    </div>
  );
}
