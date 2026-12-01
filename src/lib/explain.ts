import { create } from "zustand";
import type { ExplainSubject } from "./api";

/** "Explain this": what's being asked about, while its window is open. */
export const useExplain = create<{ subject: ExplainSubject | null; open: (s: ExplainSubject) => void; close: () => void }>((set) => ({
  subject: null,
  open: (subject) => set({ subject }),
  close: () => set({ subject: null }),
}));

export type Block = { kind: "text" | "item" | "heading"; text: string } | { kind: "code"; text: string };

/**
 * An answer (simple Markdown) as blocks shown as plain text: never as HTML,
 * and links aren't clickable, because the answer may repeat text from a log.
 */
export function answerBlocks(answer: string): Block[] {
  const plain = (s: string) => s.replace(/\*\*(.+?)\*\*/g, "$1").replace(/(^|\s)\*([^*\s][^*]*)\*(?=[\s.,;:!?]|$)/g, "$1$2");
  const out: Block[] = [];
  let code: string[] | null = null;
  let para: string[] = [];
  const endPara = () => {
    if (para.length) out.push({ kind: "text", text: plain(para.join(" ")) });
    para = [];
  };
  for (const line of answer.replace(/\r/g, "").split("\n")) {
    if (/^\s*```/.test(line)) {
      endPara();
      if (code) {
        if (code.join("").trim()) out.push({ kind: "code", text: dedent(code) });
        code = null;
      } else code = [];
      continue;
    }
    if (code) {
      code.push(line);
      continue;
    }
    const heading = /^\s*#{1,6}\s+(.*)/.exec(line) ?? /^\s*\*\*([^*]+)\*\*:?\s*$/.exec(line);
    const item = /^\s*(?:[-*•]|(\d{1,2})[.)])\s+(.*)/.exec(line);
    if (!line.trim()) endPara();
    else if (heading) {
      endPara();
      out.push({ kind: "heading", text: plain(heading[1]) });
    } else if (item) {
      endPara();
      out.push({ kind: "item", text: (item[1] ? `${item[1]}. ` : "") + plain(item[2]) });
    } else para.push(line.trim());
  }
  endPara();
  // An answer cut short can end inside a code block.
  if (code?.join("").trim()) out.push({ kind: "code", text: dedent(code) });
  return out;
}

function dedent(lines: string[]): string {
  const indent = Math.min(...lines.filter((l) => l.trim()).map((l) => l.length - l.trimStart().length));
  return lines.map((l) => l.slice(indent)).join("\n").replace(/^\n+|\s+$/g, "");
}
