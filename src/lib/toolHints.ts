// One plain sentence per detected tool, shown once at the top of its tab
// ("what is this for"), and the guide that walks through it, if there is one.

export const DETECTED_HINTS: Record<string, string> = {
  nginx: "Your websites: which domains this server answers, where they point and their certificates. New website sets one up from scratch.",
  apache: "Your Apache sites and modules. Changes go through the editor, which checks the config before saving.",
  haproxy: "The load balancer: its backends, their health and the config.",
  docker: "Containers, images and volumes: logs, restart, limits, and moving a container to another server.",
  postgresql: "Databases, their sizes, backups and a SQL console. Backups can be scheduled on the server.",
  mysql: "Databases, their sizes, backups and a SQL console.",
  mongodb: "Databases and collections, and backups.",
  redis: "Memory use, hit rate and settings of Redis, and safe actions on it.",
  firewalld: "Firewall rules, by zone. Orbital refuses a change that would lock out your own connection.",
  ufw: "Firewall rules. Orbital refuses a change that would lock out your own connection.",
  fail2ban: "Who has been banned for repeated failed logins, and which protections are on.",
  certbot: "HTTPS certificates: when they expire, renewing and getting new ones.",
  sshd: "A review of how SSH is configured here, with the weak spots named.",
  cron: "Scheduled jobs on this server, when they run next, and Run now.",
};

/** The guide (by id) that shows how to use a tool, where there is one. */
export const TOOL_GUIDE: Record<string, string> = {
  alerts: "alerts",
  docker: "docker",
  nginx: "website",
  confighistory: "safe-edit",
  checkup: "monitor",
};

const KEY = "orbital.toolHints";
export const hintsSeen = (): string[] => { try { return JSON.parse(localStorage.getItem(KEY) ?? "[]"); } catch { return []; } };
export const markHintSeen = (id: string) => { try { localStorage.setItem(KEY, JSON.stringify([...new Set([...hintsSeen(), id])])); } catch { /* this run only */ } };
