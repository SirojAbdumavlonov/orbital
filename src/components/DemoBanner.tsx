import { Download, X } from "lucide-react";
import { useState } from "react";
import { REPO_URL } from "../lib/links";

/** On the public browser demo only: these servers aren't real, and where to get the app. */
export function DemoBanner() {
  const [open, setOpen] = useState(true);
  if (!open) return null;
  return (
    <div className="demo-banner" role="note">
      <span><b>Demo</b> with made-up servers: click anything, nothing connects anywhere.</span>
      <a className="btn primary" href={`${REPO_URL}/releases/latest`} target="_blank" rel="noreferrer"><Download size={13} /> Get Orbital</a>
      <button className="icon-btn" aria-label="Hide this note" onClick={() => setOpen(false)}><X size={14} /></button>
    </div>
  );
}
