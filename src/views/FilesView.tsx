import { isShortcut } from "../lib/keymap";
import { PaneClose } from "../components/PaneClose";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import {
  Archive, ArrowDown, Copy, CopyPlus, FolderSymlink, PackageOpen, PieChart,
  ArrowRightLeft, ArrowUp, ChevronRight, Download, Eye, EyeOff, FilePlus, FileText, Folder, FolderSearch, FolderPlus, FolderUp, History, Link2, Lock, Pencil, RefreshCw, RotateCcw, Save,
  ClipboardPaste, FolderInput, GitCompare, Search, ShieldCheck, Sparkles, SquareTerminal, Star, Trash2, ArchiveRestore, Upload, X,
} from "lucide-react";
import { isMac, KEYS, mod } from "../lib/platform";
import { CrashGuard } from "../components/CrashGuard";
import { DiffEditor, DiffOnMount, Editor, OnMount } from "../components/CodeEditor";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { confirm, Modal, Skeleton } from "../components/ui";
import { FindReport, SizeReport, TextReport, FolderDiff, api, asApiError, FileEntry, SafeWriteReport } from "../lib/api";
import { runJob, useRunningJob } from "../lib/jobs";
import { archiveName, byFile, isArchive, splitMatch, unpackFolder } from "../lib/archives";
import { withSafetyOverride } from "../lib/remote";
import { enqueue, keepGoing, movedBy } from "../lib/transfers";
import { dragged, startFileDrag } from "../lib/fileDrag";
import { JobProgress } from "../components/JobProgress";
import { GoToFolder } from "../components/GoToFolder";
import { baseName, breadcrumbs, bytes, fileDate, joinPath, octal, parentPath, relativeTime } from "../lib/format";
import { languageFor } from "../lib/language";
import { codeFont, useEditorTheme, useSettings } from "../lib/settings";
import { isSsh, OpenFile, SessionState, useStore, useStoreKeys } from "../store";
import { useKept } from "../lib/kept";
import { FolderCache, nextSort, pickOnClick, rowsInView, SortKey, sortFiles, stepTo, typedMatch } from "../lib/fileList";
import { QuickLook } from "../components/QuickLook";
import { TrashDialog } from "../components/TrashDialog";
import { RenameMany } from "../components/RenameMany";
import { CompareFiles, type Side } from "../components/CompareFiles";
import { askAboutChange, askAboutFile } from "../lib/askAbout";
import { copiedAll, copiedText, baseName as localName, freeName, pasteAction, typingIn, useCopied } from "../lib/paste";

/** Folders seen in this window; each connection has its own id, so an old one is never shown for a new one. */
const seen = new FolderCache();

export function FilesView({ s }: { s: SessionState }) {
  return (
    <div className="files">
      <Browser s={s} />
      <CrashGuard name="Editor" note="Files you have open keep their unsaved edits." wrap={(m) => <section className="editor">{m}</section>}><EditorPane s={s} /></CrashGuard>
    </div>
  );
}

// ---------------------------------------------------------------- browser
function Browser({ s }: { s: SessionState }) {
  const { patch, toast, openTerminal, openFile } = useStoreKeys("patch", "toast", "openTerminal", "openFile");
  const ssh = isSsh(s);
  const sid = s.info.id;
  const [entries, setEntries] = useState<FileEntry[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [picked, setPicked] = useKept<string[]>(`${s.info.id}:files:picked`, []);
  /** Where a Shift-click starts from, and the row the arrow keys are on. */
  const anchor = useRef<string | null>(null);
  const at = useRef<string | null>(null);
  const setSel = (path: string | null) => { anchor.current = at.current = path; setPicked(path ? [path] : []); };
  const [sort, setSort] = useKept<{ key: SortKey; desc: boolean }>(`${s.info.id}:files:sort`, { key: "name", desc: false });
  const [sizes, setSizes] = useState<{ dir: string; report: SizeReport } | null>(null);
  const [measuring, setMeasuring] = useState(false);
  const [looking, setLooking] = useState<string | null>(null);
  const [showHidden, setShowHidden] = useState(false);
  const [filter, setFilter] = useKept(`${s.info.id}:files:filter`, "");
  const [rename, setRename] = useState<FileEntry | null>(null);
  const [renameAll, setRenameAll] = useState<FileEntry[] | null>(null);
  const [trashOpen, setTrashOpen] = useState(false);
  const [sides, setSides] = useState<[Side, Side] | null>(null);
  const [chmodOf, setChmodOf] = useState<FileEntry | null>(null);
  const [newItem, setNewItem] = useState<"file" | "folder" | null>(null);
  const [compareDir, setCompareDir] = useState<FileEntry | null>(null);
  const [copyOf, setCopyOf] = useState<FileEntry[] | null>(null);
  /** A server the entries were dropped on in the sidebar: the send dialog starts with it. */
  const [copyPid, setCopyPid] = useState<string | null>(null);
  // "Send to server" with nothing selected: first choose what to send.
  const [pickSend, setPickSend] = useState(false);
  const [marks, setMarks] = useBookmarks(s.profile.id);
  const marked = marks.includes(s.cwd);
  const [finding, setFinding] = useState(false);
  const [query, setQuery] = useKept(`${sid}:files:find`, "");
  const [found, setFound] = useState<FindReport | null>(null);
  const [searching, setSearching] = useState(false);
  const [findErr, setFindErr] = useState<string | null>(null);
  const folderJob = useRunningJob(`folder:${sid}`);
  const archiveJob = useRunningJob(`archive:${sid}`);
  const [inside, setInside] = useKept(`${sid}:files:inside`, false);
  const [matchCase, setMatchCase] = useKept(`${sid}:files:matchCase`, false);
  const [lines, setLines] = useState<{ report: TextReport; text: string; matchCase: boolean } | null>(null);
  const [packing, setPacking] = useState<FileEntry[] | null>(null);
  async function findNow() {
    if (!query.trim()) return;
    setSearching(true);
    setFindErr(null);
    try {
      if (inside) {
        setFound(null);
        setLines({ report: await api.searchText(sid, s.cwd, query, matchCase), text: query, matchCase });
      } else {
        setLines(null);
        setFound(await api.findFiles(sid, s.cwd, query.trim()));
      }
    } catch (e) {
      setFound(null);
      setLines(null);
      setFindErr(asApiError(e).message.replace(/^Invalid input: /, ""));
    } finally {
      setSearching(false);
    }
  }
  const closeFind = () => { setFinding(false); setFound(null); setLines(null); setQuery(""); setFindErr(null); };
  async function downloadFolder(e: FileEntry) {
    const local = await saveDialog({ defaultPath: `${e.name}.tar.gz`, title: `Download ${e.name} as one archive` });
    if (!local) return;
    enqueue({ kind: "folder", sid, name: e.name, remote: e.path, local });
  }
  const sendRequest = useStore((x) => x.sendRequest);
  useEffect(() => {
    if (sendRequest !== sid) return;
    useStore.setState({ sendRequest: null });
    setPickSend(true);
  }, [sendRequest]);
  const uploadJob = useRunningJob(`upload:${sid}`);
  const copyJob = useRunningJob(`copy:${sid}`);

  // Only the folder asked for last is shown, however late another one answers.
  const asked = useRef(0);
  const load = useCallback(async (path = s.cwd) => {
    const n = ++asked.current;
    setLoading(true);
    setError(null);
    try {
      const list = await api.listDir(sid, path);
      seen.set(sid, path, list);
      if (n === asked.current) setEntries(list);
    } catch (e) {
      if (n !== asked.current) return;
      setError(asApiError(e).message);
      setEntries([]);
    } finally {
      if (n === asked.current) setLoading(false);
    }
  }, [sid, s.cwd]);
  // A copy or upload that ends later reloads the folder that is open by then.
  const loadNow = useRef(load);
  loadNow.current = load;
  const reload = useCallback(() => { void loadNow.current(); }, []);

  async function measure() {
    const dir = s.cwd;
    setMeasuring(true);
    try {
      const report = await api.folderSizes(sid, dir);
      setSizes({ dir, report });
      setSort({ key: "size", desc: true });
    } catch (e) {
      toast({ kind: "error", title: "Couldn't measure the folders", body: asApiError(e).message });
    } finally {
      setMeasuring(false);
    }
  }

  // A search result being gone to: selected once its folder is listed.
  const reveal = useRef<string | null>(null);
  useEffect(() => { setEntries(seen.get(sid, s.cwd) ?? []); load(s.cwd); setSel(reveal.current); setFilter(""); setFound(null); setLines(null); setFindErr(null); }, [s.cwd]);
  const go = (path: string) => patch(sid, { cwd: path });
  /** Closes the search, opens the folder a result is in and selects it there. */
  function goToLocation(path: string) {
    const folder = parentPath(path);
    reveal.current = path;
    if (baseName(path).startsWith(".")) setShowHidden(true);
    closeFind();
    setFilter("");
    if (folder === s.cwd) setSel(path);
    else go(folder);
  }
  const [goingTo, setGoingTo] = useState(false);

  async function openEntry(e: FileEntry) {
    if (e.kind === "dir") return go(e.path);
    // Pictures, and what is too big for the editor, are looked at instead.
    if (ssh && (/\.(png|jpe?g|gif|webp|ico|bmp|avif)$/i.test(e.name) || (e.kind === "file" && e.size > 10 * 1024 * 1024))) return setLooking(e.path);
    return openFile(sid, e.path);
  }

  /** To the trash, where it can be put back; `forGood` (⌥) or on another disk: deleted at once, after asking. */
  async function remove(list: FileEntry[], forGood = false) {
    if (!ssh || forGood) return removeForGood(list);
    const folders = list.filter((e) => e.kind === "dir");
    const what = list.length === 1 ? list[0].name : `${list.length} items`;
    if (folders.length || list.length > 1) {
      const ok = await confirm({
        title: `Move ${what} to the trash?`,
        body: <><span className="mono">{list.slice(0, 8).map((e) => e.name).join(", ")}</span>{list.length > 8 && <> and {list.length - 8} more</>}<br />Programs that use this stop finding it at once. You can put it back for 30 days.</>,
        confirmLabel: "Move to trash",
        danger: true,
      });
      if (!ok) return;
    }
    const gone: { path: string; id: string; root: boolean }[] = [];
    const elsewhere: FileEntry[] = [];
    try {
      for (const e of list) {
        try {
          gone.push({ path: e.path, ...(await api.trash(sid, e.path)) });
        } catch (err) {
          const x = asApiError(err);
          if (x.kind !== "PreflightFailed" || x.data?.check !== "trash") throw err;
          elsewhere.push(e);
        }
      }
    } catch (err) {
      toast({ kind: "error", title: `Couldn't delete ${list[gone.length + elsewhere.length].name}`, body: asApiError(err).message });
    }
    if (gone.length) toast({
      kind: "success", title: gone.length === 1 ? `${baseName(gone[0].path)} is in the trash` : `${gone.length} items are in the trash`,
      action: { label: "Undo", run: () => void putBack(gone) },
    });
    reload();
    if (elsewhere.length) await removeForGood(elsewhere, "This is on another disk than the trash, so it can't be kept there.");
  }
  async function putBack(list: { path: string; id: string; root: boolean }[]) {
    try {
      for (const g of list) await api.trashRestore(sid, g, g.path);
      toast({ kind: "success", title: list.length === 1 ? `${baseName(list[0].path)} is back` : `${list.length} items are back` });
    } catch (err) {
      toast({ kind: "error", title: "Couldn't put it back", body: asApiError(err).message });
    }
    reload();
  }

  async function removeForGood(list: FileEntry[], why?: string) {
    const one = list.length === 1 ? list[0] : null;
    const folders = list.filter((e) => e.kind === "dir").length;
    const ok = await confirm({
      title: one ? `Delete ${one.name}?` : `Delete ${list.length} items?`,
      body: <>{why && <p>{why}</p>}{one
        ? one.kind === "dir" ? <>This deletes the folder <span className="mono">{one.path}</span> and everything inside it. This can't be undone.</> : <>This permanently deletes <span className="mono">{one.path}</span>.</>
        : <><span className="mono">{list.slice(0, 8).map((e) => e.name).join(", ")}</span>{list.length > 8 && <> and {list.length - 8} more</>}<br />{folders ? "Folders are deleted with everything inside them. This can't be undone." : "They are deleted permanently."}</>}</>,
      confirmLabel: one ? (one.kind === "dir" ? "Delete folder" : "Delete file") : `Delete ${list.length} items`,
      danger: true,
      requireText: one ? (one.kind === "dir" ? one.name : undefined) : folders ? String(list.length) : undefined,
    });
    if (!ok) return;
    let gone = 0;
    try {
      for (const e of list) { await api.remove(sid, e.path, e.kind === "dir"); gone++; }
      toast({ kind: "success", title: one ? `Deleted ${one.name}` : `Deleted ${gone} items` });
    } catch (err) {
      toast({ kind: "error", title: one ? "Couldn't delete" : `Deleted ${gone} of ${list.length}, then stopped at ${list[gone].name}`, body: asApiError(err).message });
    }
    reload();
  }

  async function unpack(e: FileEntry) {
    const folder = unpackFolder(e.name, entries.map((x) => x.name));
    try {
      await runJob((p) => api.extractArchive(sid, e.path, joinPath(s.cwd, folder), p), { key: `archive:${sid}`, title: `Unpacking ${e.name}`, sid, quietHere: false, done: () => `Unpacked into ${folder}` });
    } catch {
      // The job reports the error.
    }
    load();
  }

  async function pack(list: FileEntry[], name: string) {
    setPacking(null);
    const dir = parentPath(list[0].path);
    try {
      await runJob((p) => api.compress(sid, dir, list.map((e) => e.name), joinPath(dir, name), p), { key: `archive:${sid}`, title: list.length === 1 ? `Packing ${list[0].name}` : `Packing ${list.length} items`, sid, quietHere: false, done: () => `Packed as ${name}` });
    } catch {
      // The job reports the error.
    }
    reload();
  }

  /** Several at once go into one folder on this computer, under names that are free there. */
  async function downloadAll(list: FileEntry[]) {
    if (list.length === 1) return list[0].kind === "dir" ? downloadFolder(list[0]) : download(list[0]);
    const dir = await openDialog({ directory: true, multiple: false, title: `Save ${list.length} items in` });
    if (typeof dir !== "string") return;
    const what = list.filter((e) => ssh || e.kind !== "dir");
    try {
      const paths = await api.freeLocalPaths(dir, what.map((e) => (e.kind === "dir" ? `${e.name}.tar.gz` : e.name)));
      what.forEach((e, i) => enqueue({ kind: e.kind === "dir" ? "folder" : "download", sid, name: e.name, remote: e.path, local: paths[i] }));
    } catch (e) {
      toast({ kind: "error", title: "Couldn't download", body: asApiError(e).message });
    }
  }

  /** A copy beside the original, under a free name. */
  async function duplicate(list: FileEntry[]) {
    const taken = entries.map((e) => e.name);
    try {
      for (const e of list) {
        const name = freeName(e.name, taken, e.kind === "dir");
        taken.push(name);
        await runJob((p) => api.copyWithin(sid, e.path, joinPath(s.cwd, name), p), { key: `copy:${sid}`, title: `Copying ${e.name}`, sid, quietHere: false, done: () => `Copied as ${name}` });
      }
    } catch {
      // The job reports the error.
    }
    reload();
  }

  async function download(e: FileEntry) {
    const local = await saveDialog({ defaultPath: e.name, title: `Download ${e.name}` });
    if (!local) return;
    enqueue({ kind: "download", sid, name: e.name, remote: e.path, local });
  }

  /** `fresh`: pasted files get a free name ("a copy.txt") instead of replacing one with the same name. */
  async function uploadPaths(paths: string[], fresh = false) {
    const taken = entries.map((e) => e.name);
    for (const p of paths) {
      const name = fresh ? freeName(localName(p), taken) : localName(p);
      taken.push(name);
      const to = joinPath(s.cwd, name);
      // Queued: they go two at a time, and keep going if the user leaves this folder.
      enqueue({ kind: "upload", sid, name, remote: to, local: p, onDone: reload });
    }
  }

  async function pickUpload() {
    const picked = await openDialog({ multiple: true, title: `Upload to ${s.cwd}` });
    if (picked) uploadPaths(Array.isArray(picked) ? picked : [picked]);
  }

  async function pickUploadFolder() {
    const picked = await openDialog({ directory: true, multiple: false, title: `Upload a folder to ${s.cwd}` });
    if (typeof picked === "string") uploadPaths([picked]);
  }

  // ---- copy and paste (⌘C / ⌘V; Ctrl+C / Ctrl+V on Windows and Linux) ----
  const copied = useCopied((c) => c.entry);
  function copyEntries(list: FileEntry[]) {
    const [e, ...rest] = list.map((x) => ({ path: x.path, name: x.name, dir: x.kind === "dir" }));
    const c = { sid, ...e, server: s.profile.name, more: rest };
    useCopied.getState().set(c);
    // The paths go on the system clipboard too: they paste into a terminal, and a later copy elsewhere wins.
    void navigator.clipboard?.writeText(copiedText(c)).catch(() => {});
    toast({ kind: "info", title: rest.length ? `Copied ${list.length} items` : `Copied ${e.name}`, body: `Paste with ${KEYS.paste} in any folder, on this server or another one, or move here with ${KEYS.moveHere}.` });
  }
  /** Moves what was copied on this server into the open folder. */
  async function moveHere() {
    const c = useCopied.getState().entry;
    if (!ssh || !c || c.sid !== sid) return toast({ kind: "info", title: "Nothing to move", body: `Copy a file or folder on this server with ${KEYS.copy} first, then open the folder it should go to.` });
    const list = copiedAll(c).filter((x) => parentPath(x.path) !== s.cwd);
    if (!list.length) return toast({ kind: "info", title: "It's in this folder already" });
    const to = s.cwd;
    try {
      await runJob(async (p) => { for (const x of list) await api.moveWithin(sid, x.path, joinPath(to, x.name), p); }, {
        key: `copy:${sid}`, title: list.length === 1 ? `Moving ${list[0].name}` : `Moving ${list.length} items`, sid, quietHere: false,
        done: () => (list.length === 1 ? `Moved ${list[0].name} to ${to}` : `Moved ${list.length} items to ${to}`),
      });
      useCopied.getState().set(null);
    } catch {
      // The job reports the error.
    }
    reload();
  }
  async function paste() {
    let sys = { files: [] as string[], text: null as string | null, image: null as string | null, native: false };
    try {
      sys = await api.clipboardRead();
    } catch {
      // Not available: fall back to the web view's text clipboard below.
    }
    if (!sys.native) sys.text = await navigator.clipboard?.readText().catch(() => null) ?? null;
    const act = pasteAction(sys, useCopied.getState().entry, { sid });
    const taken = entries.map((e) => e.name);
    if (act.kind === "upload") return uploadPaths(act.paths, true);
    if (act.kind === "image") return uploadPaths([act.path], true);
    if (act.kind === "nothing") return toast({ kind: "info", title: "Nothing to paste", body: act.why });
    const from = act.from;
    if (!ssh) return toast({ kind: "error", title: "Can't paste here", body: "Copying between folders works on servers connected over SSH; upload or download instead." });
    const other = act.kind === "copyOther" ? useStore.getState().sessions[from.sid] : null;
    if (act.kind === "copyOther" && (!other || other.lost)) return toast({ kind: "error", title: `Reconnect ${from.server} first`, body: `${from.name} was copied from ${from.server}, which isn't connected now.` });
    if (other && !isSsh(other)) return toast({ kind: "error", title: "Can't paste here", body: "Copying between servers works for servers connected over SSH." });
    const into = s.cwd;
    try {
      for (const x of copiedAll(from)) {
        const name = freeName(x.name, taken, x.dir);
        const to = joinPath(into, name);
        taken.push(name);
        if (!other) {
          if (into === x.path || into.startsWith(x.path + "/")) { toast({ kind: "error", title: "Can't paste here", body: "A folder can't be copied into itself." }); break; }
          await runJob((p) => api.copyWithin(sid, x.path, to, p), { key: `copy:${sid}`, title: `Copying ${x.name}`, sid, quietHere: false, done: () => `Copied ${x.name} to ${into}` });
        } else {
          await runJob((p) => keepGoing(() => api.copyBetween({ srcSessionId: from.sid, srcPath: x.path, dstSessionId: sid, dstPath: to, overwrite: false }, p), () => movedBy(`copy:${sid}`)), {
            key: `copy:${sid}`, title: `Copying ${x.name} from ${from.server}`, sid, quietHere: false, done: () => `Copied ${x.name} from ${from.server} to ${into}`,
          });
        }
      }
    } catch {
      // The job reports the error.
    }
    reload();
  }
  // Latest versions for the key handler, which is set up once.
  const keys = useRef({ copyEntries, paste, moveHere, duplicate, chosen: [] as FileEntry[] });
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const st = useStore.getState();
      if (st.globalView || st.active !== sid || st.sessions[sid]?.tab !== "files" ) return;
      // Go to Folder, as in the Finder; also from the filter box.
      if (isShortcut(e, "gotoFolder") && !document.querySelector("[role=dialog]") && !(e.target as Element | null)?.closest?.(".monaco-editor, .xterm")) {
        e.preventDefault();
        setGoingTo(true);
        return;
      }
      // ⌥ changes what the key types, so this one goes by the key itself.
      if (mod(e) && e.altKey && !e.shiftKey && e.code === "KeyV" && !typingIn(e.target) && !document.querySelector("[role=dialog]")) {
        e.preventDefault();
        void keys.current.moveHere();
        return;
      }
      if (!mod(e) || e.altKey || e.shiftKey) return;
      if (typingIn(e.target) || document.querySelector("[role=dialog]")) return;
      const k = e.key.toLowerCase();
      if (k === "c") {
        // Selected text on the page copies as text, as usual.
        if (window.getSelection()?.toString() || !keys.current.chosen.length) return;
        e.preventDefault();
        keys.current.copyEntries(keys.current.chosen);
      } else if (k === "v") {
        e.preventDefault();
        void keys.current.paste();
      } else if (k === "d" && isSsh(st.sessions[sid]) && keys.current.chosen.length) {
        e.preventDefault();
        void keys.current.duplicate(keys.current.chosen);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [sid]);

  // Native drag & drop from Finder.
  const [dropping, setDropping] = useState(false);
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    if (useStore.getState().active !== sid) return;
    import("@tauri-apps/api/webview").then(({ getCurrentWebview }) =>
      getCurrentWebview()
        .onDragDropEvent((ev) => {
          if (useStore.getState().sessions[sid]?.tab !== "files") return;
          if (ev.payload.type === "over" || ev.payload.type === "enter") setDropping(true);
          else if (ev.payload.type === "leave") setDropping(false);
          else if (ev.payload.type === "drop") {
            setDropping(false);
            uploadPaths(ev.payload.paths);
          }
        })
        .then((u) => (unlisten = u)),
    ).catch(() => {});
    return () => unlisten?.();
  }, [sid, s.cwd]);

  const report = sizes?.dir === s.cwd ? sizes.report : null;
  const sizeOf = useMemo(() => new Map(report?.folders.map((f) => [f.path, f.bytes])), [report]);
  const visible = useMemo(() => {
    const f = filter.toLowerCase();
    return sortFiles(entries.filter((e) => (showHidden || !e.hidden) && (!f || e.name.toLowerCase().includes(f))), sort.key, sort.desc, sizeOf);
  }, [entries, showHidden, filter, sort, sizeOf]);
  const order = useMemo(() => visible.map((e) => e.path), [visible]);
  const chosen = useMemo(() => { const p = new Set(picked); return visible.filter((e) => p.has(e.path)); }, [visible, picked]);
  const pickedSet = useMemo(() => new Set(picked), [picked]);
  const selected = chosen.length === 1 ? chosen[0] : null;
  const look = looking ? entries.find((e) => e.path === looking) ?? null : null;
  keys.current = { copyEntries, paste, moveHere, duplicate, chosen };
  const side = (e: FileEntry): Side => ({ sid, path: e.path, server: s.profile.name });
  const sessionsNow = useStore((x) => x.sessions);

  // A folder with thousands of files draws only the rows in view.
  const list = useRef<HTMLDivElement>(null);
  const rows = useRef<HTMLDivElement>(null);
  const [rowHeight, setRowHeight] = useState(33);
  const [view, setView] = useState({ top: 0, height: 0 });
  const long = visible.length > 300;
  const draw = rowsInView(visible.length, rowHeight, view.top, view.height);
  useLayoutEffect(() => {
    const row = rows.current?.querySelector<HTMLElement>(".entry");
    // The drawn height, which a zoomed window makes a fraction.
    if (row && long) setRowHeight(row.getBoundingClientRect().height || 33);
  }, [long, visible.length > 0]);
  const measureView = () => { const l = list.current; if (l && long) setView((v) => (Math.abs(v.top - l.scrollTop) < rowHeight * 4 && v.height === l.clientHeight ? v : { top: l.scrollTop, height: l.clientHeight })); };
  useLayoutEffect(measureView, [long, rowHeight]);
  useEffect(() => {
    if (!list.current || !long) return;
    const o = new ResizeObserver(measureView);
    o.observe(list.current);
    return () => o.disconnect();
  }, [long, rowHeight]);
  const showing = !(finding && (findErr || found || lines));
  function scrollTo(path: string, center = false) {
    const l = list.current, i = order.indexOf(path);
    if (!l || i < 0) return;
    if (!long) return rows.current?.children[i]?.scrollIntoView({ block: center ? "center" : "nearest" });
    const y = i * rowHeight;
    if (center) l.scrollTop = y - l.clientHeight / 2;
    else if (y < l.scrollTop) l.scrollTop = y;
    else if (y + rowHeight > l.scrollTop + l.clientHeight) l.scrollTop = y + rowHeight - l.clientHeight;
  }
  useEffect(() => {
    if (!reveal.current || !order.includes(reveal.current)) return;
    const path = reveal.current;
    reveal.current = null;
    scrollTo(path, true);
  }, [order, finding]);
  function goRow(path: string | null, extend = false) {
    if (!path) return;
    if (extend) setPicked(pickOnClick(order, picked, anchor.current, path, { add: false, range: true }));
    else { anchor.current = path; setPicked([path]); }
    at.current = path;
    scrollTo(path);
  }
  const typed = useRef({ text: "", at: 0 });
  function listKey(e: React.KeyboardEvent) {
    // Keys of a button in a row are that button's.
    if (e.target !== e.currentTarget || !showing) return;
    const from = at.current && order.includes(at.current) ? at.current : picked[picked.length - 1] ?? null;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      if (mod(e)) { if (e.key === "ArrowUp" && s.cwd !== "/") { reveal.current = s.cwd; go(parentPath(s.cwd)); } else if (e.key === "ArrowDown" && selected) void openEntry(selected); }
      else goRow(stepTo(order, from, e.key === "ArrowDown" ? 1 : -1), e.shiftKey);
    } else if (e.key === "Home" || e.key === "End") goRow(e.key === "Home" ? order[0] ?? null : order[order.length - 1] ?? null, e.shiftKey);
    else if (e.key === "Enter" && selected) void openEntry(selected);
    else if (((e.key === "Backspace" && mod(e)) || (!isMac && e.key === "Delete")) && chosen.length) void remove(chosen, e.altKey);
    else if (e.key === "Escape" && picked.length) setSel(null);
    else if (e.key.toLowerCase() === "a" && mod(e)) setPicked(order);
    else if (e.key === " " && selected && Date.now() - typed.current.at > 800) { if (ssh && selected.kind !== "dir") setLooking(selected.path); }
    else if (e.key.length === 1 && !mod(e) && !e.altKey) {
      const now = Date.now();
      const t = now - typed.current.at > 800 ? e.key : typed.current.text + e.key;
      typed.current = { text: t, at: now };
      const hit = typedMatch(visible, from, t);
      if (hit) goRow(hit);
    } else return;
    e.preventDefault();
  }
  /** The next file quick look can show, over folders. */
  function lookNext(by: 1 | -1) {
    for (let p = looking, q = stepTo(order, p, by); q && q !== p; p = q, q = stepTo(order, p, by)) {
      if (visible.find((e) => e.path === q)?.kind !== "dir") { setLooking(q); goRow(q); return; }
    }
  }
  const heading = (key: SortKey, label: string) => (
    <button className={sort.key === key ? "on" : ""} aria-label={`Sort by ${label}`} aria-pressed={sort.key === key} onClick={() => setSort(nextSort(sort, key))}>
      <span>{label}</span>{sort.key === key && (sort.desc ? <ArrowDown size={11} /> : <ArrowUp size={11} />)}
    </button>
  );

  return (
    <section className={`browser ${dropping ? "dropzone" : ""}`} aria-label="Remote files">
      {goingTo && <GoToFolder sid={sid} profileId={s.profile.id} cwd={s.cwd} home={s.info.home} onClose={() => setGoingTo(false)} onGo={(p) => { setGoingTo(false); go(p); }} onOpenFile={(p) => void openFile(sid, p)} />}
      <div className="toolbar">
        <button className="icon-btn" aria-label="Up one folder" title="Up" disabled={s.cwd === "/"} onClick={() => { reveal.current = s.cwd; go(parentPath(s.cwd)); }}><ArrowUp size={15} /></button>
        <button className="icon-btn" aria-label="Go to folder" title={`Go to folder… (${KEYS.gotoFolder})`} onClick={() => setGoingTo(true)}><FolderInput size={15} /></button>
        <div className="crumbs mono">
          {breadcrumbs(s.cwd).map((b) => <button key={b.path} onClick={() => go(b.path)}>{b.name}</button>)}
        </div>
        {ssh && <button className={`icon-btn ${marked ? "on" : ""}`} aria-label={marked ? "Remove bookmark" : "Bookmark this folder"} title={marked ? "Remove this folder from bookmarks" : "Bookmark this folder"} onClick={() => setMarks(marked ? marks.filter((m) => m !== s.cwd) : [...marks, s.cwd])}><Star size={14} fill={marked ? "currentColor" : "none"} /></button>}
        <button className="icon-btn" aria-label="Refresh" title="Refresh" onClick={() => load()}><RefreshCw size={14} className={loading ? "spin" : ""} /></button>
      </div>
      {marks.length > 0 && (
        <div className="bookmarks" aria-label="Bookmarked folders">
          {marks.map((m) => (
            <span key={m} className={`bookmark ${m === s.cwd ? "on" : ""}`}>
              <button className="mono" title={m} onClick={() => go(m)}><Star size={11} /> {m === "/" ? "/" : m.split("/").filter(Boolean).pop()}</button>
              <button className="bookmark-x" aria-label={`Remove bookmark ${m}`} title="Remove bookmark" onClick={() => setMarks(marks.filter((x) => x !== m))}><X size={11} /></button>
            </span>
          ))}
        </div>
      )}
      <div className="toolbar">
        <input className="input" style={{ height: 26 }} placeholder="Filter this folder" value={filter} onChange={(e) => setFilter(e.target.value)} />
        <button className="icon-btn" title={showHidden ? "Hide dotfiles" : "Show dotfiles"} aria-label="Toggle hidden files" onClick={() => setShowHidden(!showHidden)}>{showHidden ? <Eye size={15} /> : <EyeOff size={15} />}</button>
        <button className="icon-btn" title="New file" aria-label="New file" onClick={() => setNewItem("file")}><FilePlus size={15} /></button>
        <button className="icon-btn" title="New folder" aria-label="New folder" onClick={() => setNewItem("folder")}><FolderPlus size={15} /></button>
        <button className="icon-btn" title="Upload files from this computer (or drop files and folders here)" aria-label="Upload files" onClick={pickUpload}><Upload size={15} /></button>
        <button className="icon-btn" title="Upload a folder from this computer" aria-label="Upload folder" onClick={pickUploadFolder}><FolderUp size={15} /></button>
        <button
          className="icon-btn"
          title={copied ? `Paste ${copied.name} here (${KEYS.paste}), or files copied on this computer` : `Paste files copied on this computer, or a file copied here with ${KEYS.copy} (${KEYS.paste})`}
          aria-label="Paste"
          onClick={() => void paste()}
        ><ClipboardPaste size={15} /></button>
        {ssh && copied && copied.sid === sid && parentPath(copied.path) !== s.cwd && <button className="icon-btn" title={`Move ${copied.more?.length ? `${copied.more.length + 1} items` : copied.name} here (${KEYS.moveHere})`} aria-label="Move here" onClick={() => void moveHere()}><FolderSymlink size={15} /></button>}
        {ssh && <button className="icon-btn" title="Measure how much space each folder here takes" aria-label="Folder sizes" disabled={measuring} onClick={() => void measure()}>{measuring ? <RefreshCw size={14} className="spin" /> : <PieChart size={15} />}</button>}
        {ssh && <button className="icon-btn" title="Open terminal in this folder" aria-label="Open terminal here" onClick={() => openTerminal(sid, s.cwd)}><SquareTerminal size={15} /></button>}
        {ssh && <button className="icon-btn" title="Send files or folders to another server" aria-label="Send to another server" onClick={() => setPickSend(true)}><ArrowRightLeft size={15} /></button>}
        {ssh && <button className="icon-btn" title="Trash: put deleted files back" aria-label="Trash" onClick={() => setTrashOpen(true)}><ArchiveRestore size={15} /></button>}
        {ssh && <button className={`icon-btn ${finding ? "on" : ""}`} title="Find files, or text inside them, in this folder and below" aria-label="Find files" onClick={() => (finding ? closeFind() : setFinding(true))}><Search size={15} /></button>}
      </div>
      {finding && (
        <form className="find-files" onSubmit={(e) => { e.preventDefault(); void findNow(); }}>
          <div className="segmented" aria-label="What to search">
            <button type="button" className={inside ? "" : "on"} onClick={() => { setInside(false); setLines(null); }}>Names</button>
            <button type="button" className={inside ? "on" : ""} onClick={() => { setInside(true); setFound(null); }}>Inside files</button>
          </div>
          <input className="input" autoFocus aria-label="Search for" placeholder={inside ? `Text in the files of ${baseName(s.cwd)} and below…` : `Find by name in ${baseName(s.cwd)} and below…`} value={query} onChange={(e) => setQuery(e.target.value)} onKeyDown={(e) => e.key === "Escape" && closeFind()} />
          {inside && <button type="button" className={`icon-btn mono ${matchCase ? "on" : ""}`} aria-pressed={matchCase} title="Match upper and lower case" aria-label="Match case" onClick={() => setMatchCase(!matchCase)}>Aa</button>}
          <button className="btn" disabled={!query.trim() || searching}>{searching ? "Searching…" : "Find"}</button>
        </form>
      )}
      {(uploadJob || copyJob || folderJob || archiveJob) && (
        <div className="job-stack">
          {uploadJob && <JobProgress job={uploadJob} compact />}
          {folderJob && <JobProgress job={folderJob} compact />}
          {archiveJob && <JobProgress job={archiveJob} compact />}
          {copyJob && !copyOf && <JobProgress job={copyJob} compact />}
        </div>
      )}
      {showing && !error && entries.length > 0 && (
        <div className="file-heads">
          {heading("name", "Name")}
          {report && <span className="faint">{report.total !== null && <>{bytes(report.total)} in all</>}{report.timedOut && "Not all of it could be measured in a minute"}</span>}
          {heading("size", "Size")}
          {heading("date", "Changed")}
        </div>
      )}
      <div className="list" ref={list} role="listbox" aria-multiselectable="true" aria-label="Files" tabIndex={0} onKeyDown={listKey} onScroll={long ? measureView : undefined}>
        {finding && (findErr || found || lines) && (
          <div className="find-results">
            {findErr && <div className="empty"><p>{findErr}</p></div>}
            {found && found.files.length === 0 && <div className="empty"><p>Nothing named like “{query}” in this folder or below.</p></div>}
            {found?.files.map((f) => (
              <div key={f.path} className="entry find-hit">
                <button className="find-open" onClick={() => (f.dir ? (closeFind(), go(f.path)) : openFile(sid, f.path))}>
                  {f.dir ? <Folder size={15} color="var(--amber)" /> : <FileText size={15} className="faint" />}
                  <span className="n mono">{f.path.startsWith(s.cwd === "/" ? "/" : s.cwd + "/") ? f.path.slice(s.cwd === "/" ? 1 : s.cwd.length + 1) : f.path}</span>
                </button>
                <button className="row-btn" title="Go to its location" aria-label={`Go to the location of ${baseName(f.path)}`} onClick={() => goToLocation(f.path)}><FolderSearch size={14} /></button>
              </div>
            ))}
            {lines && <TextResults base={s.cwd} {...lines} onOpen={(path, line) => void openFile(sid, path, line)} />}
            {found?.truncated && <div className="faint" style={{ padding: "8px 12px", fontSize: 12 }}>Showing the first 200 matches; type more of the name to narrow it down.</div>}
          </div>
        )}
        {!(finding && (findErr || found || lines)) && error && <div className="empty"><div><h3>Can't read this folder</h3><p>{error}</p><button className="btn" onClick={() => go(s.info.home)}>Go to home folder</button></div></div>}
        {!(finding && (findErr || found || lines)) && !error && visible.length === 0 && !loading && <div className="empty"><p>{filter ? "No matches in this folder." : "This folder is empty. Drop files here to upload."}</p></div>}
        {showing && <div ref={rows} style={long ? { paddingTop: draw.from * rowHeight, paddingBottom: (visible.length - draw.to) * rowHeight } : undefined}>{visible.slice(draw.from, draw.to).map((e, i) => (
          <div
            key={e.path}
            role="option"
            aria-selected={pickedSet.has(e.path)}
            aria-setsize={long ? visible.length : undefined}
            aria-posinset={long ? draw.from + i + 1 : undefined}
            className={`entry ${e.kind === "dir" ? "dir" : ""} ${e.hidden ? "hidden" : ""} ${pickedSet.has(e.path) ? "sel" : ""}`}
            onClick={(ev) => {
              if (dragged()) return;
              const range = ev.shiftKey, add = mod(ev);
              setPicked(pickOnClick(order, picked, anchor.current, e.path, { add, range }));
              if (!range) anchor.current = e.path;
              at.current = e.path;
            }}
            onDoubleClick={(ev) => !ev.shiftKey && !mod(ev) && void openEntry(e)}
            onPointerDown={ssh ? (ev) => !ev.shiftKey && !mod(ev) && startFileDrag(ev, pickedSet.has(e.path) && chosen.length > 1 ? `${chosen.length} items` : e.name, (pid) => { if (pid === s.profile.id) return; setCopyPid(pid); setCopyOf(pickedSet.has(e.path) ? chosen : [e]); }) : undefined}
          >
            {e.kind === "dir" ? <Folder size={15} color="var(--amber)" /> : e.kind === "symlink" ? <Link2 size={15} className="faint" /> : <FileText size={15} className="faint" />}
            <span className="n">{e.name}</span>
            <span className="s">{e.kind === "dir" ? (sizeOf.has(e.path) ? bytes(sizeOf.get(e.path)) : "") : bytes(e.size)}</span>
            <span className="t" title={e.mtime ? `Last changed ${new Date(e.mtime * 1000).toLocaleString()}` : undefined}>{fileDate(e.mtime)}</span>
            {/* Permissions, then this item's actions; the click doesn't select or open the row. */}
            <span className="entry-side" onClick={(ev) => ev.stopPropagation()} onDoubleClick={(ev) => ev.stopPropagation()}>
              {ssh && <span className="mode mono">{e.mode}</span>}
              <button className="row-btn" title="Rename" aria-label={`Rename ${e.name}`} onClick={() => setRename(e)}><Pencil size={13} /></button>
              {ssh && e.kind === "dir" && <button className="row-btn" title="Compare with a folder on a server" aria-label={`Compare ${e.name}`} onClick={() => setCompareDir(e)}><GitCompare size={13} /></button>}
              {ssh && <button className="row-btn" title="Permissions and owner" aria-label={`Permissions of ${e.name}`} onClick={() => setChmodOf(e)}><Lock size={13} /></button>}
              <button className="row-btn danger" title={ssh ? (isMac ? "Move to the trash (hold ⌥ to delete for good)" : "Move to the trash (hold Alt to delete for good)") : "Delete"} aria-label={`Delete ${e.name}`} onClick={(ev) => void remove([e], ev.altKey)}><Trash2 size={13} /></button>
            </span>
          </div>
        ))}</div>}
      </div>
      {chosen.length > 1 && (
        <div className="toolbar" style={{ borderTop: "1px solid var(--slate-4)", borderBottom: 0 }}>
          <span className="faint">{chosen.length} selected · {bytes(chosen.reduce((n, e) => n + (e.kind === "dir" ? sizeOf.get(e.path) ?? 0 : e.size), 0))}{chosen.some((e) => e.kind === "dir" && !sizeOf.has(e.path)) && " without folders"}</span>
          <span className="spacer" />
          <button className="icon-btn" title={`Copy (${KEYS.copy})`} aria-label="Copy" onClick={() => copyEntries(chosen)}><Copy size={14} /></button>
          <button className="icon-btn" title="Download" aria-label="Download" onClick={() => void downloadAll(chosen)}><Download size={14} /></button>
          {ssh && <button className="icon-btn" title="Send to another server" aria-label="Send to another server" onClick={() => setCopyOf(chosen)}><ArrowRightLeft size={14} /></button>}
          {ssh && <button className="icon-btn" title="Pack into one archive on the server" aria-label="Compress" disabled={!!archiveJob} onClick={() => setPacking(chosen)}><Archive size={14} /></button>}
          {chosen.length === 2 && chosen.every((e) => e.kind !== "dir") && <button className="icon-btn" title="Compare these two files" aria-label="Compare" onClick={() => setSides([side(chosen[0]), side(chosen[1])])}><GitCompare size={14} /></button>}
          <button className="icon-btn" title="Rename them all by a rule" aria-label="Rename" onClick={() => setRenameAll(chosen)}><Pencil size={14} /></button>
          <button className="icon-btn" title={ssh ? "Move to the trash" : "Delete"} aria-label="Delete" onClick={(ev) => void remove(chosen, ev.altKey)}><Trash2 size={14} /></button>
        </div>
      )}
      {selected && (
        <div className="toolbar" style={{ borderTop: "1px solid var(--slate-4)", borderBottom: 0 }}>
          {ssh ? <span className="mono faint" title="Owner:group, last modified">{selected.owner ?? selected.uid}:{selected.group ?? selected.gid} · {relativeTime(selected.mtime)}</span> : <span className="mono faint">{selected.kind === "dir" ? "Folder" : bytes(selected.size)} · {relativeTime(selected.mtime)}</span>}
          <span className="spacer" />
          {ssh && selected.kind !== "dir" && <button className="icon-btn" title="Quick look (Space)" aria-label="Quick look" onClick={() => setLooking(selected.path)}><Eye size={14} /></button>}
          {selected.kind !== "dir" && copied && !copied.dir && !copied.more?.length && !(copied.sid === sid && copied.path === selected.path) && sessionsNow[copied.sid] && !sessionsNow[copied.sid].lost && <button className="icon-btn" title={`Compare with ${copied.name}, the file you copied${copied.sid === sid ? "" : ` on ${copied.server}`}`} aria-label="Compare with the copied file" onClick={() => setSides([{ sid: copied.sid, path: copied.path, server: copied.server }, side(selected)])}><GitCompare size={14} /></button>}
          {ssh && <button className="icon-btn" title={`Duplicate (${KEYS.duplicate})`} aria-label="Duplicate" onClick={() => void duplicate([selected])}><CopyPlus size={14} /></button>}
          {ssh && selected.kind === "file" && isArchive(selected.name) && <button className="btn" style={{ height: 26 }} disabled={!!archiveJob} title="Unpack into a new folder here; nothing is overwritten" onClick={() => void unpack(selected)}><PackageOpen size={13} /> Unpack</button>}
          {ssh && !isArchive(selected.name) && <button className="btn" style={{ height: 26 }} disabled={!!archiveJob} title="Pack into a .tar.gz or .zip on the server" onClick={() => setPacking([selected])}><Archive size={13} /> Compress…</button>}
          {selected.kind !== "dir" && <button className="icon-btn" title="Download" aria-label="Download" onClick={() => download(selected)}><Download size={14} /></button>}
          {selected.kind === "dir" && ssh && <button className="btn" style={{ height: 26 }} disabled={!!folderJob} title="Download this folder as one .tar.gz archive" onClick={() => downloadFolder(selected)}><Download size={13} /> Download folder</button>}
        </div>
      )}
      {trashOpen && <CrashGuard name="Trash" layer onDismiss={() => setTrashOpen(false)}><TrashDialog sid={sid} onChanged={reload} onClose={() => setTrashOpen(false)} /></CrashGuard>}
      {renameAll && <CrashGuard name="Rename files" layer onDismiss={() => setRenameAll(null)}><RenameMany sid={sid} entries={renameAll} taken={entries.map((e) => e.name)} onClose={() => setRenameAll(null)} onDone={() => { setRenameAll(null); setSel(null); reload(); }} /></CrashGuard>}
      {sides && <CrashGuard name="Compare files" layer onDismiss={() => setSides(null)}><CompareFiles sides={sides} onClose={() => setSides(null)} /></CrashGuard>}
      {rename && (
        <NameDialog
          title={`Rename ${rename.name}`}
          initial={rename.name}
          action="Rename"
          onClose={() => setRename(null)}
          onSubmit={async (name) => {
            await api.rename(sid, rename.path, joinPath(parentPath(rename.path), name));
            setRename(null);
            load();
          }}
        />
      )}
      {newItem && (
        <NameDialog
          title={newItem === "file" ? "New file" : "New folder"}
          initial=""
          action="Create"
          onClose={() => setNewItem(null)}
          onSubmit={async (name) => {
            const path = joinPath(s.cwd, name);
            if (newItem === "file") await api.createFile(sid, path);
            else await api.mkdir(sid, path);
            setNewItem(null);
            await load();
            if (newItem === "file") openEntry({ path, name, kind: "file" } as FileEntry);
          }}
        />
      )}
      {compareDir && <CrashGuard name="Compare folders" layer onDismiss={() => setCompareDir(null)}><FolderCompareDialog s={s} dir={compareDir} onClose={() => setCompareDir(null)} /></CrashGuard>}
      {copyOf && <CopyDialog s={s} entries={copyOf} initialPid={copyPid} onClose={() => { setCopyOf(null); setCopyPid(null); }} />}
      {pickSend && <PickSourceDialog s={s} initial={selected} onClose={() => setPickSend(false)} onPick={(es) => { setPickSend(false); setCopyOf(es); }} />}
      {packing && <CompressDialog name={packing.length === 1 ? packing[0].name : baseName(s.cwd) || "files"} title={packing.length === 1 ? packing[0].name : `${packing.length} items`} taken={entries.map((e) => e.name)} onClose={() => setPacking(null)} onSubmit={(name) => void pack(packing, name)} />}
      {chmodOf && <PermissionsDialog sid={sid} entry={chmodOf} onClose={() => setChmodOf(null)} onDone={() => { setChmodOf(null); load(); }} />}
      {look && <CrashGuard name="Quick look" layer onDismiss={() => setLooking(null)}><QuickLook sid={sid} entry={look} onStep={lookNext} onOpen={() => { setLooking(null); void openFile(sid, look.path); }} onDownload={() => void download(look)} onClose={() => { setLooking(null); list.current?.focus(); }} /></CrashGuard>}
    </section>
  );
}

function NameDialog(p: { title: string; initial: string; action: string; onClose: () => void; onSubmit: (name: string) => Promise<void> }) {
  const [v, setV] = useState(p.initial);
  const [err, setErr] = useState<string | null>(null);
  const valid = v.trim() && !v.includes("/");
  const submit = async () => {
    if (!valid) return;
    try {
      await p.onSubmit(v.trim());
    } catch (e) {
      setErr(asApiError(e).message);
    }
  };
  return (
    <Modal title={p.title} onClose={p.onClose} footer={<><button className="btn" onClick={p.onClose}>Cancel</button><button className="btn primary" disabled={!valid} onClick={submit}>{p.action}</button></>}>
      {err && <div className="alert">{err}</div>}
      <input className="input mono" autoFocus value={v} onChange={(e) => setV(e.target.value)} onKeyDown={(e) => e.key === "Enter" && submit()} />
    </Modal>
  );
}

/**
 * Step one of "Send to server" when nothing is selected: choose the file or
 * folder on this server. Click selects, double-click (or the arrow) opens a
 * folder; "Next" goes on to the destination.
 */
function PickSourceDialog({ s, initial, onClose, onPick }: { s: SessionState; initial: FileEntry | null; onClose: () => void; onPick: (e: FileEntry[]) => void }) {
  const [dir, setDir] = useState(s.cwd);
  const [list, setList] = useState<FileEntry[] | null>(null);
  const [err, setErr] = useState<string | null>(null);
  // Chosen items, by path; they can come from different folders.
  const [chosen, setChosen] = useState<Map<string, FileEntry>>(() => new Map(initial ? [[initial.path, initial]] : []));
  useEffect(() => {
    let alive = true;
    setList(null);
    api.listDir(s.info.id, dir).then(
      (l) => alive && (setList(l.filter((f) => !f.hidden)), setErr(null)),
      (e) => alive && setErr(asApiError(e).message),
    );
    return () => { alive = false; };
  }, [dir]);
  const toggle = (f: FileEntry) => setChosen((m) => {
    const n = new Map(m);
    if (n.has(f.path)) n.delete(f.path);
    else n.set(f.path, f);
    return n;
  });
  const here = list ?? [];
  const allHere = here.length > 0 && here.every((f) => chosen.has(f.path));
  const up = parentPath(dir);
  return (
    <Modal
      title="Send to another server"
      subtitle={<>Step 1 of 2: choose what to send from <b>{s.profile.name}</b></>}
      onClose={onClose}
      footer={<>
        <span className="left faint">{chosen.size ? `${chosen.size} selected` : "Nothing selected"}</span>
        {chosen.size > 0 && <button className="btn ghost" onClick={() => setChosen(new Map())}>Clear</button>}
        <button className="btn" onClick={onClose}>Cancel</button>
        <button className="btn primary" disabled={chosen.size === 0} onClick={() => onPick([...chosen.values()])}>Next{chosen.size > 1 ? ` (${chosen.size})` : ""}</button>
      </>}
    >
      {err && <div className="alert">{err}</div>}
      <div className="pick-head">
        <div className="crumbs mono">
          {breadcrumbs(dir).map((b) => <button key={b.path} onClick={() => setDir(b.path)}>{b.name}</button>)}
        </div>
        {here.length > 0 && (
          <label className="check">
            <input type="checkbox" checked={allHere} onChange={() => setChosen((m) => {
              const n = new Map(m);
              for (const f of here) allHere ? n.delete(f.path) : n.set(f.path, f);
              return n;
            })} />
            <span>All here</span>
          </label>
        )}
      </div>
      <div className="folder-pick tall" role="listbox" aria-multiselectable="true" aria-label="Files and folders">
        {dir !== "/" && <button className="folder-row" onClick={() => setDir(up)}><FolderUp size={13} /> ..</button>}
        {!list && !err && <Skeleton rows={6} className="compact" />}
        {here.map((f) => (
          <div key={f.path} role="option" aria-selected={chosen.has(f.path)} className={`folder-row ${chosen.has(f.path) ? "on" : ""}`} onClick={() => toggle(f)} onDoubleClick={() => f.kind === "dir" && setDir(f.path)}>
            <input type="checkbox" checked={chosen.has(f.path)} onChange={() => toggle(f)} onClick={(e) => e.stopPropagation()} aria-label={`Send ${f.name}`} />
            {f.kind === "dir" ? <Folder size={13} /> : <FileText size={13} />}
            <span style={{ flex: 1, overflow: "hidden", textOverflow: "ellipsis" }}>{f.name}</span>
            <span className="faint">{f.kind === "dir" ? "folder" : bytes(f.size)}</span>
            {f.kind === "dir" && <button className="row-btn" title={`Open ${f.name}`} aria-label={`Open ${f.name}`} onClick={(e) => { e.stopPropagation(); setDir(f.path); }}><ChevronRight size={13} /></button>}
          </div>
        ))}
        {list?.length === 0 && <div className="faint" style={{ padding: "6px 8px" }}>This folder is empty</div>}
      </div>
      <p className="hint" style={{ marginTop: 8 }}>Tick one or more files and folders (a folder is sent with everything in it). Open a folder with › or a double-click; ticked items stay ticked when you move between folders.</p>
    </Modal>
  );
}

/**
 * Send a file or folder to another server: any saved SSH server, connected
 * here on the spot if it isn't yet. The copy is a job: it shows files and
 * bytes as they go, and keeps going if the dialog is closed.
 */
function CopyDialog({ s, entries, initialPid = null, onClose }: { s: SessionState; entries: FileEntry[]; initialPid?: string | null; onClose: () => void }) {
  const what = entries.length === 1 ? entries[0].name : `${entries.length} items`;
  const { sessions, profiles, connecting } = useStoreKeys("sessions", "profiles", "connecting");
  const key = `copy:${s.info.id}`;
  const job = useRunningJob(key);
  // Saved SSH servers other than this one; a connected one is used as it is.
  const candidates = profiles.filter((p) => (p.protocol ?? "sftp") === "sftp" && p.id !== s.profile.id);
  const sessionOf = (pid: string) => Object.values(sessions).find((o) => o.profile.id === pid && !o.lost);
  const firstConnected = candidates.find((p) => sessionOf(p.id));
  const [pid, setPid] = useState(candidates.find((p) => p.id === initialPid)?.id ?? firstConnected?.id ?? candidates[0]?.id ?? "");
  const dst = pid ? sessionOf(pid) : undefined;
  const [dir, setDir] = useState(dst?.cwd ?? "");
  const [folders, setFolders] = useState<string[] | null>(null);
  const [overwrite, setOverwrite] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const valid = !!dst && dir.startsWith("/");

  // The destination's folders, to click through instead of typing a path.
  useEffect(() => {
    if (!dst || !dir.startsWith("/")) return setFolders(null);
    let alive = true;
    const t = setTimeout(() => {
      api.listDir(dst.info.id, dir).then(
        (l) => alive && setFolders(l.filter((f) => f.kind === "dir").map((f) => f.name).sort()),
        () => alive && setFolders(null),
      );
    }, 250);
    return () => {
      alive = false;
      clearTimeout(t);
    };
  }, [dst?.info.id, dir]);

  async function connectTarget() {
    setErr(null);
    const here = s.info.id;
    await useStore.getState().connect(pid);
    // Connecting switches to the new server; stay here, in this dialog.
    useStore.setState({ active: here, globalView: null });
    const o = sessionOf(pid) ?? Object.values(useStore.getState().sessions).find((x) => x.profile.id === pid && !x.lost);
    if (o) setDir(o.cwd);
  }

  async function go() {
    if (!valid || !dst) return;
    setErr(null);
    const target = dst.info.id;
    try {
      // One job for all of them: one progress, one Stop.
      await runJob(
        async (p) => {
          const total = { files: 0, dirs: 0, bytes: 0, skipped: 0 };
          for (const entry of entries) {
            const rep = await keepGoing(() => api.copyBetween({ srcSessionId: s.info.id, srcPath: entry.path, dstSessionId: target, dstPath: joinPath(dir, entry.name), overwrite }, p), () => movedBy(key));
            total.files += rep.files;
            total.dirs += rep.dirs;
            total.bytes += rep.bytes;
            total.skipped += rep.skipped;
          }
          return total;
        },
        {
          key,
          title: `Sending ${what} to ${dst.profile.name}`,
          sid: s.info.id,
          quietHere: false,
          done: (rep) => `${what} sent to ${dst.profile.name}: ${rep.files} ${rep.files === 1 ? "file" : "files"}, ${bytes(rep.bytes)}${rep.skipped ? `, ${rep.skipped} links or special files skipped` : ""}`,
        },
      );
      // The other server's file list shows the new item the next time it's opened.
      useStore.getState().patch(target, { cwd: dir });
      onClose();
    } catch (e) {
      setErr(asApiError(e).message);
    }
  }

  const up = dir.replace(/\/[^/]+\/?$/, "") || "/";
  return (
    <Modal
      title={`Send ${what} to another server`}
      subtitle={<>From <b>{s.profile.name}</b> <span className="mono">{entries.length === 1 ? entries[0].path : entries.map((e) => e.name).join(", ")}</span></>}
      onClose={onClose}
      footer={<>
        <button className="btn" onClick={onClose}>{job ? "Continue in the background" : "Cancel"}</button>
        <button className="btn primary" disabled={!valid || !!job} onClick={go}>{job ? "Sending…" : "Send"}</button>
      </>}
    >
      {err && <div className="alert">{err}</div>}
      {job && <div style={{ marginBottom: 12 }}><JobProgress job={job} /></div>}
      {candidates.length === 0 ? (
        <p className="note">Add the other server first (the "+" in the sidebar), then come back here.</p>
      ) : (
        <div className="form">
          <label className="field">
            <span>To server</span>
            <select className="input" value={pid} disabled={!!job} onChange={(e) => { setPid(e.target.value); setDir(sessionOf(e.target.value)?.cwd ?? ""); }}>
              {candidates.map((p) => <option key={p.id} value={p.id}>{p.name}{sessionOf(p.id) ? "" : " (not connected)"}</option>)}
            </select>
          </label>
          {!dst ? (
            <div className="notice" style={{ margin: 0, display: "flex", alignItems: "center", gap: 10 }}>
              <span style={{ flex: 1 }}>Orbital connects to it first; you stay here.</span>
              <button className="btn primary" disabled={!!connecting[pid]} onClick={connectTarget}>{connecting[pid] ? "Connecting…" : "Connect"}</button>
            </div>
          ) : (
            <>
              <label className="field">
                <span>Into folder</span>
                <input className="input mono" value={dir} disabled={!!job} onChange={(e) => setDir(e.target.value)} />
              </label>
              {folders && !job && (
                <div className="folder-pick">
                  {dir !== "/" && <button className="folder-row" onClick={() => setDir(up)}><FolderUp size={13} /> ..</button>}
                  {folders.map((f) => (
                    <button key={f} className="folder-row" onClick={() => setDir(joinPath(dir, f))}><Folder size={13} /> {f}</button>
                  ))}
                  {folders.length === 0 && <div className="faint" style={{ padding: "6px 8px" }}>No folders here</div>}
                </div>
              )}
              <span className="hint">Arrives {entries.length === 1 ? "as" : "in"} <span className="mono">{valid ? (entries.length === 1 ? joinPath(dir, entries[0].name) : dir) : "…"}</span>. Files travel through this computer; the two servers don't connect to each other, and no keys or passwords are sent to either.</span>
              <label className="check">
                <input type="checkbox" checked={overwrite} disabled={!!job} onChange={(e) => setOverwrite(e.target.checked)} />
                <span>Replace what already exists there</span>
              </label>
            </>
          )}
        </div>
      )}
    </Modal>
  );
}

/** Lines found inside files, by file; a click opens the file at that line. */
function TextResults(p: { base: string; report: TextReport; text: string; matchCase: boolean; onOpen: (path: string, line: number) => void }) {
  const root = p.base === "/" ? "/" : p.base + "/";
  const files = byFile(p.report.matches);
  if (!files.length) return <div className="empty"><p>{p.report.timedOut ? "Nothing found in the files read so far. The search stopped because it took too long; try a smaller folder." : `No file here or below contains “${p.text}”.`}</p></div>;
  return (
    <>
      {files.map(([path, ms]) => (
        <div key={path} className="text-hits">
          <button className="text-file mono" title={path} onClick={() => p.onOpen(path, ms[0].line)}><FileText size={13} className="faint" /> <span>{path.startsWith(root) ? path.slice(root.length) : path}</span></button>
          {ms.map((m) => {
            const cut = splitMatch(m.text, p.text, p.matchCase);
            return (
              <button key={m.line} className="text-line mono" onClick={() => p.onOpen(path, m.line)}>
                <span className="faint">{m.line}</span>
                <span className="t">{cut ? <>{cut[0]}<mark>{cut[1]}</mark>{cut[2]}</> : m.text}</span>
              </button>
            );
          })}
        </div>
      ))}
      <div className="faint text-note">
        {p.report.timedOut ? "Stopped because it took too long, so some files weren't read. Try a smaller folder." : p.report.truncated ? "Showing the first 500 lines; search for more of the text to narrow it down." : "Up to 20 lines per file. Skipped: files over 4 MB, binary files, .git and node_modules."}
      </div>
    </>
  );
}

function CompressDialog(p: { name: string; title: string; taken: string[]; onClose: () => void; onSubmit: (name: string) => void }) {
  const [ending, setEnding] = useState<".tar.gz" | ".zip">(".tar.gz");
  const [name, setName] = useState(() => archiveName(p.name, ".tar.gz", p.taken));
  const pick = (e: ".tar.gz" | ".zip") => {
    // A name the user typed keeps its words; only the ending follows.
    setName(name === archiveName(p.name, ending, p.taken) ? archiveName(p.name, e, p.taken) : (name.endsWith(ending) ? name.slice(0, -ending.length) : name) + e);
    setEnding(e);
  };
  const n = name.trim();
  const full = n.endsWith(ending) ? n : n + ending;
  const bad = !n || n === ending ? "Give it a name." : n.includes("/") ? "A name can't contain /." : p.taken.includes(full) ? `${full} is already here.` : null;
  return (
    <Modal title={`Compress ${p.title}`} subtitle="The archive is made on the server, in this folder." onClose={p.onClose}
      footer={<><button className="btn" onClick={p.onClose}>Cancel</button><button className="btn primary" disabled={!!bad} onClick={() => p.onSubmit(full)}>Compress</button></>}>
      <div className="segmented archive-kind" aria-label="Format">
        <button className={ending === ".tar.gz" ? "on" : ""} onClick={() => pick(".tar.gz")}>.tar.gz</button>
        <button className={ending === ".zip" ? "on" : ""} onClick={() => pick(".zip")}>.zip</button>
      </div>
      <input className="input mono" style={{ marginTop: 10 }} autoFocus aria-label="Archive name" value={name} onChange={(e) => setName(e.target.value)} onKeyDown={(e) => e.key === "Enter" && !bad && p.onSubmit(full)} />
      <p className="faint" style={{ marginBottom: 0 }}>{bad ?? (ending === ".zip" ? "Needs zip on the server. Only you can read the archive until you change its permissions." : "Only you can read the archive until you change its permissions.")}</p>
    </Modal>
  );
}

function PermissionsDialog(p: { sid: string; entry: FileEntry; onClose: () => void; onDone: () => void }) {
  const { sid, entry } = p;
  const wasOwner = String(entry.owner ?? entry.uid ?? ""), wasGroup = String(entry.group ?? entry.gid ?? "");
  const [mode, setMode] = useState(entry.modeOctal);
  const [owner, setOwner] = useState(wasOwner);
  const [group, setGroup] = useState(wasGroup);
  const [deep, setDeep] = useState(false);
  const [names, setNames] = useState<{ users: string[]; groups: string[] }>({ users: [], groups: [] });
  const [err, setErr] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    // SFTP gives numbers; show the names they stand for, unless the user is already typing.
    api.listUsers(sid).then((r) => {
      setNames({ users: r.users.map((u) => u.name), groups: r.groups.map((g) => g.name) });
      const u = r.users.find((x) => String(x.uid) === wasOwner)?.name;
      const g = r.groups.find((x) => String(x.gid) === wasGroup)?.name;
      if (u) setOwner((v) => (v === wasOwner ? u : v));
      if (g) setGroup((v) => (v === wasGroup ? g : v));
      setKnown({ owner: u ?? wasOwner, group: g ?? wasGroup });
    }).catch(() => {});
  }, []);
  const [known, setKnown] = useState({ owner: wasOwner, group: wasGroup });
  const isDir = entry.kind === "dir";
  const newOwner = owner.trim() !== known.owner && owner.trim() !== wasOwner ? owner.trim() : null;
  const newGroup = group.trim() !== known.group && group.trim() !== wasGroup ? group.trim() : null;
  // "Everything inside" with the same names still means: give the contents these too.
  const o = newOwner ?? (deep ? owner.trim() : null), g = newGroup ?? (deep ? group.trim() : null);
  const empty = !owner.trim() || !group.trim();

  async function apply() {
    setBusy(true);
    setErr(null);
    try {
      // Permissions first: after giving a file away, only root could change them.
      if (mode !== entry.modeOctal) await api.chmod(sid, entry.path, mode);
      if (o || g) {
        const r = await withSafetyOverride(async (force) => { await api.chown(sid, entry.path, o, g, isDir && deep, force); return true; }, "the owner wasn't changed");
        if (!r) return;
      }
      p.onDone();
    } catch (e) {
      setErr(asApiError(e).message);
    } finally {
      setBusy(false);
    }
  }

  const bits: [string, number][] = [["Read", 4], ["Write", 2], ["Execute", 1]];
  const who: [string, number][] = [["Owner", 6], ["Group", 3], ["Others", 0]];
  return (
    <Modal
      title={`Permissions for ${entry.name}`}
      onClose={p.onClose}
      footer={<><span className="mono left faint">{octal(mode)}</span><button className="btn" onClick={p.onClose}>Cancel</button><button className="btn primary" disabled={busy || empty} onClick={() => void apply()}>{busy ? "Applying…" : "Apply"}</button></>}
    >
      {err && <div className="alert">{err}</div>}
      <table className="table">
        <thead><tr><th /><th>Read</th><th>Write</th><th>Execute</th></tr></thead>
        <tbody>
          {who.map(([w, shift]) => (
            <tr key={w}>
              <td>{w}</td>
              {bits.map(([b, v]) => {
                const bit = v << shift;
                return <td key={b}><input type="checkbox" aria-label={`${w} ${b}`} style={{ accentColor: "var(--amber)" }} checked={(mode & bit) !== 0} onChange={(e) => setMode(e.target.checked ? mode | bit : mode & ~bit)} /></td>;
              })}
            </tr>
          ))}
        </tbody>
      </table>
      <div className="owner-row">
        <label>Owner<input className="input mono" list="owner-users" value={owner} onChange={(e) => setOwner(e.target.value)} /></label>
        <label>Group<input className="input mono" list="owner-groups" value={group} onChange={(e) => setGroup(e.target.value)} /></label>
        <datalist id="owner-users">{names.users.map((n) => <option key={n} value={n} />)}</datalist>
        <datalist id="owner-groups">{names.groups.map((n) => <option key={n} value={n} />)}</datalist>
      </div>
      {isDir && <label className="check owner-deep"><input type="checkbox" checked={deep} onChange={(e) => setDeep(e.target.checked)} /> Owner and group for everything inside too</label>}
    </Modal>
  );
}

// ---------------------------------------------------------------- editor
export function EditorPane({ s }: { s: SessionState }) {
  const { patch, toast } = useStoreKeys("patch", "toast");
  const monacoTheme = useEditorTheme();
  const editorPrefs = useSettings();
  const sid = s.info.id;
  const file = s.files.find((f) => f.path === s.activeFile) ?? null;
  const [review, setReview] = useState<OpenFile | null>(null);
  const [versions, setVersions] = useState<OpenFile | null>(null);
  const [comparing, setComparing] = useState<OpenFile | null>(null);
  const saveRef = useRef<() => void>(() => {});

  const update = (path: string, p: Partial<OpenFile>) =>
    patch(sid, (cur) => ({ files: cur.files.map((f) => (f.path === path ? { ...f, ...p } : f)) }));

  async function close(f: OpenFile) {
    if (f.content !== f.original) {
      const ok = await confirm({ title: `Discard changes to ${baseName(f.path)}?`, body: "Your unsaved edits will be lost.", confirmLabel: "Discard", danger: true });
      if (!ok) return;
    }
    patch(sid, (cur) => {
      const files = cur.files.filter((x) => x.path !== f.path);
      return { files, activeFile: cur.activeFile === f.path ? files[files.length - 1]?.path ?? null : cur.activeFile };
    });
  }

  async function reload(f: OpenFile) {
    const fc = await api.readFile(sid, f.path);
    update(f.path, { content: fc.content, original: fc.content, mtime: fc.mtime, writable: fc.writable });
  }

  /** ⌘S: plain files save straight away; configs and root-owned files go through review. */
  async function save(f: OpenFile, force = false) {
    if (f.content === f.original) return;
    if (f.validator || !f.writable) return setReview(f);
    try {
      const mtime = await api.writeFile(sid, f.path, f.content, force ? null : f.mtime);
      update(f.path, { original: f.content, mtime });
      toast({ kind: "success", title: `Saved ${baseName(f.path)}` });
    } catch (e) {
      const err = asApiError(e);
      if (err.kind === "Conflict") {
        const ok = await confirm({
          title: `${baseName(f.path)} changed on the server`,
          body: "Someone else modified this file after you opened it. Overwrite their changes with yours?",
          confirmLabel: "Overwrite",
          danger: true,
        });
        if (ok) save(f, true);
      } else if (err.kind === "PermissionDenied") {
        update(f.path, { writable: false });
        setReview({ ...f, writable: false });
      } else toast({ kind: "error", title: "Save failed", body: err.message });
    }
  }
  saveRef.current = () => file && save(file);

  // A line to go to (a search result): when the editor opens, or in the one already open.
  const editorRef = useRef<Parameters<OnMount>[0] | null>(null);
  const goto = useStore((x) => x.gotoLine);
  const reveal = () => {
    const g = useStore.getState().gotoLine, ed = editorRef.current;
    if (!g || !ed || g.sid !== sid || g.path !== file?.path || !ed.getModel()?.uri.path.endsWith(g.path)) return;
    useStore.setState({ gotoLine: null });
    const line = Math.min(g.line, ed.getModel()!.getLineCount());
    ed.setSelection({ startLineNumber: line, startColumn: 1, endLineNumber: line, endColumn: ed.getModel()!.getLineMaxColumn(line) });
    ed.revealLineInCenter(line);
    ed.focus();
  };
  useEffect(reveal, [goto, file?.path]);

  const onMount: OnMount = (editor, monaco) => {
    editorRef.current = editor;
    editor.onDidDispose(() => { if (editorRef.current === editor) editorRef.current = null; });
    reveal();
    editor.addCommand(monaco.KeyMod.CtrlCmd | monaco.KeyCode.KeyS, () => saveRef.current());
  };

  if (!file) {
    return (
      <section className="editor">
        <PaneClose />
        <div className="empty">
          <div>
            <FileText size={28} />
            <h3>Open a file to edit it here</h3>
            {isSsh(s) ? <p>Double-click a file. Config files like nginx, sshd and sudoers are checked before they go live, and the previous version is kept as a backup.</p> : <p>Double-click a text file to edit it. Saving replaces the file; there are no server-side checks or backups on this kind of connection.</p>}
          </div>
        </div>
      </section>
    );
  }

  const dirty = file.content !== file.original;
  return (
    <section className="editor" aria-label="Editor">
      <div className="file-tabs" role="tablist">
        {s.files.map((f) => (
          <div key={f.path} role="tab" aria-selected={f.path === file.path} className={`file-tab ${f.path === file.path ? "on" : ""}`} onClick={() => patch(sid, { activeFile: f.path })} title={f.path}>
            {baseName(f.path)}
            {f.content !== f.original ? <span className="dirty" aria-label="Unsaved" /> : null}
            <button className="icon-btn" style={{ width: 20, height: 20 }} aria-label={`Close ${baseName(f.path)}`} onClick={(e) => { e.stopPropagation(); close(f); }}><X size={12} /></button>
          </div>
        ))}
      </div>
      <div className="editor-bar">
        <span className="mono faint selectable" style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>{file.path}</span>
        {!file.writable && <span className="badge amber"><Lock size={11} /> Needs sudo to save</span>}
        {file.validator && <span className="badge ok"><ShieldCheck size={11} /> Checked by {file.validator.name}</span>}
        <span style={{ flex: 1 }} />
        <button className="btn ghost explain-btn" title="Ask an AI about this file, or the part you selected. No API key needed." onClick={() => {
          const ed = editorRef.current, sel = ed?.getSelection();
          askAboutFile(sid, file.path, file.content, sel && ed?.getModel() ? ed.getModel()!.getValueInRange(sel) : "", ed?.getPosition()?.lineNumber ?? 1);
        }}><Sparkles size={13} /> Ask AI</button>
        {isSsh(s) && <button className="icon-btn" title="Earlier versions (backups made by safe save)" aria-label="Earlier versions" onClick={() => setVersions(file)}><History size={14} /></button>}
        <button className="icon-btn" title="Compare with the same file on another server (or another file)" aria-label="Compare with another server" onClick={() => setComparing(file)}><GitCompare size={14} /></button>
        <button className="icon-btn" title="Reload from server" aria-label="Reload from server" onClick={() => reload(file)}><RefreshCw size={14} /></button>
        <button className="btn primary" disabled={!dirty} onClick={() => save(file)}><Save size={14} /> {file.validator || !file.writable ? "Review & save" : "Save"}</button>
      </div>
      <div style={{ flex: 1, minHeight: 0 }}>
        <Editor
          key={file.path}
          theme={monacoTheme}
          path={`${sid}${file.path}`}
          language={languageFor(file.path)}
          value={file.content}
          onChange={(v) => update(file.path, { content: v ?? "" })}
          onMount={onMount}
          options={{
            fontFamily: codeFont(), fontSize: editorPrefs.editorFontSize, lineHeight: Math.round(editorPrefs.editorFontSize * 1.55),
            minimap: { enabled: editorPrefs.editorMinimap }, wordWrap: editorPrefs.editorWordWrap ? "on" : "off",
            renderWhitespace: editorPrefs.editorWhitespace ?? "boundary", tabSize: editorPrefs.editorTabSize ?? 4, scrollBeyondLastLine: false, smoothScrolling: true, padding: { top: 10 },
            automaticLayout: true, bracketPairColorization: { enabled: true }, stickyScroll: { enabled: true },
          }}
        />
      </div>
      {comparing && <CompareDialog s={s} file={comparing} onClose={() => setComparing(null)} />}
      {versions && <VersionsDialog s={s} file={versions} onClose={() => setVersions(null)} onRestored={async () => { const f = versions; setVersions(null); await reload(f); }} />}
      {review && <SaveReview s={s} file={review} onClose={() => setReview(null)} onSaved={(rep) => {
        update(review.path, { original: review.content, mtime: rep.newMtime, writable: review.writable });
        setReview(null);
      }} />}
    </section>
  );
}

function SaveReview({ s, file, onClose, onSaved }: { s: SessionState; file: OpenFile; onClose: () => void; onSaved: (r: SafeWriteReport) => void }) {
  const toast = useStore((x) => x.toast);
  const monacoTheme = useEditorTheme();
  const [validate, setValidate] = useState(!!file.validator);
  const [sudo, setSudo] = useState(!file.writable);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<{ title: string; output: string } | null>(null);
  // Dispose diff models ourselves, after detaching them (avoids Monaco's
  // "TextModel got disposed before DiffEditorWidget model got reset").
  const diffRef = useRef<Parameters<DiffOnMount>[0] | null>(null);
  useEffect(() => () => {
    const ed = diffRef.current;
    const m = ed?.getModel();
    ed?.setModel(null);
    m?.original.dispose();
    m?.modified.dispose();
  }, []);

  async function go() {
    setBusy(true);
    setFailure(null);
    try {
      const rep = await api.safeWrite({ sessionId: s.info.id, path: file.path, content: file.content, validate, privileged: sudo, expectedMtime: file.mtime });
      onSaved(rep);
      toast({
        kind: "success",
        title: `Saved ${baseName(file.path)}`,
        body: [rep.validator && `${rep.validator} check passed`, rep.backupPath && `Backup: ${rep.backupPath}`].filter(Boolean).join("\n"),
        action: rep.suggestedReload
          ? {
              label: `Reload ${rep.suggestedReload.replace(".service", "")}`,
              run: () =>
                api.serviceAction(s.info.id, rep.suggestedReload!, "reload")
                  .then(() => toast({ kind: "success", title: `Reloaded ${rep.suggestedReload}` }))
                  .catch((e) => toast({ kind: "error", title: "Reload failed", body: asApiError(e).message })),
            }
          : undefined,
      });
    } catch (e) {
      const err = asApiError(e);
      if (err.kind === "ValidationFailed") setFailure({ title: `${err.data.validator} rejected the change — the server still has the old version`, output: err.data.output });
      else if (err.kind === "Conflict") setFailure({ title: "The file changed on the server after you opened it. Reload it and reapply your edits.", output: "" });
      else setFailure({ title: "Save failed", output: err.message });
    } finally {
      setBusy(false);
    }
  }

  return (
    <Modal
      wide
      title={`Review changes to ${baseName(file.path)}`}
      subtitle={<span className="mono">{file.path}</span>}
      onClose={onClose}
      footer={
        <>
          <div className="left" style={{ display: "flex", gap: 18 }}>
            {file.validator && (
              <label className="check"><input type="checkbox" checked={validate} onChange={(e) => setValidate(e.target.checked)} /><span>Check with <span className="mono">{file.validator.command.replace(/\{(file|path)\}/g, baseName(file.path)) || "JSON parser"}</span></span></label>
            )}
            <label className="check"><input type="checkbox" checked={sudo} disabled={!s.info.elevation} onChange={(e) => setSudo(e.target.checked)} /><span>Save as root (sudo)</span></label>
          </div>
          <button className="btn" title="Ask an AI whether this change is right. No API key needed." onClick={() => askAboutChange(s.info.id, file.path, file.original, file.content, null)}><Sparkles size={13} /> Ask AI</button>
          <button className="btn" onClick={onClose}>Keep editing</button>
          <button className="btn primary" disabled={busy} onClick={go}><Save size={14} /> {busy ? "Saving…" : "Save to server"}</button>
        </>
      }
    >
      {failure && (
        <div className="alert">
          <b>{failure.title}</b>
          {failure.output && <pre className="output" style={{ marginTop: 8 }}>{failure.output}</pre>}
          {failure.output && <button className="btn" style={{ marginTop: 8 }} onClick={() => askAboutChange(s.info.id, file.path, file.original, file.content, failure.output)}><Sparkles size={13} /> Ask AI what is wrong</button>}
        </div>
      )}
      <div style={{ height: "52vh", border: "1px solid var(--slate-4)", borderRadius: 6, overflow: "hidden" }}>
        <DiffEditor
          theme={monacoTheme}
          original={file.original}
          modified={file.content}
          language={languageFor(file.path)}
          keepCurrentOriginalModel
          keepCurrentModifiedModel
          onMount={(ed) => (diffRef.current = ed)}
          options={{ readOnly: true, renderSideBySide: true, minimap: { enabled: false }, fontFamily: codeFont(), fontSize: 12.5, automaticLayout: true, scrollBeyondLastLine: false }}
        />
      </div>
      <p className="faint" style={{ margin: 0 }}>
        The current file is backed up next to it as <span className="mono">{baseName(file.path)}.orbital-bak-…</span> (last 5 kept).
        {validate && file.validator?.stage === "postInstall" && " If the check fails, the backup is restored automatically."}
      </p>
    </Modal>
  );
}

/** "orbital-bak-20261117093000" → a local date (backups are named in UTC). */
function backupDate(name: string): Date | null {
  const m = name.match(/\.(?:orbital|outpost)-bak-(\d{4})(\d{2})(\d{2})(\d{2})(\d{2})(\d{2})$/);
  return m ? new Date(Date.UTC(+m[1], +m[2] - 1, +m[3], +m[4], +m[5], +m[6])) : null;
}

/** Earlier versions of a config file, kept by safe save: compare one with the editor and put it back. */
function VersionsDialog({ s, file, onClose, onRestored }: { s: SessionState; file: OpenFile; onClose: () => void; onRestored: () => void }) {
  const toast = useStore((x) => x.toast);
  const monacoTheme = useEditorTheme();
  const sid = s.info.id;
  const [privileged, setPrivileged] = useState(!file.writable);
  const [list, setList] = useState<string[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [sel, setSel] = useState<string | null>(null);
  const [content, setContent] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const diffRef = useRef<Parameters<DiffOnMount>[0] | null>(null);
  useEffect(() => () => {
    const ed = diffRef.current;
    const m = ed?.getModel();
    ed?.setModel(null);
    m?.original.dispose();
    m?.modified.dispose();
  }, []);

  useEffect(() => {
    api.listBackups(sid, file.path, privileged)
      .then((l) => { setList(l); setSel(l[0] ?? null); })
      .catch((e) => setError(asApiError(e).message));
  }, [privileged]);
  useEffect(() => {
    if (!sel) return;
    setContent(null);
    api.readBackup(sid, file.path, sel, privileged).then(setContent).catch((e) => {
      const err = asApiError(e);
      // Backups keep the original's permissions; root-only ones need sudo to read.
      if (!privileged && err.kind !== "InvalidInput" && s.info.elevation) setPrivileged(true);
      else setError(err.message);
    });
  }, [sel, privileged]);

  async function restore() {
    if (!sel) return;
    const when = backupDate(sel);
    const dirty = file.content !== file.original;
    const ok = await confirm({
      title: `Restore the version from ${when ? when.toLocaleString() : baseName(sel)}?`,
      body: `It goes through safe save: ${file.validator ? `checked by ${file.validator.name}, and ` : ""}the current version is kept as a backup, so you can undo this.${dirty ? " Your unsaved edits in the editor are discarded." : ""}`,
      confirmLabel: "Restore",
    });
    if (!ok) return;
    setBusy(true);
    try {
      const rep = await api.restoreBackup(sid, file.path, sel, privileged);
      toast({ kind: "success", title: `Restored ${baseName(file.path)}`, body: rep.suggestedReload ? `Reload ${rep.suggestedReload} to apply it.` : rep.validatorOutput ? `${rep.validator}: ${rep.validatorOutput.split("\n")[0]}` : undefined });
      onRestored();
    } catch (e) {
      const err = asApiError(e);
      toast({ kind: "error", title: "The version wasn't restored", body: err.data?.output ?? err.message });
    } finally {
      setBusy(false);
    }
  }

  return (
    <Modal title={`Earlier versions of ${baseName(file.path)}`} wide onClose={onClose}
      subtitle={<span className="mono">{file.path}</span>}
      footer={<><button className="btn" onClick={onClose}>Close</button><button className="btn primary" disabled={!sel || content === null || busy} onClick={restore}><RotateCcw size={13} /> {busy ? "Restoring…" : "Restore this version"}</button></>}>
      {error && <div className="notice bad-text" style={{ margin: 0 }}>{error}</div>}
      {list && list.length === 0 && <p className="muted" style={{ margin: 0 }}>No earlier versions yet. Each save through "Review & save" keeps the previous version (the last 5).</p>}
      {list && list.length > 0 && (
        <div className="versions">
          <div className="versions-list">
            {list.map((b) => {
              const d = backupDate(b);
              return (
                <button key={b} className={`nav-item ${sel === b ? "on" : ""}`} onClick={() => setSel(b)} title={b}>
                  <History size={13} />
                  <span className="grow">{d ? d.toLocaleString([], { dateStyle: "medium", timeStyle: "short" }) : baseName(b)}<small>{d ? relativeTime(Math.floor(d.getTime() / 1000)) : ""}</small></span>
                </button>
              );
            })}
          </div>
          <div className="versions-diff">
            <div className="versions-labels"><span>That version</span><span>Now in the editor</span></div>
            {content === null
              ? <Skeleton rows={10} />
              : <DiffEditor theme={monacoTheme} original={content} modified={file.content} language={languageFor(file.path)} keepCurrentOriginalModel keepCurrentModifiedModel
                  onMount={(ed) => (diffRef.current = ed)}
                  options={{ readOnly: true, renderSideBySide: true, useInlineViewWhenSpaceIsLimited: false, minimap: { enabled: false }, fontFamily: codeFont(), fontSize: 12.5, automaticLayout: true, scrollBeyondLastLine: false }} />}
          </div>
        </div>
      )}
    </Modal>
  );
}

/** Bookmarked folders for a server (per profile, on this computer). */
function useBookmarks(profileId: string): [string[], (m: string[]) => void] {
  const key = `orbital.bookmarks.${profileId}`;
  const [marks, setMarks] = useState<string[]>(() => {
    try {
      return JSON.parse(localStorage.getItem(key) ?? "[]");
    } catch {
      return [];
    }
  });
  const save = (m: string[]) => {
    setMarks(m);
    try {
      localStorage.setItem(key, JSON.stringify(m));
    } catch {
      /* private mode: bookmarks last until the app closes */
    }
  };
  return [marks, save];
}

/**
 * Compare the open file with the same path on another connected server (or
 * another path, on any server): configuration drift at a glance. Read-only;
 * the right side is what's on the other server now.
 */
function CompareDialog({ s, file, onClose }: { s: SessionState; file: OpenFile; onClose: () => void }) {
  const monacoTheme = useEditorTheme();
  const sessions = useStore((x) => x.sessions);
  const others = Object.values(sessions).filter((x) => !x.lost);
  const [target, setTarget] = useState(others.find((x) => x.info.id !== s.info.id)?.info.id ?? s.info.id);
  const [path, setPath] = useState(file.path);
  const [content, setContent] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const diffRef = useRef<Parameters<DiffOnMount>[0] | null>(null);
  useEffect(() => () => {
    const ed = diffRef.current;
    const m = ed?.getModel();
    ed?.setModel(null);
    m?.original.dispose();
    m?.modified.dispose();
  }, []);
  const load = async () => {
    setContent(null);
    setError(null);
    try {
      setContent((await api.readFile(target, path.trim())).content);
    } catch (e) {
      setError(asApiError(e).message);
    }
  };
  useEffect(() => { void load(); }, []);
  const there = sessions[target]?.profile.name ?? "the other server";
  const same = content !== null && content === file.content;
  return (
    <Modal title={`Compare ${file.path.split("/").pop()}`} subtitle="Left: this file in the editor. Right: the file on the server you choose, as it is now." wide onClose={onClose}>
      <div className="compare">
        <div className="compare-pick">
          <select className="input" value={target} onChange={(e) => setTarget(e.target.value)}>
            {others.map((x) => <option key={x.info.id} value={x.info.id}>{x.profile.name}{x.info.id === s.info.id ? " (this server)" : ""}</option>)}
          </select>
          <input className="input mono" value={path} onChange={(e) => setPath(e.target.value)} onKeyDown={(e) => e.key === "Enter" && void load()} spellCheck={false} />
          <button className="btn" onClick={() => void load()}>Compare</button>
        </div>
        {error && <div className="alert">{error}</div>}
        {same && <div className="faint compare-same">The two files are identical.</div>}
        <div className="versions-labels"><span>{s.profile.name}: {file.path}{file.content !== file.original ? " (unsaved edits)" : ""}</span><span>{there}: {path}</span></div>
        <div className="compare-diff">
          {content === null && !error
            ? <div className="empty"><p>Reading it from {there}…</p></div>
            : content !== null && <DiffEditor theme={monacoTheme} original={file.content} modified={content} language={languageFor(file.path)} keepCurrentOriginalModel keepCurrentModifiedModel
                onMount={(ed) => (diffRef.current = ed)}
                options={{ readOnly: true, renderSideBySide: true, useInlineViewWhenSpaceIsLimited: false, minimap: { enabled: false }, fontFamily: codeFont(), fontSize: 12.5, automaticLayout: true, scrollBeyondLastLine: false }} />}
        </div>
      </div>
    </Modal>
  );
}

/** Which files two folders (here and on any connected server) don't share, or hold in different sizes. */
function FolderCompareDialog({ s, dir, onClose }: { s: SessionState; dir: FileEntry; onClose: () => void }) {
  const sessions = useStore((x) => x.sessions);
  const others = Object.values(sessions).filter((x) => !x.lost && isSsh(x));
  const [target, setTarget] = useState(others.find((x) => x.info.id !== s.info.id)?.info.id ?? s.info.id);
  const [path, setPath] = useState(dir.path);
  const [res, setRes] = useState<FolderDiff | null>(null);
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const run = async () => {
    setBusy(true); setErr(null); setRes(null);
    try { setRes(await api.compareFolders(s.info.id, dir.path, target, path.trim())); }
    catch (e) { setErr(asApiError(e).message); }
    finally { setBusy(false); }
  };
  const list = (title: string, rows: { path: string; note: string }[]) => rows.length > 0 && (
    <div className="field">
      <span>{title} <span className="faint">({rows.length})</span></span>
      <div className="cmp-list mono">{rows.slice(0, 200).map((r) => <div key={r.path}><span>{r.path}</span><span className="faint">{r.note}</span></div>)}{rows.length > 200 && <div className="faint">…and {rows.length - 200} more</div>}</div>
    </div>
  );
  const here = s.profile.name;
  const there = sessions[target]?.profile.name ?? "";
  return (
    <Modal title={`Compare ${dir.name}`} subtitle="Files by name and size; nothing is changed." onClose={onClose}
      footer={<><button className="btn" onClick={onClose}>Close</button><button className="btn primary" disabled={busy || !path.startsWith("/")} onClick={run}>{busy ? "Comparing…" : "Compare"}</button></>}>
      <div className="route-form">
        <div className="field-row">
          <label className="field"><span>Other server</span>
            <select className="input" value={target} onChange={(e) => setTarget(e.target.value)}>
              {others.map((o) => <option key={o.info.id} value={o.info.id}>{o.profile.name}</option>)}
            </select></label>
          <label className="field grow"><span>Its folder</span><input className="input mono" value={path} onChange={(e) => setPath(e.target.value)} /></label>
        </div>
        {err && <div className="alert">{err}</div>}
        {res && (
          <>
            <p>{res.same} files match{res.onlyA.length + res.onlyB.length + res.differ.length === 0 ? ": the folders are the same." : "."}</p>
            {res.truncated && <p className="hint">Very large folders: only the first 20,000 files of each were compared.</p>}
            {list(`Only on ${here}`, res.onlyA.map((r) => ({ path: r.path, note: bytes(r.size) })))}
            {list(`Only on ${there}`, res.onlyB.map((r) => ({ path: r.path, note: bytes(r.size) })))}
            {list("Different size", res.differ.map((r) => ({ path: r.path, note: `${bytes(r.aSize)} → ${bytes(r.bSize)}` })))}
          </>
        )}
      </div>
    </Modal>
  );
}
