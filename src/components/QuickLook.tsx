import { ChevronDown, ChevronUp, Download, Eye, EyeOff, Pencil } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { api, FileEntry } from "../lib/api";
import { bytes, fileDate } from "../lib/format";
import { hideValues, holdsSecrets } from "../lib/hideValues";
import { useRemote } from "../lib/remote";
import { Modal, Skeleton } from "./ui";

/**
 * Space on a file: what's in it, without opening it. Pictures, the beginning and end of
 * any text however big, and ↑ ↓ to go through the folder.
 */
export function QuickLook({ sid, entry, onStep, onOpen, onDownload, onClose }: {
  sid: string; entry: FileEntry; onStep(by: 1 | -1): void; onOpen(): void; onDownload(): void; onClose(): void;
}) {
  const { data, error } = useRemote(() => api.peekFile(sid, entry.path), [sid, entry.path]);
  const [part, setPart] = useState<"start" | "end">("start");
  const [size, setSize] = useState<string | null>(null);
  const [open, setOpen] = useState(false);
  const secret = holdsSecrets(entry.name);
  const text = useRef<HTMLPreElement>(null);
  // Logs grow at the bottom, so that is what one is opened for.
  useEffect(() => { setPart(/\.(log|out|err)(\.\d+)?$|^(syslog|messages|auth\.log)$/.test(entry.name) ? "end" : "start"); setSize(null); setOpen(false); }, [entry.path]);
  useEffect(() => { if (text.current) text.current.scrollTop = part === "end" ? text.current.scrollHeight : 0; }, [data, part]);
  const keys = useRef({ onStep, onClose });
  keys.current = { onStep, onClose };
  useEffect(() => {
    const down = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey) return;
      if (e.key === " " && !(e.target as Element | null)?.closest?.("button")) keys.current.onClose();
      else if (e.key === "ArrowDown" || e.key === "ArrowUp") keys.current.onStep(e.key === "ArrowDown" ? 1 : -1);
      else return;
      e.preventDefault();
      e.stopPropagation();
    };
    window.addEventListener("keydown", down, true);
    return () => window.removeEventListener("keydown", down, true);
  }, []);
  const shown = data && (part === "end" && data.end !== null ? data.end : data.start);
  return (
    <Modal
      wide
      title={entry.name}
      subtitle={<>{bytes(data?.size ?? entry.size)} · {fileDate(entry.mtime)}{size && ` · ${size}`}</>}
      onClose={onClose}
      footer={<>
        <button className="icon-btn" aria-label="Previous file" title="Previous file (↑)" onClick={() => onStep(-1)}><ChevronUp size={15} /></button>
        <button className="icon-btn" aria-label="Next file" title="Next file (↓)" onClick={() => onStep(1)}><ChevronDown size={15} /></button>
        <span style={{ flex: 1 }} />
        <button className="btn" onClick={onDownload}><Download size={13} /> Download</button>
        {data?.kind === "text" && data.size <= 10 * 1024 * 1024 && <button className="btn" onClick={onOpen}><Pencil size={13} /> Edit</button>}
        <button className="btn primary" autoFocus onClick={onClose}>Close</button>
      </>}
    >
      <div className="peek">
        {error && <div className="alert">{error.message}</div>}
        {!data && !error && <Skeleton rows={8} />}
        {data?.kind === "picture" && <div className="peek-picture"><img key={entry.path} alt={entry.name} src={`data:${data.mime};base64,${data.data}`} onLoad={(e) => e.currentTarget.naturalWidth && setSize(`${e.currentTarget.naturalWidth} × ${e.currentTarget.naturalHeight}`)} /></div>}
        {data?.kind === "bigPicture" && <div className="empty"><p>This picture is too big to show here. Download it to see it.</p></div>}
        {data?.kind === "other" && <div className="empty"><p>This file isn't text or a picture, so there is nothing to show.</p></div>}
        {data?.kind === "text" && <>
          {data.end !== null && (
            <div className="segmented" role="group" aria-label="Part of the file">
              <button className={part === "start" ? "on" : ""} aria-pressed={part === "start"} onClick={() => setPart("start")}>Beginning</button>
              <button className={part === "end" ? "on" : ""} aria-pressed={part === "end"} onClick={() => setPart("end")}>End</button>
            </div>
          )}
          {secret && !!shown && <button className="btn peek-values" onClick={() => setOpen(!open)}>{open ? <><EyeOff size={13} /> Hide the values</> : <><Eye size={13} /> Show the values</>}</button>}
          {shown ? <pre ref={text} className="output mono selectable" translate="no">{secret && !open ? hideValues(shown) : shown}</pre> : <div className="empty"><p>This file is empty.</p></div>}
        </>}
      </div>
    </Modal>
  );
}
