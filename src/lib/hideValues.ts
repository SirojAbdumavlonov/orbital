// Quick look at a file that usually holds secrets: the names stay, the values wait
// for a click, so that nobody looking on reads them. Pure; tested.

/** Files whose values are hidden at first: .env and its relatives, and the usual credential files. */
export const holdsSecrets = (name: string) =>
  /^\.?env(\..+)?$|\.env$|^\.(pgpass|my\.cnf|netrc|npmrc|htpasswd|git-credentials)$|^(credentials|secrets?)(\.\w+)?$|\.(pem|key)$|^id_[a-z0-9]+$/i.test(name) && !/\.(pub|example|sample|dist|template)$/i.test(name);

const DOTS = "••••••••";

export function hideValues(text: string): string {
  let key = false;
  return text.split("\n").map((line) => {
    if (/-----BEGIN [A-Z ]*PRIVATE KEY/.test(line)) { key = true; return line; }
    if (/-----END /.test(line)) { key = false; return line; }
    if (key) return line.trim() ? DOTS : line;
    if (!line.trim() || /^\s*(#|;|\[)/.test(line)) return line;
    const m = line.match(/^(\s*(?:export\s+)?["']?[\w./:@-]+["']?\s*[=:]\s*)(\S.*)$/);
    if (m) return m[1] + DOTS;
    // A name with nothing after it (`DEBUG=`, a YAML heading) hides nothing; any other line may be a secret itself.
    return /^\s*(?:export\s+)?["']?[\w./-]+["']?\s*[=:]\s*$/.test(line) ? line : DOTS;
  }).join("\n");
}
