import { Lightbulb, X } from "lucide-react";
import { useState } from "react";
import { GUIDES } from "../lib/guides";
import { DETECTED_HINTS, hintsSeen, markHintSeen, TOOL_GUIDE } from "../lib/toolHints";
import { useTour } from "../lib/tour";
import { builtinHint } from "./ServerHeader";

/** A one-line "what is this for" at the top of a tool tab, shown until closed. */
export function ToolHint({ id }: { id: string }) {
  const [seen, setSeen] = useState(() => hintsSeen().includes(id));
  const text = builtinHint(id) ?? DETECTED_HINTS[id];
  if (!text || seen) return null;
  const guide = GUIDES.find((g) => g.id === TOOL_GUIDE[id]);
  return (
    <div className="tool-hintbar">
      <Lightbulb size={14} />
      <span>{text}</span>
      {guide && <button className="btn ghost" onClick={() => useTour.getState().start(guide)}>Show me how</button>}
      <button className="icon-btn" aria-label="Hide this tip" title="Hide this tip" onClick={() => { markHintSeen(id); setSeen(true); }}><X size={13} /></button>
    </div>
  );
}
