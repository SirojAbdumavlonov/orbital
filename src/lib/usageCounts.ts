// What is used and how often, for the anonymous statistics: pages opened,
// features used and parts that crashed, each a word from a fixed list. The
// engine drops anything that isn't in its own copy of these lists
// (crates/orbital-core/src/stats.rs; usageCounts.test.ts compares them).

export type Counts = Record<string, number>;
export interface UsageCounts { views: Counts; features: Counts; crashes: Counts }

const KEY = "orbital.usageCounts";
const OFF = "orbital.statsOff";
/** Everything counted between reports, here and in errorCounts.ts. */
const COUNTS = [KEY, "orbital.errorCounts"];

/** Commands that are something a person did, and the feature they belong to. Only successful ones count. */
export const FEATURE_OF: Record<string, string> = {
  connect: "connect", open_terminal: "terminal", safe_write: "safe_save", write_file: "save_file",
  upload: "upload", download: "download", download_folder: "download", copy_between: "copy_between_servers",
  find_files: "find_files", search_text: "search_text", compress: "archives", extract_archive: "archives",
  create_website: "new_website", website_test: "website_test", diagnose_site: "diagnose_site",
  certbot_issue: "certificate", certbot_issue_dns: "certificate", certbot_renew: "certificate",
  container_action: "container_action", compose_action: "compose_action", safe_update: "safe_update", safe_update_back: "safe_update", image_action: "image_action", move_container: "move_container",
  service_action: "service_action", create_service: "new_service",
  install_software: "install_software", install_updates: "install_updates", package_change: "package_change",
  run_deploy: "deploy", project_start: "deploy", create_stack: "stack_action", stack_action: "stack_action",
  backup_database: "backup", run_backup: "backup", save_backup_job: "backup_schedule", restore_backup: "restore", restore_scheduled_backup: "restore",
  cron_change: "cron_change", ufw_add: "firewall_rule", ufw_delete: "firewall_rule", firewalld_add: "firewall_rule", firewalld_remove: "firewall_rule",
  fail2ban_ban: "ban_address", block_address: "ban_address", harden_ssh: "harden_ssh", security_audit: "security_audit",
  run_snippet: "snippet", open_tunnel: "tunnel", open_socks_proxy: "tunnel", explain: "ai_explain", open_ai_program: "ai_program", agent_install: "ai_agent",
  watch_install: "server_alerts", save_uptime_check: "uptime_check", status_page_save: "status_page", sql_query: "sql_query",
  cleanup_run: "cleanup", compare_servers: "compare_servers", generate_ssh_key: "ssh_key", generate_security_key: "ssh_key",
  create_user: "user_change", change_user: "user_change", terminal_record: "recording",
  create_profile: "add_server", import_ssh_config: "import_servers", export_data: "export_data", import_data: "import_data",
  add_domain: "add_domain", reboot_server: "reboot", send_feedback: "feedback",
};
/** Features that aren't one of the engine's commands. */
export const OTHER_FEATURES = ["app_update", "ai_copy"] as const;

/** Parts of the window with a crash guard of their own, by the guard's name. */
export const PART_OF: Record<string, string> = {
  Sidebar: "sidebar", "Server header": "server_header", Editor: "editor", "Folder panel": "folder_panel", "New website": "new_website",
  "Server settings": "server_settings", "Search (⌘K)": "search", Messages: "messages",
};

const blank = (): UsageCounts => ({ views: {}, features: {}, crashes: {} });
/** Adds counts to counts. Pure; tested. */
export const addCounts = (a: Counts, b: Counts): Counts => {
  const out = { ...a };
  for (const [k, n] of Object.entries(b)) out[k] = (out[k] ?? 0) + n;
  return out;
};

/** Nothing is counted, not even on this computer, while statistics are off. */
export const countingOff = () => {
  try { return localStorage.getItem(OFF) === "1"; } catch { return true; }
};
export function setCounting(on: boolean) {
  try {
    if (on) localStorage.removeItem(OFF);
    else {
      localStorage.setItem(OFF, "1");
      for (const key of COUNTS) localStorage.removeItem(key);
    }
  } catch { /* not counted */ }
}

function read(): UsageCounts {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? "null");
    return v && typeof v === "object" ? { ...blank(), ...v } : blank();
  } catch {
    return blank();
  }
}
function write(v: UsageCounts) {
  try { localStorage.setItem(KEY, JSON.stringify(v)); } catch { /* not counted */ }
}

export function countUse(kind: keyof UsageCounts, id: string) {
  if (countingOff()) return;
  const all = read();
  write({ ...all, [kind]: addCounts(all[kind], { [id]: 1 }) });
}

/** A command worked: count its feature, if it is one. */
export function countCommand(cmd: string) {
  if (Object.keys(FEATURE_OF).includes(cmd)) countUse("features", FEATURE_OF[cmd]);
}

/** The counts since the last report, which starts again from nothing. */
export function takeUsage(): UsageCounts {
  const v = read();
  write(blank());
  return v;
}
/** A report didn't arrive: its counts go with the next one. */
export function returnUsage(v: UsageCounts) {
  if (countingOff()) return;
  const now = read();
  write({ views: addCounts(now.views, v.views), features: addCounts(now.features, v.features), crashes: addCounts(now.crashes, v.crashes) });
}
