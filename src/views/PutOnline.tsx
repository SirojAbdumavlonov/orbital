import { AlertTriangle, Check, CheckCircle2, ChevronDown, ChevronRight, Copy, ExternalLink, FolderOpen, GitBranch, Globe, KeyRound, Loader2, Plus, Sparkles, Trash2, Wand2, XCircle } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Modal } from "../components/ui";
import { JobProgress } from "../components/JobProgress";
import { api, asApiError, DeployEvent, ProjectKey, ProjectPlan, ProjectStarted, ProjectWay } from "../lib/api";
import { askAbout } from "../lib/askAbout";
import { isProgressLine } from "../lib/installProgress";
import { runJob, useRunningJob } from "../lib/jobs";
import { openLocalPort } from "../lib/links";
import { canGenerate, cleanName, failHints, firstValue, isOnePage, isSecret, looksLikeRepo, missing, projectName, randomSecret, toSpec } from "../lib/putOnline";
import { useStore, useStoreKeys } from "../store";
import { tr } from "../i18n/translate";
import { forward } from "./TunnelsView";

const STEPS = ["Your code", "Settings", "Start", "Online"] as const;
type Step = 0 | 1 | 2 | 3;
interface LiveStep { name: string; state: "running" | "ok" | "failed" }
interface Row { name: string; value: string; example: string; known: boolean }

const clean = (e: unknown) => asApiError(e).message.replace(/^Invalid input: /, "");

/**
 * "Put my project online": the code (a repository or a folder here), what
 * Orbital made of it, the build and start, and the way to a domain.
 */
export function PutOnlineDialog({ sid }: { sid: string }) {
  const { setPutOnline, setNewWebsite, detectTools, openTool } = useStoreKeys("setPutOnline", "setNewWebsite", "detectTools", "openTool");
  const s = useStore((x) => x.sessions[sid]);
  const [step, setStep] = useState<Step>(0);
  const [problem, setProblem] = useState<string | null>(null);

  // ----- the code -----
  const [from, setFrom] = useState<"git" | "folder">("git");
  const [url, setUrl] = useState("");
  const [branch, setBranch] = useState("");
  const [folder, setFolder] = useState("");
  const [typedName, setTypedName] = useState<string | null>(null);
  const [key, setKey] = useState<ProjectKey | null>(null);
  const [refused, setRefused] = useState(false);
  const [busy, setBusy] = useState(false);
  const [copied, setCopied] = useState(false);
  const source = from === "git" ? url : folder;
  const name = cleanName(typedName ?? projectName(source));
  const local = from === "folder" ? folder : null;
  const fetching = useRunningJob(`put-online:${sid}:fetch`);

  // ----- what it is, and the settings -----
  const [plan, setPlan] = useState<ProjectPlan | null>(null);
  const [unknown, setUnknown] = useState<string | null>(null);
  const [sub, setSub] = useState("");
  const [folders, setFolders] = useState<string[]>([]);
  const [pick, setPick] = useState(0);
  const [ways, setWays] = useState<ProjectWay[]>([]);
  const [rows, setRows] = useState<Row[]>([]);
  const [show, setShow] = useState(false);
  const [details, setDetails] = useState(false);
  const [swap, setSwap] = useState(true);
  const way = ways[pick] as ProjectWay | undefined;
  const edit = (p: Partial<ProjectWay>) => setWays((l) => l.map((w, i) => (i === pick ? { ...w, ...p } : w)));
  const setRow = (i: number, p: Partial<Row>) => setRows((l) => l.map((r, j) => (j === i ? { ...r, ...p } : r)));

  // ----- the run -----
  const [steps, setSteps] = useState<LiveStep[]>([]);
  const [output, setOutput] = useState("");
  const [running, setRunning] = useState(false);
  const [result, setResult] = useState<ProjectStarted | null>(null);
  const out = useRef<HTMLPreElement>(null);
  useEffect(() => { if (out.current) out.current.scrollTop = out.current.scrollHeight; }, [output]);

  const close = () => setPutOnline(null);

  async function chooseFolder() {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const p = await open({ directory: true, title: "Choose the project's folder" }).catch(() => null);
    if (typeof p === "string") setFolder(p);
  }

  async function read(inside: string) {
    const r = await api.projectRead(sid, name, inside, local);
    setSub(inside);
    if (!inside) setFolders(r.plan.folders);
    setPlan(r.plan);
    setUnknown(r.unknown);
    setWays(r.plan.ways);
    setPick(0);
    setDetails(r.plan.ways[0]?.kind === "service" && !r.plan.ways[0].start);
    setRows(r.plan.settings.map((x) => ({ name: x.name, value: firstValue(x), example: x.example, known: true })));
  }

  const getCode = () => runJob((p) => api.projectFetch(sid, { name, url: from === "git" ? url : null, branch: from === "git" && branch.trim() ? branch.trim() : null, withKey: from === "git" && !!key, folder: local }, p), {
    key: `put-online:${sid}:fetch`, title: `Getting ${name}`, sid, done: (x) => (x.key ? "The repository needs a key" : "The code is on the server"),
  });

  /** The mistake was in the code and is fixed there: get it again, keep the settings. */
  async function againWithNewCode() {
    setBusy(true);
    setProblem(null);
    try {
      await getCode();
      await start();
    } catch (e) {
      setProblem(clean(e));
    } finally {
      setBusy(false);
    }
  }

  async function fetchCode() {
    setBusy(true);
    setProblem(null);
    setRefused(false);
    try {
      const r = await getCode();
      if (r.key) {
        setRefused(!!key);
        setKey(r.key);
        return;
      }
      await read("");
      setResult(null);
      setStep(1);
    } catch (e) {
      setProblem(clean(e));
    } finally {
      setBusy(false);
    }
  }

  async function changeFolder(inside: string) {
    setBusy(true);
    setProblem(null);
    try {
      await read(inside);
    } catch (e) {
      setProblem(clean(e));
    } finally {
      setBusy(false);
    }
  }

  async function start() {
    if (!way || !plan) return;
    setStep(2);
    setProblem(null);
    setResult(null);
    setSteps([]);
    setOutput("");
    setRunning(true);
    const spec = toSpec({ name, sub, way, swapMb: swap ? plan.swapMb : null, env: rows.map((r) => [r.name.trim(), r.value]), branch: local ? null : plan.branch, folder: local });
    try {
      const r = await runJob((p) => api.projectStart(sid, spec, (ev: DeployEvent) => {
        if (ev.type === "step") { setSteps((x) => [...x, { name: ev.name, state: "running" }]); p({ type: "step", text: ev.name }); }
        else if (ev.type === "output") {
          const text = ev.text.split("\n").filter((l) => !isProgressLine(l)).join("\n");
          setOutput((o) => (o + text).slice(-200_000));
        } else if (ev.type === "stepEnd") setSteps((x) => x.map((st, i) => (i === x.length - 1 ? { ...st, state: ev.ok ? "ok" : "failed" } : st)));
      }), { key: `put-online:${sid}:start`, title: `Starting ${name}`, sid, done: (x) => (x.ok ? `${name} is running` : { failed: `${name} isn't running yet` }) });
      setResult(r);
      if (r.ok) setStep(3);
      void detectTools(sid);
    } catch (e) {
      setProblem(clean(e));
    } finally {
      setRunning(false);
    }
  }

  // ----- online -----
  const hasNginx = !!s?.tools?.some((t) => t.id === "nginx");
  const [preparing, setPreparing] = useState(false);
  async function connectDomain() {
    setPreparing(true);
    setProblem(null);
    try {
      for (const [id, title] of [["nginx", "nginx"], ["certbot", "Certbot"]]) {
        if (!useStore.getState().sessions[sid]?.tools?.some((t) => t.id === id)) {
          await runJob((p) => api.installSoftware(sid, id, false, p), { key: `install:${sid}:${id}`, title: `Installing ${title}`, sid, done: () => `${title} is installed` });
        }
      }
      await detectTools(sid);
      close();
      openTool(sid, "nginx");
      setNewWebsite(sid, result?.root ? undefined : result?.port ?? undefined, result?.root ?? undefined, !!way && isOnePage(way.title));
    } catch (e) {
      const err = asApiError(e);
      setProblem(err.data?.output ?? err.message);
    } finally {
      setPreparing(false);
    }
  }
  async function openNow() {
    const t = s && result?.port ? await forward(s, result.port) : null;
    if (t) void openLocalPort(t.localPort);
  }

  const stop = way ? missing(way) : null;
  const empty = rows.filter((r) => r.known && !r.value).length;
  const failed = step === 2 && !running && (problem !== null || result?.ok === false);
  const hints = result && !result.ok && way ? failHints(result.output, way.kind) : [];
  const installing = useRunningJob(`install:${sid}:nginx`) ?? null;

  const footer = (() => {
    if (step === 0) return <><button className="btn" onClick={close}>Cancel</button>
      <button className="btn primary" disabled={busy || !name || (from === "git" ? !looksLikeRepo(url) : !folder)} onClick={fetchCode}>{busy ? "Getting the code…" : key && from === "git" ? "I've added the key" : "Next"}</button></>;
    if (step === 1) return <><button className="btn" disabled={busy} onClick={() => setStep(0)}>Back</button><span className="spacer" />
      <button className="btn primary" disabled={busy || !way || !!stop} title={stop ?? undefined} onClick={start}>{way?.kind === "pages" ? "Build the pages" : "Build and start"}</button></>;
    if (step === 2) return <>{failed && <button className="btn" onClick={() => setStep(1)}>Change the settings</button>}<span className="spacer" />
      {failed ? <><button className="btn" disabled={busy} onClick={() => void againWithNewCode()} title="For when you fixed something in the code itself">{busy ? "Getting the code…" : "Get the new code and try again"}</button><button className="btn primary" disabled={busy} onClick={start}>Try again</button></> : <button className="btn" onClick={close} title="It carries on; you get a message when it's done">Close and carry on</button>}</>;
    const pages = !!result?.root;
    const portless = !pages && !result?.port;
    return <><button className="btn" onClick={() => { close(); openTool(sid, "deploy"); }}>{portless ? "Done" : "Later"}</button><span className="spacer" />
      {!pages && !portless && <button className="btn" onClick={() => void openNow()}><ExternalLink size={13} /> Open it now</button>}
      {!portless && <button className="btn primary" disabled={preparing} onClick={connectDomain}><Globe size={13} /> {preparing ? "Preparing…" : "Connect a domain…"}</button>}</>;
  })();

  return (
    <Modal title={step > 0 ? `Put ${name} online` : "Put my project online"} wide subtitle={`On ${s?.profile.name ?? "this server"}. Node.js, Python, plain pages, or anything with a Dockerfile.`} onClose={close} keepOnOutsideClick footer={footer}>
      <ol className="wizard-steps">
        {STEPS.map((label, i) => (
          <li key={label} className={`${i === step ? "on" : ""} ${i < step || (step === 3 && i === 3) ? "done" : ""}`} aria-current={i === step ? "step" : undefined}>
            <span className="wizard-num">{i < step || (step === 3 && i === 3) ? <Check size={11} /> : i + 1}</span>{label}
          </li>
        ))}
      </ol>

      {step === 0 && (
        <div className="form">
          <div className="segmented" style={{ alignSelf: "flex-start" }}>
            <button className={from === "git" ? "on" : ""} onClick={() => { setFrom("git"); setProblem(null); }}><GitBranch size={13} /> From GitHub or GitLab</button>
            <button className={from === "folder" ? "on" : ""} onClick={() => { setFrom("folder"); setProblem(null); }}><FolderOpen size={13} /> A folder on this computer</button>
          </div>
          {from === "git" ? (
            <div className="row2" style={{ gridTemplateColumns: "3fr 1fr" }}>
              <label className="field"><span>The repository's address</span>
                <input className="input mono" autoFocus value={url} onChange={(e) => { setUrl(e.target.value); setKey(null); }} placeholder="https://github.com/you/my-shop" spellCheck={false} />
              </label>
              <label className="field"><span>Branch (optional)</span>
                <input className="input mono" value={branch} onChange={(e) => setBranch(e.target.value)} placeholder="main" spellCheck={false} />
              </label>
            </div>
          ) : (
            <div className="field"><span>The project's folder</span>
              <div className="put-folder">
                <input className="input mono" value={folder} onChange={(e) => setFolder(e.target.value)} placeholder="~/code/my-shop" aria-label="The project's folder" spellCheck={false} />
                <button className="btn" onClick={() => void chooseFolder()}>Choose…</button>
              </div>
              <small className="hint">Packages (node_modules, .venv) and git history are left out. Values from its .env are shown to you first, never copied unseen.</small>
            </div>
          )}
          {source && (
            <label className="field"><span>Name</span>
              <input className="input mono" style={{ maxWidth: 260 }} value={typedName ?? name} onChange={(e) => setTypedName(e.target.value)} spellCheck={false} />
              <small className="hint">{name ? <>The code goes to <span className="mono">/srv/{name}</span>. Git is installed if it's missing.</> : "Lowercase letters, digits and -"}</small>
            </label>
          )}
          {from === "git" && key && (
            <div className="notice put-key">
              <div><KeyRound size={14} /> <b>{refused ? "The repository still doesn't accept the key" : "This repository is private (or the address is wrong)"}</b></div>
              <p>Add this key to the repository as a deploy key. It can only read this one repository, and its secret half stays on your server. Leave "Allow write access" off.</p>
              <pre className="mono">{key.public}</pre>
              <div className="put-actions">
                <button className="btn" onClick={() => { void navigator.clipboard?.writeText(key.public); setCopied(true); setTimeout(() => setCopied(false), 1500); }}>{copied ? <Check size={13} /> : <Copy size={13} />} {copied ? "Copied" : "Copy the key"}</button>
                {key.page && <a className="btn" href={key.page} target="_blank" rel="noreferrer"><ExternalLink size={13} /> Open the repository's key page</a>}
              </div>
            </div>
          )}
          {fetching && <JobProgress job={fetching} />}
        </div>
      )}

      {step === 1 && plan && (
        <div className="form">
          {folders.length > 0 && (
            <label className="field"><span>Which part of the project?</span>
              <select className="input mono" style={{ maxWidth: 320 }} value={sub} disabled={busy} onChange={(e) => void changeFolder(e.target.value)}>
                <option value="">The whole project</option>
                {[...new Set([...folders, ...(sub ? [sub, ...plan.folders.map((f) => `${sub}/${f}`)] : [])])].map((f) => <option key={f} value={f}>{f}</option>)}
              </select>
              <small className="hint">A website and its API in two folders are two projects: put each one online under its own name.</small>
            </label>
          )}
          {unknown && <div className="alert">{unknown}</div>}
          {ways.length > 1 && (
            <div className="field"><span>How to run it</span>
              <div className="segmented" style={{ alignSelf: "flex-start" }}>{ways.map((w, i) => <button key={i} className={i === pick ? "on" : ""} onClick={() => setPick(i)}>{w.title}</button>)}</div>
            </div>
          )}
          {way && <>
            <div className="put-what">
              <CheckCircle2 size={16} className="ok-text" />
              <div>
                <b>{way.title}</b>
                <div className="faint">{way.kind === "pages" ? "Ready-made pages, served by nginx." : way.kind === "service" ? "Kept running as a service: it starts with the server and comes back if it stops." : "Runs in Docker and comes back if it stops."}</div>
                {way.needs.length > 0 && <div className="faint">Installed first: {way.needs.map((n) => tr(n.title)).join("; ")}</div>}
                {way.kind === "service" && plan.user === "root" && <div className="warn-text">It runs as root, because you connect as root. A user of its own is safer.</div>}
              </div>
            </div>
            {way.blocker && <div className="alert">{way.blocker}</div>}
            {way.warnings.map((w) => <div key={w} className="notice warn-notice"><AlertTriangle size={14} /> <span>{w}</span></div>)}
            {plan.envTracked && <div className="notice warn-notice"><AlertTriangle size={14} /> <span>The repository contains its .env file. Anyone who can read the repository can read those values: remove it there and change the passwords.</span></div>}

            <div className="field">
              <span className="put-head">Settings <span className="faint">(the project's .env file)</span><span className="spacer" />
                {rows.some((r) => isSecret(r.name)) && <button className="link" onClick={() => setShow(!show)}>{show ? "Hide values" : "Show values"}</button>}
              </span>
              {rows.map((r, i) => (
                <div key={i} className="env-row put-env">
                  <input className="input mono" value={r.name} readOnly={r.known} placeholder="NAME" aria-label="Setting" spellCheck={false} onChange={(e) => setRow(i, { name: e.target.value })} />
                  <input className="input mono" type={show || !isSecret(r.name) ? "text" : "password"} autoComplete="off" value={r.value} placeholder={r.example || "value"} aria-label={`Value of ${r.name}`} spellCheck={false} onChange={(e) => setRow(i, { value: e.target.value })} />
                  {canGenerate(r.name) && !r.value
                    ? <button className="btn" title="A new random secret" onClick={() => setRow(i, { value: randomSecret() })}><Wand2 size={13} /> Generate</button>
                    : <button className="icon-btn" aria-label="Remove setting" title="Remove" onClick={() => setRows(rows.filter((_, j) => j !== i))}><Trash2 size={13} /></button>}
                </div>
              ))}
              <button className="btn ghost" style={{ alignSelf: "flex-start" }} onClick={() => setRows([...rows, { name: "", value: "", example: "", known: false }])}><Plus size={13} /> Add a setting</button>
              <small className="hint">{empty > 0 ? `${empty} of them are empty and won't be set. That's fine for optional ones.` : rows.length ? "Saved on the server in a file only you and root can read." : "None found in the code. Add one if the project needs it, for example a database address."}</small>
            </div>

            {plan.swapMb && (
              <label className="check"><input type="checkbox" checked={swap} onChange={(e) => setSwap(e.target.checked)} />
                <span>Add {plan.swapMb} MB of swap first. Only {plan.memoryMb} MB of memory is free, and a build may need more.</span></label>
            )}
            {!plan.swapMb && plan.memoryMb !== null && <div className="notice warn-notice"><AlertTriangle size={14} /> <span>Only {plan.memoryMb} MB of memory is free. The build may be stopped halfway.</span></div>}

            <div>
              <button className="link put-details" aria-expanded={details} onClick={() => setDetails(!details)}>{details ? <ChevronDown size={13} /> : <ChevronRight size={13} />} Details: commands and port</button>
              {details && (
                <div className="form" style={{ marginTop: 8 }}>
                  <label className="field"><span>Build commands <span className="faint">(one per line)</span></span>
                    <textarea className="input mono" rows={Math.min(8, Math.max(2, way.build.split("\n").length))} value={way.build} spellCheck={false} onChange={(e) => edit({ build: e.target.value })} /></label>
                  {way.kind === "service" && <label className="field"><span>Start command</span>
                    <input className="input mono" value={way.start} spellCheck={false} placeholder="node server.js" onChange={(e) => edit({ start: e.target.value })} /></label>}
                  {way.kind === "pages" && <label className="field"><span>Folder with the finished pages</span>
                    <input className="input mono" value={way.output} spellCheck={false} placeholder="dist" onChange={(e) => edit({ output: e.target.value })} /></label>}
                  {(way.kind === "service" || way.kind === "docker") && (
                    <div className="row2" style={{ gridTemplateColumns: "1fr 1fr" }}>
                      <label className="field"><span>Port on the server</span>
                        <input className="input mono" inputMode="numeric" value={way.port ?? ""} onChange={(e) => edit({ port: Number(e.target.value.replace(/\D/g, "")) || null })} />
                        {way.kind === "service" && <small className="hint">Given to the program as PORT. Empty for a program nobody connects to, like a bot.</small>}</label>
                      {way.kind === "docker" && <label className="field"><span>Port inside the container</span>
                        <input className="input mono" inputMode="numeric" value={way.innerPort ?? ""} onChange={(e) => edit({ innerPort: Number(e.target.value.replace(/\D/g, "")) || null })} /></label>}
                    </div>
                  )}
                </div>
              )}
            </div>
            {stop && !way.blocker && <small className="hint bad-text">{stop}</small>}
          </>}
        </div>
      )}

      {step === 2 && (
        <div className="form">
          {hints.length > 0 && (
            <div className="alert put-failed">
              <b>{result?.appId ? "It was built, but it doesn't run yet" : `Stopped at: ${result?.failed ?? ""}`}</b>
              <ul>{hints.map((h) => <li key={h}>{h}</li>)}</ul>
              <button className="btn" onClick={() => askAbout(sid, { kind: "log", name, facts: [["Project", way?.title ?? ""], ["Stopped at", result?.failed ?? ""], ["Build commands", way?.build ?? ""], ["Start command", way?.start ?? ""]], log: result?.output ?? "" })}><Sparkles size={13} /> Ask AI</button>
            </div>
          )}
          <div className="deploy-run" style={{ margin: 0 }}>
            <ol className="deploy-steps">
              {steps.map((st, i) => (
                <li key={i} className={st.state}>
                  {st.state === "running" ? <Loader2 size={13} className="spin" /> : st.state === "ok" ? <CheckCircle2 size={13} /> : <XCircle size={13} />}
                  <span title={st.name}>{st.name.replace(/^PATH=\S+ /, "")}</span>
                </li>
              ))}
            </ol>
            <pre className="deploy-output" ref={out}>{output || " "}</pre>
          </div>
          {running && <small className="hint">The first build can take a few minutes.</small>}
        </div>
      )}

      {step === 3 && result && (
        <div className="put-done">
          <CheckCircle2 size={36} className="ok-text" />
          <h3>{result.root ? "The pages are ready" : `${name} is running`}</h3>
          <p>{result.root ? "Connect a domain and nginx shows them to everyone."
            : result.port ? "So far only you can open it. Connect a domain to show it to everyone, with HTTPS."
            : "It works in the background and restarts by itself."}</p>
          {result.moved && <p className="faint">It listens on port {result.port}, its own choice, so Orbital uses that one.</p>}
          {result.http !== null && result.http >= 400 && <p className="warn-text">Its front page answers with HTTP {result.http}. {result.http >= 500 ? "Something inside it fails: look at its logs." : "That can be normal, for an API for example."}</p>}
          {result.open && <p className="warn-text">It also listens for the whole internet on port {result.port}. Turn on the firewall, or have it listen on 127.0.0.1.</p>}
          <p className="faint">{local ? "Changed something? Deploy copies the folder again, builds and restarts it." : "Pushed something new? Deploy gets it, builds and restarts it."}</p>
          {!hasNginx && (result.root || result.port) && <p className="faint">nginx and Certbot are installed when you connect a domain.</p>}
          {installing && <JobProgress job={installing} />}
        </div>
      )}
      {problem && <div className="alert" style={{ whiteSpace: "pre-wrap", marginTop: 12 }}>{problem}</div>}
    </Modal>
  );
}
