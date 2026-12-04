// Lists the English texts the interface shows, as the keys translation looks up
// (src/i18n/translate.ts), and says how many each language is missing.
//
//   node scripts/i18n-extract.mjs                 coverage per language
//   node scripts/i18n-extract.mjs ru [file part]  the missing keys
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import ts from "typescript";

const PROPS = /^(title|placeholder|aria-label|label|hint|subtitle|note|confirmLabel|alt|body|name|description|done|failed|fix|text|why)$/;
const ATTRS = /^(title|placeholder|aria-label|label|hint|subtitle|note|confirmLabel|alt)$/;
/** Pages and parts seen first come first. */
export const FIRST = [
  "components/Sidebar", "components/ServerHeader", "App.tsx", "components/Welcome", "views/SettingsView", "components/ui.tsx", "components/CommandMenu",
  "views/FilesView", "views/MonitorView", "views/TerminalView", "views/ServicesView", "views/ActivityView", "components/ProfileDialog", "components/Prompts",
  "views/DockerView", "views/UptimeView", "views/SnippetsView", "views/KnownHostsView", "views/NotesView",
];

function files(dir) {
  return readdirSync(dir).flatMap((f) => {
    const p = join(dir, f);
    if (statSync(p).isDirectory()) return /demo|i18n/.test(p) ? [] : files(p);
    if (/lib\/(suggest|platform|textInput|termThemes\.test)\.ts$/.test(p)) return [];
    return /\.tsx?$/.test(f) && !/\.test\./.test(f) ? [p] : [];
  });
}

const NAMES = /^(Orbital( \{0\})?|Docker|DNS|SFTP|FTPS?|WebDAV( \(HTTPS?\))?|SSH|Nextcloud|Amazon S3|Backblaze B2|Cloudflare( R2)?|Google Cloud Storage|Wasabi|DigitalOcean Spaces|Midnight|Graphite|Nord|IBM Plex Sans|"IBM Plex Sans"|JetBrains Mono|Enter|Escape|Backspace|Claude|ChatGPT|Gemini|Grok|DeepSeek|Mistral|OpenRouter|nginx|WSL|PostgreSQL|MySQL|MariaDB|MongoDB|Redis|Apache|HAProxy|Let's Encrypt|Telegram|GitHub|Kubernetes|Production( web)?|Staging|Storage)$|^(-apple-system|dot live|live health|\/var\/www|us-east-1|AKIA|ACCOUNT|~\/\.ssh|ssh-keygen)/;
const normal = (s) => s.replace(/\s+/g, " ").trim();
/** JSX's own whitespace rule: lines are trimmed and joined with one space. */
function jsxText(raw) {
  const lines = raw.split(/\r\n|\n|\r/);
  return lines
    .map((l, i) => (i > 0 ? l.replace(/^[ \t]+/, "") : l))
    .map((l, i) => (i < lines.length - 1 ? l.replace(/[ \t]+$/, "") : l))
    .filter(Boolean)
    .join(" ")
    .replace(/&amp;/g, "&").replace(/&apos;/g, "'").replace(/&quot;/g, '"').replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&nbsp;/g, " ");
}
const template = (n) => n.head.text + n.templateSpans.map((s, i) => `{${i}}${s.literal.text}`).join("");

/** Whether a string reads like words for a person rather than code. */
function words(s) {
  const t = s.replace(/\{\d\}/g, "");
  if (!/[A-Za-z]{2}/.test(t)) return false;
  if (/^[a-z0-9_.:/@#$%&=?+*-]+$/.test(s)) return false; // ids, paths, commands
  // Error kinds and key names (NotConnected, ArrowRight), terminal escapes, selectors, class lists.
  if (/^[A-Z][a-z0-9]+([A-Z][a-z0-9]*)+$/.test(s) || /^\[[0-9;]+m/.test(s) || /^(\.|input, |[a-z]+(-[a-z]+)+ )/.test(s)) return false;
  if (/^\(prefers-|^:scope|^\{0\}(sudo|systemctl|apt|ufw|docker|certbot|git)|^(systemctl|git|apt|du|journalctl|docker|\/bin\/sh)\b|^(Ctrl|Alt)\+|→ API keys$|^(Bilibili Dark|One Dark|Solarized Dark|Gruvbox Dark|Node\.js|PHP \/ Laravel|Python|Docker Compose|NOERROR|URIError|DOMException|Standalone|UTC|SMART)$/.test(s)) return false;
  if (/[{}]|=>|;$|^\.|var\(|px\b|^https?:/.test(t)) return false;
  return /^[A-Z“"✓•(]/.test(s) || / [a-z]{2,}/.test(s);
}

const STRING = '"((?:[^"\\\\\\n]|\\\\.)*)"';
const field = (name) => new RegExp(`\\b${name}: ${STRING}`, "g");
const ENGINE = [
  ["install.rs", [field("hint")]],
  ["tools.rs", [field("name"), field("category")]],
  ["apps.rs", [field("hint"), field("category"), field("first_steps")]],
  ["dockercheck.rs", [/"((?:Runs|Has|Uses|Sees)[^"{]*)"/g, /"((?:It |Anything|Server files|Its ports|A powerful|Docker opens|Many images)[^"]*)"/g]],
];

export function extract(root = "src") {
  const list = files(root);
  const rank = (f) => {
    const i = FIRST.findIndex((x) => f.includes(x));
    return i < 0 ? FIRST.length : i;
  };
  list.sort((a, b) => rank(a) - rank(b) || a.localeCompare(b));
  const keys = new Map();
  for (const f of list) {
    const sf = ts.createSourceFile(f, readFileSync(f, "utf8"), ts.ScriptTarget.Latest, true);
    const add = (v, sure = false) => {
      const k = normal(v);
      // Product, protocol and file names read the same in every language.
      if (NAMES.test(k)) return;
      if (k && k.length < 700 && (sure ? /[A-Za-z]{2}/.test(k.replace(/\{\d\}/g, "")) : words(k)) && (k.match(/\{\d\}/g)?.length ?? 0) <= 9 && !keys.has(k)) keys.set(k, f);
    };
    const inClass = (n) => {
      const p = n.parent;
      return ts.isJsxAttribute(p) ? !ATTRS.test(p.name.getText()) : false;
    };
    (function visit(n) {
      if (ts.isImportDeclaration(n) || ts.isTypeNode(n)) return;
      if (ts.isJsxElement(n) || ts.isJsxFragment(n)) {
        const tag = ts.isJsxElement(n) ? n.openingElement.tagName.getText() : "";
        if (tag !== "code" && tag !== "pre") {
          let out = "";
          let k = 0;
          for (const c of n.children) {
            if (ts.isJsxText(c)) out += jsxText(c.text);
            else if (ts.isJsxExpression(c)) {
              if (!c.expression) continue;
              if (ts.isStringLiteralLike(c.expression)) out += c.expression.text;
              else out += `{${k++}}`;
            } else out += `{${k++}}`;
          }
          if (/[A-Za-z]/.test(out.replace(/\{\d+\}/g, ""))) add(out, true);
        }
      } else if (ts.isJsxAttribute(n)) {
        if (ATTRS.test(n.name.getText()) && n.initializer && ts.isStringLiteral(n.initializer)) add(n.initializer.text, true);
      } else if (ts.isStringLiteralLike(n) && !inClass(n)) {
        const p = n.parent;
        const prop = ts.isPropertyAssignment(p) && PROPS.test(p.name.getText().replace(/['"]/g, ""));
        if (!(ts.isPropertyAssignment(p) && (p.name === n || p.name.getText() === "words"))) add(n.text, prop && /^[A-Z]/.test(n.text));
      } else if (ts.isTemplateExpression(n) && !inClass(n)) add(template(n));
      ts.forEachChild(n, visit);
    })(sf);
  }
  // Fixed texts the engine sends for the screen (install hints, app descriptions, findings, tool names).
  for (const [file, patterns] of ENGINE) {
    const text = readFileSync(`crates/orbital-core/src/${file}`, "utf8").split("#[cfg(test)]")[0];
    for (const p of patterns)
      for (const m of text.matchAll(p)) {
        const k = normal(m[1].replace(/\\"/g, '"'));
        if (k && /[a-z]{3}/.test(k) && / |^[A-Z]/.test(k) && !/[{}$]/.test(k) && !NAMES.test(k) && !keys.has(k)) keys.set(k, `engine/${file}`);
      }
  }
  return keys;
}

export const dictionary = (lang) => JSON.parse(readFileSync(`src/i18n/${lang}.json`, "utf8"));

if (process.argv[1]?.endsWith("i18n-extract.mjs")) {
  const keys = extract();
  const [lang, part] = process.argv.slice(2);
  if (lang) {
    const d = dictionary(lang);
    for (const [k, f] of keys) if (!(k in d) && (!part || f.includes(part))) console.log(k);
  } else {
    for (const l of ["ru", "uz"]) {
      const d = dictionary(l);
      const done = [...keys.keys()].filter((k) => k in d).length;
      console.log(`${l}: ${done} of ${keys.size} (${Math.round((done / keys.size) * 100)}%)`);
    }
  }
}
