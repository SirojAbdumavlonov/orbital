import { File, Folder, History, SquareTerminal, CornerDownRight, Flag } from "lucide-react";
import type { Completion, CompletionKind } from "../lib/complete";

export interface CompletionMenu {
  items: Completion[];
  /** Where the cursor is, inside the terminal's pane. */
  x: number;
  y: number;
  /** Open upwards: the cursor is in the lower half. */
  above: boolean;
  index: number;
  /** ↓ was pressed: Tab and ↑ now belong to the list, not the shell. */
  entered: boolean;
}

const ICONS: Record<CompletionKind, typeof File> = { command: SquareTerminal, subcommand: CornerDownRight, option: Flag, folder: Folder, file: File, history: History, next: CornerDownRight };

/** The completion list at the terminal's cursor. */
export function TermCompletions({ menu, onPick }: { menu: CompletionMenu; onPick: (c: Completion) => void }) {
  return (
    <div className={`term-complete ${menu.above ? "above" : ""}`} style={{ left: menu.x, top: menu.y }} role="listbox" aria-label="Completions">
      {menu.items.map((c, i) => {
        const Icon = ICONS[c.kind];
        const on = menu.entered && i === menu.index;
        return (
          <button key={`${c.kind}:${c.label}`} role="option" aria-selected={on} className={on ? "on" : ""} onMouseDown={(e) => e.preventDefault()} onClick={() => onPick(c)}>
            <Icon size={12} />
            <span className="mono">{c.label}</span>
            {c.detail && <small>{c.detail}</small>}
          </button>
        );
      })}
      <footer>{menu.entered ? <><kbd>Tab</kbd> types it · <kbd>Esc</kbd> closes</> : <><kbd>↓</kbd> to choose · <kbd>Esc</kbd> closes</>}</footer>
    </div>
  );
}
