import { nginxHint } from "./nginxHint";

export type Service = "nginx" | "apache" | "haproxy" | "docker" | "firewall" | "fail2ban" | "database" | "redis" | "certbot" | "sshd" | "stacks" | "systemd";

const ACCESS = "Sign in as root, or give this user sudo permission and turn on admin access for this server (Edit server → Advanced), then refresh.";
const RULES: [Service | "*", RegExp, string][] = [
  // Docker
  ["docker", /permission denied.*docker\.sock|got permission denied while trying to connect to the docker/i, `This user can't use Docker's socket. ${ACCESS}`],
  ["docker", /cannot connect to the docker daemon|is the docker daemon running|docker\.sock.*(no such file|refused)/i, "Docker isn't running on this server. Start it on the Services tab (docker), or install it from the + menu → You may try."],
  ["docker", /no space left on device/i, "Docker has run out of disk space. Free some on the Images & volumes page (remove unused images) or in Disk cleanup."],
  ["docker", /pull access denied|manifest unknown|repository does not exist|not found: manifest/i, "Docker can't find that image or isn't allowed to pull it. Check the name and tag; a private image needs `docker login` in a terminal first."],
  ["docker", /compose.*(not found|is not a docker command)|unknown shorthand flag/i, "Docker Compose isn't installed. Use Install Docker Compose on the Stacks tab."],
  // Firewall
  ["firewall", /command not found|ufw: not found|not installed/i, "ufw isn't installed on this server. Add it from the + menu → You may try, or manage the firewall another way."],
  ["firewall", /you need to be root|must be run as root|permission denied|are you root/i, `The firewall can only be read by root. ${ACCESS}`],
  ["firewall", /status: inactive/i, "The firewall is switched off. Allow SSH first, then turn it on here; Orbital checks you can't lock yourself out."],
  // fail2ban
  ["fail2ban", /failed to access socket|could not find server|no such file.*fail2ban\.sock|fail2ban.*not running/i, "Fail2ban isn't running. Use Start fail2ban here, or start it on the Services tab."],
  ["fail2ban", /permission denied|must be run as root|are you root/i, `Fail2ban can only be read by root. ${ACCESS}`],
  ["fail2ban", /command not found|not installed/i, "Fail2ban isn't installed. Add it from the + menu → You may try."],
  // Databases
  ["database", /password authentication failed|access denied for user|authentication failed|peer authentication failed/i, `The database refused the account Orbital used. ${ACCESS} Orbital then uses the database's own admin account over the local socket.`],
  ["database", /could not connect to server|connection to server .* failed|\.s\.pgsql|connection refused|can't connect to local|no such file or directory.*\.s\.pgsql|server closed the connection|is the server running/i, "The database isn't running or isn't reachable. Start it on the Services tab (postgresql, mysql or mongod) and check its logs."],
  ["database", /too many connections/i, "The database is at its connection limit. Close idle clients, or raise max connections in its configuration (Open folder → edit → safe save)."],
  ["redis", /noauth|authentication required|wrongpass|invalid password/i, "Redis has a password. Orbital reads it from the server's Redis configuration when it can, which needs admin access (Edit server → Advanced) or a root login."],
  ["redis", /connection refused|could not connect|not running/i, "Redis isn't running. Start it on the Services tab (redis-server or redis) and check its logs."],
  // Web servers
  ["apache", /syntax error|invalid command|ah0\d{4}|configuration (error|failed)/i, "There is a mistake in an Apache configuration file. The file and line are shown below; fix it in the editor (safe save checks it first)."],
  ["apache", /could not reliably determine the server's fully qualified domain name/i, "Apache only warns here: it has no ServerName. Add `ServerName your-domain` to a site file, or ignore it."],
  ["apache", /address already in use|unable to open logs|\(98\)/i, "Another program already uses Apache's port. Find it on the Ports tab and stop it, or change the Listen port."],
  ["haproxy", /\[alert\]|parsing \[|error\(s\) found|fatal errors? found/i, "HAProxy refused its configuration. The file and line are shown below; fix it in the editor (safe save checks it first)."],
  ["haproxy", /stats socket|no such file or directory.*sock|cannot connect to .*sock/i, "HAProxy's stats socket isn't there, so live numbers can't be read. Add `stats socket /run/haproxy/admin.sock mode 660 level admin` to its global section."],
  // Certificates
  ["certbot", /too many (certificates|failed)|rate limit/i, "Let's Encrypt is limiting requests for this name. Wait (up to an hour for failed attempts, a week for repeated issuing) before trying again."],
  ["certbot", /nxdomain|dns problem|no valid ip addresses|could not resolve/i, "The domain doesn't point at this server yet. Check its records on the Domains page, wait for them to spread, then try again."],
  ["certbot", /timeout during connect|connection refused|firewall|fetching .*well-known/i, "Let's Encrypt couldn't reach port 80 on this server. Open port 80 on the Firewall tab, and make sure nginx or Apache is running."],
  ["certbot", /another instance of certbot is already running/i, "Another certbot run is in progress. Wait a minute and refresh."],
  ["certbot", /permission denied|you'll need to run certbot as root|must be root/i, `Certificates can only be read by root. ${ACCESS}`],
  ["certbot", /command not found|not installed/i, "Certbot isn't installed. Add it from the + menu → You may try."],
  // sshd
  ["sshd", /bad configuration option|unsupported option|garbage at end of line|missing argument/i, "There is a mistake in an SSH setting. The line is shown below; fix it before reloading, or Orbital will refuse."],
  ["sshd", /permission denied|must be root|are you root/i, `SSH server settings can only be read by root. ${ACCESS}`],
  // systemd services
  ["systemd", /interactive authentication required|access denied|authentication is required|permission denied/i, `This user can't start or stop services. ${ACCESS}`],
  ["systemd", /start request repeated too quickly|start-limit-hit/i, "The service crashed and restarted too many times, so systemd stopped trying. Read its logs below to find why, fix that, then start it again."],
  ["systemd", /unit .* (is )?masked|masked/i, "This service is masked (disabled so it can't start at all). Unmask it from a terminal with systemctl unmask, then start it."],
  ["systemd", /unit .* not found|could not be found|no such (unit|file)/i, "systemd doesn't know a service with that name. Check the spelling in the list, or install the software from the + menu → You may try."],
  ["systemd", /failed to connect to (bus|system bus)|system has not been booted with systemd|running in chroot/i, "This server isn't running systemd (a container, for example), so services can't be managed here. Use its own tools or a terminal."],
  ["systemd", /job for .* failed|control process exited with error code|exit-code|main process exited|failed to start/i, "The service started and then stopped with an error. Its latest log lines are in the Logs pane below; fix the cause there and start it again."],
  // Generic
  ["*", /permission denied|operation not permitted|access denied|must be root|are you root/i, `This user isn't allowed to do that. ${ACCESS}`],
  ["*", /no space left on device/i, "The disk is full. Free space on the Disks tab or in Disk cleanup, then try again."],
  ["*", /address already in use|bind\(\) .* failed/i, "Another program already uses that port. Find it on the Ports tab."],
  ["*", /command not found|: not found|no such file or directory/i, "Something this needs isn't installed or its path is missing on this server. Check the + menu → You may try for the software."],
  ["*", /connection refused|connection timed out|timed out/i, "The service didn't answer. It may be stopped or blocked by a firewall: check the Services and Firewall tabs."],
];

/** A short plain reason and what to do in Orbital, from a service's raw error text. Null when nothing matches. */
export function problemHint(service: Service, text: string | null | undefined): string | null {
  const t = text ?? "";
  if (!t.trim()) return null;
  if (service === "nginx") {
    const n = nginxHint(t);
    if (n) return n;
  }
  const own = RULES.find(([s, re]) => s === service && re.test(t));
  if (own) return own[2];
  return RULES.find(([s, re]) => s === "*" && re.test(t))?.[2] ?? null;
}

/** The raw text with the plain reason added under it (for toasts and job results). */
export function withHint(service: Service, text: string): string {
  const h = problemHint(service, text);
  return h ? `${text}\n\n${h}` : text;
}
