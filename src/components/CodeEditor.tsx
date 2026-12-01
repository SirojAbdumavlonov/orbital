import type { DiffEditorProps, EditorProps } from "@monaco-editor/react";
import type { ComponentType } from "react";
import { loadEditors } from "../lib/editorLoader";
import { lazyView } from "../lib/lazyView";
import { Skeleton } from "./ui";

// Monaco's editors, loaded when one is first shown. Types come from the
// package; its code must not be imported here.
export type { DiffOnMount, OnMount } from "@monaco-editor/react";

const WAIT = <div className="lazy-wait editor-wait"><Skeleton rows={10} /></div>;

export const Editor = lazyView<ComponentType<EditorProps>>(() => loadEditors().then((m) => m.Editor as unknown as ComponentType<EditorProps>), WAIT);
export const DiffEditor = lazyView<ComponentType<DiffEditorProps>>(() => loadEditors().then((m) => m.DiffEditor as unknown as ComponentType<DiffEditorProps>), WAIT);
