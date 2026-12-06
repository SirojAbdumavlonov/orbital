import { PanelRightClose, PanelRightOpen } from "lucide-react";
import { createContext, useContext } from "react";
import { paneHidden, usePanes } from "../lib/panes";

/** Which page a right-hand pane belongs to ("services", "tool:docker", "page:uptime"). */
export const PaneKey = createContext<string | null>(null);

/** The button in a right-hand pane's corner that hides it, giving the list the whole width. */
export function PaneClose() {
  const tab = useContext(PaneKey);
  if (!tab) return null;
  return (
    <button className="icon-btn pane-close" aria-label="Hide this panel" title="Hide this panel. Pick a row, or use the button at the top, to bring it back." onClick={() => usePanes.getState().toggle(tab)}>
      <PanelRightClose size={14} />
    </button>
  );
}

/** Shown in a page's header while its pane is hidden. */
export function PaneShow({ tab }: { tab: string }) {
  const hidden = usePanes((p) => paneHidden(p, tab));
  if (!hidden) return null;
  return (
    <button className="btn" title="Show the side panel again" onClick={() => usePanes.getState().show(tab)}>
      <PanelRightOpen size={13} /> Show panel
    </button>
  );
}
