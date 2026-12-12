import { describe, expect, it } from "vitest";
import { freeSnippetName, readSnippetFile, snippetFile } from "./snippetFile";

describe("snippet files", () => {
  it("round-trips", () => {
    const r = readSnippetFile(snippetFile([{ name: "Disk", command: "df -h {{path}}", description: null, sudo: true }]));
    expect(r).toEqual({ ok: true, snippets: [{ name: "Disk", command: "df -h {{path}}", description: null, sudo: true }] });
  });
  it("refuses other files and keeps only known fields", () => {
    expect(readSnippetFile("nope").ok).toBe(false);
    expect(readSnippetFile('{"kind":"x","snippets":[]}').ok).toBe(false);
    expect(readSnippetFile('{"kind":"orbital-snippets","snippets":[]}').ok).toBe(false);
    const r = readSnippetFile('{"kind":"orbital-snippets","snippets":[{"name":"a","command":"ls","evil":1,"sudo":"yes"},{"name":5},null]}');
    expect(r).toEqual({ ok: true, snippets: [{ name: "a", command: "ls", description: null, sudo: false }] });
  });
  it("picks a free name", () => {
    expect(freeSnippetName("Disk", new Set())).toBe("Disk");
    expect(freeSnippetName("Disk", new Set(["disk", "disk (2)"]))).toBe("Disk (3)");
  });
});
