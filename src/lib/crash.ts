/**
 * What a crash report may say. An error's message can quote whatever the code
 * was working on (a JSON error quotes the text it couldn't read: a config, a
 * log line, a password), so only message shapes that can't carry data are
 * kept, with the places in Orbital's own code. Everything else stays on this
 * computer; the user also reads the report before sending it.
 */

/** Engine messages made only of code (names from Orbital's source) or fixed words. */
const SAFE_MESSAGES = [
  /^Cannot (?:read|set) properties of (?:undefined|null) \((?:reading|setting) '[A-Za-z_$][\w$]{0,60}'\)$/,
  /^(?:undefined|null) is not an object \(evaluating '[A-Za-z_$][\w$.]{0,120}'\)$/,
  /^[A-Za-z_$][\w$.]{0,80} is not (?:a function|defined|iterable|a constructor)$/,
  /^Maximum call stack size exceeded\.?$/,
  /^Invalid (?:time value|array length)$/,
];
/** Messages whose start says what went wrong and whose rest (addresses, arguments) is dropped. */
const SAFE_STARTS = [
  /^Minified React error #\d{1,4}/,
  /^Failed to fetch dynamically imported module/,
  /^Importing a module script failed/,
  /^error loading dynamically imported module/,
];
const KINDS = ["Error", "TypeError", "ReferenceError", "RangeError", "SyntaxError", "URIError", "EvalError", "AggregateError", "DOMException"];

/** The message when it can't contain data, else null. */
export function safeMessage(message: string): string | null {
  const m = message.trim();
  if (SAFE_MESSAGES.some((r) => r.test(m))) return m;
  for (const r of SAFE_STARTS) {
    const hit = r.exec(m);
    if (hit) return hit[0];
  }
  return null;
}

/** Up to six places in Orbital's own code (`index-abc.js:1:2345`), never anything else from the stack. */
export function codePlaces(stack: string, message: string): string[] {
  // Some engines start the stack with "Name: message": skip that, whatever it holds.
  const head = message ? stack.indexOf(`: ${message}`) : -1;
  const text = head >= 0 && head < 60 ? stack.slice(head + 2 + message.length) : stack;
  const out: string[] = [];
  for (const m of text.matchAll(/(?:https?|tauri):\/\/[^/\s]+\/(?:[\w-]+\/)*(?:assets|src)\/(?:[\w-]+\/)*([\w.-]+\.(?:js|tsx?))(?:\?[\w=&.-]*)?:(\d+):(\d+)/g)) {
    const at = `${m[1]}:${m[2]}:${m[3]}`;
    if (!out.includes(at)) out.push(at);
    if (out.length === 6) break;
  }
  return out;
}

/** Any thrown value (not only Errors) as a name, message and stack. */
export function errorParts(e: unknown): { name: string; message: string; stack: string } {
  try {
    if (e instanceof Error) return { name: String(e.name), message: String(e.message), stack: String(e.stack ?? "") };
    if (e && typeof e === "object" && "message" in e) return { name: "Error", message: String((e as { message: unknown }).message), stack: "" };
    return { name: "Error", message: String(e), stack: "" };
  } catch {
    return { name: "Error", message: "", stack: "" };
  }
}

/** The text a crash report starts with, for the Feedback page. `page` is one of Orbital's own names. */
export function crashReport(page: string, e: unknown): string {
  const { name, message, stack } = errorParts(e);
  const kind = KINDS.includes(name) ? name : "Error";
  const safe = safeMessage(message);
  const places = codePlaces(stack, message);
  return [
    `The ${page} page stopped working.`,
    `Error: ${kind}${safe ? `: ${safe}` : " (its message is left out: it could contain private data)"}`,
    ...(places.length ? [`In Orbital's code: ${places.join(", ")}`] : []),
    "",
    "What I was doing: ",
  ].join("\n");
}

/** Adds a report to a feedback draft without losing what's already typed there. */
export function addReport(draft: string, report: string, max = 4000): string {
  const old = draft.trim();
  if (!old) return report;
  if (old.includes(report.trim())) return draft;
  const both = `${old}\n\n${report}`;
  return both.length <= max ? both : draft;
}

/** The whole message sent for a crash: the report with what the user was doing filled in. Pure; tested. */
export function crashMessage(page: string, e: unknown, note: string, max = 4000): string {
  const text = note.trim().replace(/\s+/g, " ");
  return crashReport(page, e).replace(/What I was doing: $/, text ? `What I was doing: ${text}` : "What I was doing: (not said)").slice(0, max);
}
