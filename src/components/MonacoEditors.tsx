// Monaco with Orbital's themes and workers. Import it only through
// CodeEditor.tsx: it's 2 MB that most launches never need.
import "../lib/monaco";
import MonacoEditor, { DiffEditor as MonacoDiffEditor } from "@monaco-editor/react";

export const Editor = MonacoEditor;
export const DiffEditor = MonacoDiffEditor;
