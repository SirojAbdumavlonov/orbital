import { describe, expect, it } from "vitest";
import { answerBlocks } from "./explain";

describe("showing an answer", () => {
  it("splits text, steps and commands", () => {
    expect(answerBlocks("## What's wrong\nThe **port** is\ntaken.\n\n1. Check it:\n   ```bash\n   ss -ltnp | grep :80\n   ```\n- or stop it")).toEqual([
      { kind: "heading", text: "What's wrong" },
      { kind: "text", text: "The port is taken." },
      { kind: "item", text: "1. Check it:" },
      { kind: "code", text: "ss -ltnp | grep :80" },
      { kind: "item", text: "or stop it" },
    ]);
  });
  it("keeps commands exactly, asterisks and all", () => {
    expect(answerBlocks("```\nls *.log\n  rm **/x\n```")).toEqual([{ kind: "code", text: "ls *.log\n  rm **/x" }]);
    expect(answerBlocks("Look at *.log and /var/*/x")).toEqual([{ kind: "text", text: "Look at *.log and /var/*/x" }]);
  });
  it("never turns anything into markup", () => {
    const evil = '<img src=x onerror="alert(1)"> [click](javascript:alert(1))';
    expect(answerBlocks(evil)).toEqual([{ kind: "text", text: evil }]);
  });
  it("shows a command even when the answer stops inside it", () => {
    expect(answerBlocks("Run:\n```\nsystemctl status x")).toEqual([{ kind: "text", text: "Run:" }, { kind: "code", text: "systemctl status x" }]);
    expect(answerBlocks("")).toEqual([]);
  });
});
