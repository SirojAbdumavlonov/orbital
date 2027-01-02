import type { ProjectKind, ProjectSetting, ProjectSpec, ProjectWay } from "./api";

// "Put my project online": the pure parts of the window (views/PutOnline.tsx).

/** A name for the project from its address or folder: "https://github.com/you/My_Shop.git" → "my-shop". */
export function projectName(from: string): string {
  const last = from.trim().replace(/[?#].*$/, "").replace(/(\/-)?\/(tree|blob)\/.*$/, "").replace(/[\\/]+$/, "").replace(/\.git$/, "").split(/[\\/:]/).pop() ?? "";
  return cleanName(last);
}

/** What the engine takes as a name: lowercase letters, digits and -. */
export function cleanName(s: string): string {
  return s.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+/, "").slice(0, 40).replace(/-+$/, "");
}

/** Does it look like something git can fetch? The engine checks properly. */
export const looksLikeRepo = (s: string) => /^(https?:\/\/)?[\w.-]+\.[a-z]{2,}(:\d+)?\/[^\s/]+\/[^\s]+$/i.test(s.trim()) || /^[\w.-]+@[\w.-]+:[^\s]+$/.test(s.trim());

const SECRET = /(SECRET|PASSW|TOKEN|_KEY$|^KEY$|SALT|PRIVATE|CREDENTIAL|_DSN$|_URI$|_URL$)/;
/** A value to hide on the screen. An address can hold a password too. */
export const isSecret = (name: string) => SECRET.test(name.toUpperCase());

/** A secret of the project's own, which may be any random text; not one another company gave out. */
export function canGenerate(name: string): boolean {
  const n = name.toUpperCase();
  return /(SECRET|SALT|APP_KEY|ENCRYPTION_KEY|SIGNING_KEY)/.test(n) && !/(API|CLIENT|STRIPE|AWS|S3|GITHUB|GITLAB|GOOGLE|FACEBOOK|TWITTER|DISCORD|TELEGRAM|SLACK|OPENAI|ANTHROPIC|PAYPAL|WEBHOOK|ACCESS|CAPTCHA|OAUTH|CLOUDINARY|TWILIO)/.test(n);
}

/** 48 random characters that need no quoting anywhere. */
export function randomSecret(): string {
  const abc = "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
  const out: string[] = [];
  while (out.length < 48) {
    // Bytes past the last whole multiple are left out, or some letters would come more often.
    for (const b of crypto.getRandomValues(new Uint8Array(64))) if (b < 228 && out.length < 48) out.push(abc[b % abc.length]);
  }
  return out.join("");
}

const PLACEHOLDER = /(your|example|xxx|change.?me|replace|insert|<|>|\.\.\.|^(todo|secret|password|token)$)/i;

/** What a setting's field starts with: this computer's own value, or an example that could be real. */
export function firstValue(s: ProjectSetting): string {
  if (s.value) return s.value;
  return s.example && !PLACEHOLDER.test(s.example) && !isSecret(s.name) ? s.example : "";
}

/** Frameworks whose pages make up their own addresses in the browser. */
export const isOnePage = (title: string) => ["React", "Vue", "Svelte", "Vite", "Angular"].includes(title);

/** The filled-in form as what the engine starts. Settings left empty aren't sent. */
export function toSpec(a: { name: string; sub: string; way: ProjectWay; swapMb: number | null; env: [string, string][]; branch: string | null; folder: string | null }): ProjectSpec {
  const w = a.way;
  return {
    name: a.name, sub: a.sub, kind: w.kind, build: w.build, start: w.start, port: w.port, innerPort: w.innerPort, output: w.output, node: w.node,
    needs: w.needs.map((n) => n.id), swapMb: a.swapMb, env: a.env.filter(([k, v]) => k.trim() && v !== ""), branch: a.branch, localFolder: a.folder,
  };
}

/** Why Start can't be pressed yet, or null. */
export function missing(w: ProjectWay): string | null {
  const ok = (p: number | null) => p !== null && Number.isInteger(p) && p >= 1024 && p <= 65535;
  if (w.blocker) return w.blocker;
  if (w.kind === "service" && !w.start.trim()) return "Type the command that starts the project.";
  if (w.kind === "service" && w.port !== null && !ok(w.port)) return "The port is a number from 1024 to 65535.";
  if (w.kind === "docker" && (!ok(w.port) || !w.innerPort)) return "Give both ports: on the server and inside the container.";
  return null;
}

/** What a failed build or start most likely means and what to do, from what it printed. Most likely first. */
export function failHints(output: string, kind: ProjectKind): string[] {
  const hints: string[] = [];
  const has = (re: RegExp) => re.test(output);
  if (has(/EADDRINUSE|address already in use|port is already allocated/i)) hints.push("Another program already uses that port. Choose another one under Details.");
  if (has(/heap out of memory|cannot allocate memory|out of memory|^Killed$|signal 9|exit code:? 137|SIGKILL/im)) hints.push("The server ran out of memory. Add swap in the settings, or use a server with more memory.");
  if (has(/no space left on device|ENOSPC/i)) hints.push("The disk is full. The Cleanup tab shows what can go.");
  if (has(/package-lock\.json.*in sync|can only install packages when|frozen-lockfile|lockfile.*(out of date|outdated|not up to date)/i)) hints.push("The lock file doesn't match package.json. Run the install on your computer, send the changed lock file, and try again.");
  const key = output.match(/KeyError: '([A-Z][A-Z0-9_]+)'/)?.[1];
  if (key || has(/(missing|required|undefined|invalid).{0,60}(env|environment|variable|setting)|(env|environment).{0,40}(missing|required|not set|undefined)|is not set|must be set/i)) hints.push("A setting of the project seems to be missing. Look for its name in the output and add it under Settings.");
  if (has(/ECONNREFUSED|connection refused|could not connect to server|can't connect to|ENOTFOUND|getaddrinfo|could not translate host name/i)) hints.push("It can't reach something it needs, often its database. Is that running on this server, and is its address in Settings right?");
  if (has(/access denied for user|password authentication failed|authentication failed for/i)) hints.push("The database refused the name or password in Settings.");
  if (has(/No module named|ModuleNotFoundError|ImportError/)) hints.push("A Python package is missing. Add it to requirements.txt.");
  else if (has(/Cannot find module|ERR_MODULE_NOT_FOUND|MODULE_NOT_FOUND/)) hints.push("A file or package wasn't found. Check the start command, and that the package is in package.json under dependencies.");
  if (has(/Failed building wheel|pg_config|command 'gcc'|gcc: not found|make: not found|node-gyp|No acceptable C compiler/i)) hints.push("A package has to be compiled, and the compiler isn't installed. On Ubuntu or Debian run: sudo apt-get install build-essential python3-dev libpq-dev");
  if (has(/EBADENGINE|Unsupported engine|requires Node|The engine "node" is incompatible|requires a different Python/i)) hints.push("The project needs another version of Node.js or Python. Write the version into .nvmrc or engines, or use a Dockerfile.");
  if (has(/doesn't listen on any port/)) hints.push("The program runs but nobody can reach it. It should listen on the port in the PORT variable. If it isn't a website (a bot, for example), clear the port under Details.");
  if (has(/There is no index\.html/)) hints.push("The pages weren't found. Under Details, type the folder your build writes them to.");
  if (has(/command not found|: not found$/im)) hints.push("A command wasn't found. Check the commands under Details for a typo.");
  if (!hints.length) hints.push(kind === "pages" ? "Read the last lines of the output: the cause is usually there." : "Read the last lines it printed: the cause is usually there.");
  return hints.slice(0, 3);
}
