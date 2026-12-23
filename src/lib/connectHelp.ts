import type { ApiError, AuthMethod, Protocol } from "./api";

/** Why a connection failed (connecting.rs `ConnectCause`). */
export type ConnectCause =
  | "nameNotFound" | "refused" | "timedOut" | "unreachable" | "dropped" | "silent" | "notSsh" | "noCommonAlgorithm"
  | "jumpForbidden" | "jumpCantReach" | "keyMissing" | "keyUnreadable" | "keyIsPublic" | "keyInvalid" | "agentMissing" | "agentEmpty"
  | "securityKeyMissing" | "securityKeyOther" | "securityKeyNotTouched" | "securityKeyPinBlocked" | "securityKeyUnsupported" | "securityKeyFailed";

/** What the server said when it refused a sign-in (connecting.rs `AuthDetail`). */
export interface AuthDetail { accepts: string[]; partial: boolean; keysTried: number; cutOff: boolean; certificate?: CertProblem | null }
/** Why an SSH certificate beside the key, or in the agent, didn't get in. */
export type CertProblem = "expired" | "notYet" | "otherKey" | "unreadable" | "refused"

/** The server that failed: the one being connected to, or a jump host on the way. */
export interface ConnectTarget {
  host: string;
  port: number;
  username: string;
  authMethod: AuthMethod;
  protocol: Protocol;
  keyPath?: string | null;
  /** Name of the jump host it's reached through. */
  jump?: string | null;
  os: "mac" | "windows" | "linux";
}

export interface ConnectHelp {
  title: string;
  /** What happened, in one or two sentences. */
  what: string;
  /** Things to try, most likely first. */
  tries: string[];
  /** The system's own words, when they add something. */
  detail: string | null;
}

const accepts = (d: AuthDetail | undefined, ...m: string[]) => !!d && d.accepts.some((a) => m.includes(a));

/** An address only reachable on a local network or VPN. */
export function isPrivateAddress(host: string): boolean {
  const h = host.toLowerCase().replace(/^\[|\]$/g, "");
  if (h.endsWith(".local") || h.endsWith(".lan") || h.endsWith(".internal")) return true;
  const m = /^(\d{1,3})\.(\d{1,3})\.\d{1,3}\.\d{1,3}$/.exec(h);
  if (m) {
    const [a, b] = [Number(m[1]), Number(m[2])];
    return a === 10 || (a === 192 && b === 168) || (a === 172 && b >= 16 && b <= 31) || (a === 169 && b === 254) || (a === 100 && b >= 64 && b <= 127);
  }
  return h.includes(":") && /^(fc|fd|fe8|fe9|fea|feb)/.test(h);
}

/**
 * Whether asking for the password again can help: the server takes passwords
 * and refused this one. Not when it only takes keys or wants a second step.
 */
export function canRetryPassword(method: AuthMethod, protocol: Protocol, d?: AuthDetail): boolean {
  if (protocol !== "sftp") return true;
  return method === "password" && !d?.partial && (!d?.accepts.length || accepts(d, "password", "keyboard-interactive"));
}

/** A failed connection in plain words, with what to try. */
export function explainConnect(e: Pick<ApiError, "kind" | "message" | "data">, t: ConnectTarget): ConnectHelp {
  const at = `${t.host}:${t.port}`;
  const help = (title: string, what: string, tries: string[], detail: string | null = null): ConnectHelp => ({ title, what, tries, detail });

  if (e.kind === "CodeRequired" && e.data?.securityKey) {
    return help("Your security key needs its PIN", `The key for ${t.host} asks for a PIN at every sign-in.`, [
      "Save the server and connect: Orbital asks for the PIN then.",
    ]);
  }
  if (e.kind === "CodeRequired") {
    return help("The server asks for a one-time code", `${t.host} wants a second step to sign in. The address and the first step are fine.`, [
      "Save the server and connect: Orbital asks for the code then.",
    ]);
  }

  if (e.kind === "AuthFailed" && t.protocol === "sftp") {
    const d: AuthDetail | undefined = e.data?.detail;
    const who = `${t.username}@${t.host}`;
    if (d?.partial) {
      return help("The server wants a second step", `${t.host} accepted the first part of the sign-in and then asked for more. Orbital can answer a server's questions, such as a one-time code, but not this kind of second step.`, [
        "Use a different account for Orbital, with a key and no second step.",
        "Or ask the server's administrator for a sign-in without it for your address.",
      ]);
    }
    if (t.authMethod === "password") {
      if (!accepts(d, "password", "keyboard-interactive") && accepts(d, "publickey")) {
        return help("This server doesn't accept passwords", `${t.host} only lets people in with an SSH key, so no password will work for ${who}.`, [
          "Under Sign in with, choose Private key and pick the key this server knows.",
          "No key yet? Add one through your provider's web console, or ask whoever runs the server to add your public key.",
        ]);
      }
      return help("The sign-in was refused", `${t.host} didn't accept this username and password.`, [
        `Check the username: many providers use root, ubuntu, debian or admin. It's “${t.username}” now.`,
        "Check the password for that user, or reset it in your provider's console.",
      ]);
    }
    if (d?.cutOff) {
      return help("The server stopped before trying every key", `${t.host} hung up after ${d.keysTried} ${d.keysTried === 1 ? "key" : "keys"} from your SSH agent. Servers allow only a few tries, so the right key may not have had its turn.`, [
        "Under Sign in with, choose Private key and pick the key for this server.",
        "Or remove keys you don't need from the agent.",
      ]);
    }
    const agent = t.authMethod === "agent";
    if (d?.certificate) {
      const renew = agent ? "Get a new certificate and add it to the agent, then connect again." : `Get a new certificate next to the key (${t.keyPath ? `${t.keyPath}-cert.pub` : "its name with -cert.pub"}), then connect again.`;
      const plain = "The key without its certificate wasn't accepted either.";
      switch (d.certificate) {
        case "expired": return help("The SSH certificate has expired", `${t.host} didn't let ${t.username} in: the certificate for this key is no longer valid. ${plain}`, [renew]);
        case "notYet": return help("The SSH certificate isn't valid yet", `The certificate for this key starts to count later. ${plain}`, ["Check this computer's date and time.", renew]);
        case "otherKey": return help("The SSH certificate is for another key", `The certificate beside this key was made for a different one. ${plain}`, ["Choose the key it was made for.", renew]);
        case "unreadable": return help("The SSH certificate can't be read", `The file beside this key isn't a certificate Orbital can read. ${plain}`, [renew]);
        case "refused": return help("The server didn't accept the SSH certificate", `${t.host} looked at the certificate and said no. ${plain}`, [
          `Check the username: a certificate names the users it is for. It's “${t.username}” now.`,
          "The server may not trust the authority that signed it (TrustedUserCAKeys in its sshd settings).",
        ]);
      }
    }
    const keys = !agent ? "this key" : d?.keysTried === 1 ? "the key in your SSH agent" : "any of the keys in your SSH agent";
    const tries = [
      `Check the username: the key may belong to another user (many providers use root, ubuntu, debian or admin). It's “${t.username}” now.`,
      agent
        ? "Check that the agent holds the key this server knows, or choose that key's file under Private key."
        : `Check that it's the right key. Its public half must be in ~/.ssh/authorized_keys of “${t.username}” on the server.`,
    ];
    if (accepts(d, "password", "keyboard-interactive")) tries.push("This server also accepts passwords: choose Password under Sign in with.");
    return help(agent ? "The server didn't accept your keys" : "The server didn't accept this key", `${t.host} answered but doesn't accept ${keys} for ${who}.`, tries);
  }

  if (e.kind === "ConnectFailed") {
    const cause: ConnectCause = e.data?.cause;
    const detail: string | null = e.data?.detail || null;
    const key = t.keyPath || "the key file";
    const vpn = isPrivateAddress(t.host);
    switch (cause) {
      case "nameNotFound":
        return help("That address wasn't found", `There's no server called ${t.host}, or this computer couldn't look the name up.`, [
          "Check the spelling, without https:// or anything after the name.",
          "Try the server's IP address, shown in your provider's console.",
          "Check that this computer is online, and on the VPN if the name only works there.",
        ], detail);
      case "refused":
        return help(`Nothing answers on port ${t.port}`, `${t.host} is there, but refused the connection on port ${t.port}.`, [
          `Check the port. SSH usually uses 22${t.port === 22 ? ", but some servers use another one" : `, not ${t.port}`}.`,
          "SSH may be stopped on the server: start it from your provider's web console.",
          "If it worked before, the server may be restarting, or its firewall or Fail2ban may have blocked your address.",
        ], detail);
      case "timedOut":
        return help("The server didn't answer", `Nothing came back from ${at}. It may be off, or a firewall may be dropping the connection.`, [
          ...(vpn ? [`${t.host} is a private address: connect to its network or VPN, or choose a server on that network under Connect through.`] : []),
          "Check the address, and that the server is running in your provider's console.",
          `Check that its firewall allows port ${t.port}: both the provider's (security group or security list) and the one on the server.`,
          ...(vpn ? [] : ["If it worked before, your address may be blocked (Fail2ban) or may have changed. Try another network."]),
        ], detail);
      case "unreachable":
        return help("This computer can't reach the server", `There's no route from this computer to ${t.host}.`, [
          "Check that this computer is online.",
          ...(vpn ? [`${t.host} is a private address: connect to its network or VPN first.`] : []),
          ...(vpn && t.os === "mac" ? ["macOS may be blocking it: in System Settings → Privacy & Security → Local Network, turn Orbital on."] : []),
          ...(t.host.includes(":") ? ["This is an IPv6 address, and your network may only have IPv4. Try the server's IPv4 address."] : []),
        ], detail);
      case "dropped":
        return help("The server hung up", `${at} accepted the connection and closed it before SSH was ready.`, [
          "Your address may be blocked after failed sign-ins (Fail2ban). Wait a while, or try another network.",
          "The server may be overloaded or have too many connections. Try again in a minute.",
          `Check that ${t.port} is the SSH port.`,
        ], detail);
      case "silent":
        return help("The port is open, but SSH didn't answer", `${at} accepted the connection, then sent nothing that SSH understands.`, [
          `Check that ${t.port} is the SSH port: another program may be using it.`,
          "The server may be overloaded. Check it in your provider's console.",
          "A proxy, VPN or firewall on the way may be holding the connection.",
        ], detail);
      case "notSsh":
        return help(`Port ${t.port} isn't SSH`, `Something answered on ${at}, but it isn't an SSH server. Ports 80 and 443, for example, are for websites.`, [
          `Use the server's SSH port, usually 22.`,
          "Some hotel or office networks answer in the server's place. If the port is right, try another network.",
        ]);
      case "noCommonAlgorithm":
        return help("No shared encryption method", `${t.host} and Orbital don't support any of the same encryption methods. The server's SSH is probably very old, or very strictly set up.`, [
          "Update OpenSSH on the server.",
          "If it's set up strictly, allow a current method in its sshd_config, such as curve25519-sha256 with ssh-ed25519 host keys.",
        ], detail);
      case "jumpForbidden":
        return help("The jump host doesn't allow this", `${t.jump ?? "The jump host"} is connected, but doesn't let connections pass through to ${at}.`, [
          "On the jump host, set AllowTcpForwarding to yes in /etc/ssh/sshd_config and reload SSH. PermitOpen there may also limit where connections go.",
          "Or choose another server under Connect through.",
        ], detail);
      case "jumpCantReach":
        return help("The jump host can't reach the server", `${t.jump ?? "The jump host"} is connected, but couldn't reach ${at} from its network.`, [
          "Use the address the jump host knows this server by, often a private one such as 10.0.0.5.",
          `Check that the server is running and allows port ${t.port} from the jump host.`,
        ], detail);
      case "keyMissing":
        return help("The key file isn't there", `Orbital looked for ${key} on this computer and didn't find it.`, [
          "It may have been moved or renamed. Choose it again under Private key.",
        ]);
      case "keyUnreadable":
        return help("The key file can't be opened", `This computer didn't let Orbital read ${key}.`, [
          "Choose the key file itself, not a folder.",
          "Check that your user account is allowed to read it.",
        ], detail);
      case "keyIsPublic":
        return help("That's the public key", `${key} is the half you put on servers. Signing in needs the private half.`, [
          "Choose the file with the same name without .pub.",
        ]);
      case "keyInvalid":
        return help("That isn't a key Orbital can read", `${key} isn't a private key in a format Orbital knows, or it's damaged.`, [
          "Choose a private key file, such as id_ed25519 or id_rsa.",
          "Check that the whole file was copied, including its first and last lines.",
        ], detail);
      case "agentMissing":
        return help("No SSH agent is running", "This server signs in with keys from an SSH agent, but Orbital didn't find one on this computer.", [
          t.os === "windows"
            ? "Start the “OpenSSH Authentication Agent” service, Pageant or the agent in your password manager."
            : "Start your agent, or turn on the SSH agent in your password manager (1Password, for example).",
          "Or choose Private key under Sign in with and pick the key file.",
        ], detail);
      case "agentEmpty":
        return help("Your SSH agent has no keys", "This server signs in with keys from your SSH agent, but it has none right now.", [
          "Add a key: run ssh-add ~/.ssh/id_ed25519 in a terminal on this computer, or unlock your password manager.",
          "Or choose Private key under Sign in with and pick the key file.",
        ]);
      case "securityKeyMissing":
        return help("Plug in your security key", `${key} works only together with the security key it was made on, and none is plugged in.`, [
          "Plug the key in, then try again.",
          "If it is plugged in, take it out and put it back, without a hub between.",
        ]);
      case "securityKeyOther":
        return help("That's a different security key", `${key} was made on another security key than the one plugged in.`, [
          "Plug in the key you made it on, then try again.",
          "If that key was reset, this file is useless now: make a new one, and add its public half to the server.",
        ]);
      case "securityKeyNotTouched":
        return help("The security key wasn't touched", "The key blinks and waits about half a minute for a touch.", [
          "Try again, and touch the key when it blinks.",
        ]);
      case "securityKeyPinBlocked":
        return help("The security key is locked", "Too many wrong PINs were typed, so the key refuses to work for now.", [
          "Take it out, put it back in and try again with the right PIN.",
          "If it stays locked, only a reset in its maker's app helps, and a reset removes every key made on it.",
        ]);
      case "securityKeyUnsupported":
        return help("Windows keeps security keys to itself", "On Windows only the system may talk to a security key, so Orbital can't use this file directly.", [
          "Add the key to the Windows SSH agent (run ssh-add with the key file in a terminal), then choose SSH agent under Sign in with.",
        ]);
      case "securityKeyFailed":
        return help("The security key reported a problem", "The key is there, but it couldn't sign.", [
          "Take it out, put it back in and try again.",
          "Close other programs that may be using it, such as its maker's app.",
        ], detail);
    }
  }

  // Anything else (and cloud storage or FTP): its own message, with the usual checks.
  return help("Couldn't connect", e.message, t.protocol === "sftp" ? ["Check the address, port, username and how you sign in, then try again."] : ["Check the address, the sign-in details and that this computer is online, then try again."]);
}

/** What an SSH address typed or pasted as one line says: `user@host:port`, `ssh://…` or a whole `ssh` command. */
export interface ParsedAddress {
  host: string;
  username?: string;
  port?: number;
  keyPath?: string;
  /** Options of a pasted command that the form doesn't take over. */
  ignored: string[];
}

const PORT = (v: string | undefined) => {
  const n = Number(v);
  return v && /^\d{1,5}$/.test(v) && n >= 1 && n <= 65535 ? n : undefined;
};

function splitHost(text: string): { host: string; username?: string; port?: number } | null {
  let s = text.trim();
  const url = /^(?:ssh|sftp):\/\//i.test(s);
  s = s.replace(/^(?:ssh|sftp):\/\//i, "").replace(/\/.*$/, "");
  let username: string | undefined;
  const at = s.lastIndexOf("@");
  if (at > 0) {
    username = s.slice(0, at);
    s = s.slice(at + 1);
    // ssh://user:password@host: the password isn't taken over.
    if (url) username = username.split(":")[0];
  }
  const v6 = /^\[([0-9a-fA-F:.%\w]+)\](?::(\d+))?$/.exec(s);
  if (v6) return v6[2] && !PORT(v6[2]) ? null : { host: v6[1], username, port: PORT(v6[2]) };
  const colons = (s.match(/:/g) ?? []).length;
  if (colons > 1) return { host: s, username }; // a bare IPv6 address
  const [host, p] = s.split(":");
  if (!host || (p && !PORT(p)) || /[\s'"`$;|&<>()\\]/.test(host + (username ?? ""))) return null;
  return { host, username: username || undefined, port: PORT(p) };
}

/**
 * Takes a pasted address apart. Null when there's nothing to take over: a
 * plain host name, or text that isn't an address (it's left as typed).
 */
export function parseAddress(text: string): ParsedAddress | null {
  const t = text.trim();
  if (!/^ssh\s/.test(t)) {
    if (/\s/.test(t)) return null;
    const r = splitHost(t);
    return r && (r.username || r.port || r.host !== t) ? { ...r, ignored: [] } : null;
  }
  const words = (t.match(/"[^"]*"|'[^']*'|\S+/g) ?? []).slice(1).map((w) => w.replace(/^(["'])(.*)\1$/, "$2"));
  const out: Partial<ParsedAddress> = {};
  const ignored: string[] = [];
  let target: string | null = null;
  for (let i = 0; i < words.length; i++) {
    const w = words[i];
    if (!w.startsWith("-")) {
      if (target === null) {
        target = w;
        continue;
      }
      break; // a command to run on the server
    }
    const flag = w.slice(0, 2);
    // Options that take a value, right after the letter or as the next word.
    const takes = "BbcDEeFIiJLlmOoPpRSWw".includes(flag[1] ?? "");
    const value = takes ? (w.length > 2 ? w.slice(2) : words[++i]) : undefined;
    if (flag === "-p") out.port = PORT(value);
    else if (flag === "-l") out.username = value;
    else if (flag === "-i") out.keyPath = value;
    else if (takes) ignored.push(flag); // the rest (-v, -t, -A …) changes nothing here
    if (flag === "-p" && !out.port) return null;
  }
  const at = target ? splitHost(target) : null;
  if (!at) return null;
  return {
    host: at.host,
    username: at.username ?? out.username,
    port: out.port ?? at.port,
    keyPath: out.keyPath,
    ignored: [...new Set(ignored)],
  };
}
