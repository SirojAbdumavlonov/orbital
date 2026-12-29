import { ArrowLeftRight } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import { baseName } from "../lib/format";
import { languageFor } from "../lib/language";
import { useRemote } from "../lib/remote";
import { codeFont, useEditorTheme } from "../lib/settings";
import { DiffEditor, DiffOnMount } from "./CodeEditor";
import { Modal, Skeleton } from "./ui";

export interface Side { sid: string; path: string; server: string }

/** Two files side by side, from one server or two. Nothing is changed. */
export function CompareFiles({ sides, onClose }: { sides: [Side, Side]; onClose(): void }) {
  const [turned, setTurned] = useState(false);
  const [a, b] = turned ? [sides[1], sides[0]] : sides;
  const theme = useEditorTheme();
  const { data, error } = useRemote(async () => {
    const [x, y] = await Promise.all(sides.map((s) => api.readFile(s.sid, s.path)));
    return [x.content, y.content] as const;
  }, []);
  // Monaco's own disposal of the two texts comes too early (see SaveReview in FilesView).
  const diff = useRef<Parameters<DiffOnMount>[0] | null>(null);
  useEffect(() => () => {
    const m = diff.current?.getModel();
    diff.current?.setModel(null);
    m?.original.dispose();
    m?.modified.dispose();
  }, []);
  const name = (s: Side) => (a.sid === b.sid ? s.path : `${s.server}: ${s.path}`);
  return (
    <Modal wide title={`Compare ${baseName(sides[0].path)} and ${baseName(sides[1].path)}`} onClose={onClose}
      footer={<>
        <button className="btn left" disabled={!data} onClick={() => setTurned(!turned)}><ArrowLeftRight size={13} /> Swap sides</button>
        <button className="btn primary" autoFocus onClick={onClose}>Close</button>
      </>}>
      {error && <div className="alert">{error.message}</div>}
      {data && data[0] === data[1] && <p className="note">Both files are the same.</p>}
      <div className="versions-labels"><span className="mono">{name(a)}</span><span className="mono">{name(b)}</span></div>
      <div className="compare-diff">
        {!data ? !error && <Skeleton rows={10} /> : (
          <DiffEditor theme={theme} original={data[turned ? 1 : 0]} modified={data[turned ? 0 : 1]} language={languageFor(a.path)} keepCurrentOriginalModel keepCurrentModifiedModel
            onMount={(ed) => (diff.current = ed)}
            options={{ readOnly: true, renderSideBySide: true, useInlineViewWhenSpaceIsLimited: false, minimap: { enabled: false }, fontFamily: codeFont(), fontSize: 12.5, automaticLayout: true, scrollBeyondLastLine: false }} />
        )}
      </div>
    </Modal>
  );
}
