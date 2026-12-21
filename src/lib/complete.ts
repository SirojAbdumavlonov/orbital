// IDE-style completion for the terminal: a list at the cursor of what could
// come next (commands, subcommands, options, file paths, and lines from
// history), each with a few words on what it is. It only ever types the rest
// of the word or line; Enter stays the user's. Pure; tested.
import { nextSteps, type SuggestContext } from "./suggest";

export type CompletionKind = "command" | "subcommand" | "option" | "folder" | "file" | "history" | "next";

export interface Completion {
  /** What the row shows. */
  label: string;
  /** What gets typed at the cursor. */
  insert: string;
  kind: CompletionKind;
  detail?: string;
}

export const MAX_COMPLETIONS = 8;

type Words = Record<string, string>;

const COMMANDS: Words = {
  apt: "Install and update packages", cat: "Print a file", cd: "Change folder", chmod: "Change permissions", chown: "Change owner",
  cp: "Copy files", crontab: "Scheduled jobs", curl: "Fetch a URL", df: "Free disk space", dmesg: "Kernel messages",
  docker: "Containers", du: "Size of folders", find: "Search for files", free: "Memory in use", git: "Version control",
  grep: "Search inside files", head: "First lines of a file", htop: "Live processes", journalctl: "System logs", kill: "Stop a process",
  less: "Read a file page by page", ln: "Make a link", ls: "List a folder", mkdir: "Make a folder", mv: "Move or rename",
  nano: "Edit a file", nginx: "Web server", ps: "Running processes", reboot: "Restart the server", rm: "Delete files",
  rsync: "Copy changes only", scp: "Copy over SSH", ssh: "Open another server", sudo: "Run as root", systemctl: "Services",
  tail: "Last lines of a file", tar: "Pack and unpack archives", top: "Live processes", ufw: "Firewall", unzip: "Unpack a zip",
  vim: "Edit a file", wget: "Download a file", certbot: "HTTPS certificates", ss: "Open connections and ports", uname: "System name",
};

const SUB: Record<string, Words> = {
  git: { status: "What changed", pull: "Fetch and merge", push: "Send commits", add: "Stage files", commit: "Record staged changes", checkout: "Switch branch or restore", branch: "List or make branches", log: "History", diff: "Show changes", clone: "Copy a repository", fetch: "Fetch without merging", stash: "Put changes aside" },
  docker: { ps: "Running containers", logs: "A container's output", exec: "Run inside a container", images: "Local images", pull: "Download an image", run: "Start a new container", stop: "Stop a container", start: "Start a container", restart: "Restart a container", rm: "Delete a container", rmi: "Delete an image", compose: "Several containers together", stats: "Live resource use", inspect: "All details", volume: "Volumes", network: "Networks", system: "Disk use and cleanup" },
  "docker compose": { up: "Create and start", down: "Stop and remove", ps: "What is running", logs: "Output of the services", restart: "Restart services", pull: "Download new images", build: "Build images", exec: "Run inside a service" },
  systemctl: { status: "Is it running", start: "Start a unit", stop: "Stop a unit", restart: "Restart a unit", reload: "Re-read its configuration", enable: "Start at boot", disable: "Don't start at boot", "daemon-reload": "Re-read unit files", "list-units": "Loaded units", "list-timers": "Scheduled units", cat: "Show a unit file" },
  apt: { update: "Refresh package lists", upgrade: "Install updates", install: "Add a package", remove: "Remove a package", autoremove: "Remove what nothing needs", search: "Find a package", show: "Package details", list: "List packages" },
  ufw: { status: "Rules and state", allow: "Open a port", deny: "Block", delete: "Remove a rule", enable: "Turn on", disable: "Turn off", reload: "Re-read rules" },
  certbot: { certificates: "What you have", renew: "Renew due certificates", certonly: "Get a certificate only", delete: "Remove a certificate" },
};

const OPTIONS: Record<string, Words> = {
  ls: { "-la": "All files, with details", "-lh": "Details, readable sizes", "-lt": "Newest first" },
  df: { "-h": "Readable sizes", "-i": "Inodes" },
  du: { "-sh": "Total of each, readable", "--max-depth=1": "One level down" },
  grep: { "-r": "Through folders", "-i": "Ignore case", "-n": "Line numbers", "-v": "Lines that don't match" },
  tail: { "-f": "Follow new lines", "-n": "How many lines" },
  journalctl: { "-u": "One service", "-f": "Follow", "-n": "How many lines", "--since": "From a time", "-p": "By priority", "--no-pager": "Print and leave" },
  rm: { "-r": "Folders too", "-f": "Don't ask", "-i": "Ask first" },
  nginx: { "-t": "Test the configuration", "-T": "Show the whole configuration", "-s": "Send a signal" },
  tar: { "-xzf": "Unpack .tar.gz", "-czf": "Pack .tar.gz", "-tzf": "List contents" },
  ss: { "-tlnp": "Listening TCP ports" },
  ps: { aux: "Every process", "-ef": "Every process, full" },
  "docker ps": { "-a": "Stopped ones too" },
  "docker logs": { "-f": "Follow", "--tail": "Last lines only", "--since": "From a time" },
  "docker exec": { "-it": "Interactive shell" },
  "docker compose up": { "-d": "In the background", "--build": "Build first" },
  "docker compose logs": { "-f": "Follow", "--tail": "Last lines only" },
  "apt install": { "-y": "Don't ask" },
  "git log": { "--oneline": "One line each", "-p": "With changes" },
  chmod: { "-R": "Everything inside" },
  cp: { "-r": "Folders too", "-a": "Keep everything" },
};

/** The command the cursor is in: after the last |, && or ;, without a leading sudo. */
function segment(line: string): { words: string[]; token: string } {
  const last = line.split(/\|\||&&|[|;]/).pop() ?? "";
  const parts = last.replace(/^\s+/, "").split(/\s+/);
  const token = parts.pop() ?? "";
  if (parts[0] === "sudo") parts.shift();
  return { words: parts, token };
}

/** The folder to list and the name typed so far, when the word at the cursor is an absolute path. */
export function pathQuery(line: string): { dir: string; prefix: string } | null {
  const { token } = segment(line);
  if (!token.startsWith("/") || /["'\\$*?]/.test(token)) return null;
  const cut = token.lastIndexOf("/");
  return { dir: token.slice(0, cut) || "/", prefix: token.slice(cut + 1) };
}

export function complete(line: string, ctx: SuggestContext, entries: { name: string; folder: boolean }[] = []): Completion[] {
  // A leading space keeps a command out of history; keep quiet then too.
  if (!line.trim() || line.startsWith(" ")) return [];
  const out: Completion[] = [];
  const seen = new Set<string>();
  const add = (label: string, typed: string, kind: CompletionKind, detail?: string) => {
    if (!label.startsWith(typed) || label === typed) return;
    const insert = label.slice(typed.length);
    if (seen.has(insert)) return;
    seen.add(insert);
    out.push({ label, insert, kind, detail });
  };
  const { words, token } = segment(line);
  const path = pathQuery(line);
  if (path) {
    const hidden = path.prefix.startsWith(".");
    for (const e of entries) {
      if (e.name.startsWith(".") && !hidden) continue;
      add(e.folder ? `${e.name}/` : e.name, path.prefix, e.folder ? "folder" : "file");
    }
  } else if (!words.length) {
    if (token) for (const [name, what] of Object.entries(COMMANDS)) add(name, token, "command", what);
  } else {
    const head = words.filter((w) => !w.startsWith("-"));
    const key = head[0] === "docker" && head[1] === "compose" ? head.slice(0, 2).join(" ") : head[0];
    if (token.startsWith("-") || key === "ps") {
      const opts = OPTIONS[head.slice(0, 3).join(" ")] ?? OPTIONS[head.slice(0, 2).join(" ")] ?? OPTIONS[key];
      for (const [name, what] of Object.entries(opts ?? {})) add(name, token, "option", what);
    } else if (words.length === (key === "docker compose" ? 2 : 1)) {
      for (const [name, what] of Object.entries(SUB[key] ?? {})) add(name, token, "subcommand", what);
    }
  }
  // Whole lines from before, after the word-by-word ones.
  const words_ = out.length;
  nextSteps(ctx.session[ctx.session.length - 1]).forEach((c) => add(c, line, "next", "Usual next step"));
  [...ctx.session].reverse().forEach((c) => add(c, line, "history", "Typed here"));
  ctx.history.forEach((c) => add(c, line, "history", "From history"));
  return [...out.slice(0, Math.min(words_, 5)), ...out.slice(words_)].slice(0, MAX_COMPLETIONS);
}
