import type { Guide } from "./tour";
import { KEYS } from "./platform";

// The Handbook's guides. Each is a short tour over the real screens: a step
// names a control to ring (see FINDERS in tour.ts) and, where it helps, where
// to go first. Keep a step to one idea and one sentence of action.

export const GUIDES: Guide[] = [
  {
    id: "first-server",
    title: "Add and open your first server",
    summary: "From an address to a connected server, and where everything lives.",
    needsServer: false,
    steps: [
      { title: "Start with +", body: `Press the + here (${KEYS.newServer}). You need the server's address, your user name and a password or SSH key. Servers you already use in a terminal can be imported from ~/.ssh/config.`, target: "addServer", go: { closeDialogs: true } },
      { title: "Fill in how to sign in", body: "Name it, give the address and user, pick password, key or SSH agent. “Test connection” checks all of it without saving anything.", target: "dialog", go: { addServer: true } },
      { title: "Connect from the sidebar", body: "Click the server to connect. The first time, Orbital shows its fingerprint: compare it with the one your provider shows before you trust it.", target: "serverList", go: { closeDialogs: true } },
      { title: "A tab for each job", body: "Files, Monitor, Terminal, Services and Activity are always there. Everything else you add yourself.", target: "tabs" },
      { title: "Add tools with +", body: "The + lists software Orbital found on this server (Docker, nginx, databases…) and things every server can use: alerts, backups, firewall, users. You can search it.", target: "tabAdd" },
    ],
  },
  {
    id: "alerts",
    title: "Get a message when a server has a problem",
    summary: "Connect a Telegram bot once; every server can then tell you when something fails.",
    needsServer: true,
    steps: [
      { title: "Open the + menu", body: "Server alerts is offered on every server.", target: "tabAdd", go: { closeDialogs: true } },
      { title: "Find it by name", body: "Type “alerts” and open Server alerts.", target: "dialogSearch", go: { addTab: true } },
      { title: "The Server alerts page", body: "First time: connect a Telegram bot (create it with @BotFather, paste its token, pick the chat), then press Install. Orbital sets up a small checker on the server and sends a test message.", target: "page", go: { closeDialogs: true, tool: "alerts" } },
      { title: "What you will hear about", body: "Failed services, crashed containers, a full disk, a broken web server config, failed backups, new SSH logins. A problem must last a few checks before you hear about it, and you hear when it's fixed.", target: "page" },
      { title: "Silence what you don't care about", body: "Each open problem has an Ignore button, and Change settings lets you pick the checks, limits and a daily summary.", target: "page" },
    ],
  },
  {
    id: "safe-edit",
    title: "Edit a config file safely",
    summary: "Change a file with a backup, a check and an automatic way back.",
    needsServer: true,
    steps: [
      { title: "Open Files", body: "Browse to the file. ⇧⌘G (Ctrl+Shift+G) jumps to a path, and ⌘K finds files on all your servers.", target: "tabFiles", go: { tab: "files" } },
      { title: "Open the file", body: "Double-click it. It opens beside the list in an editor with syntax highlighting.", target: "filesList" },
      { title: "Review & save", body: "Saving shows what changed. For nginx, sshd and similar files Orbital checks the new version, keeps a backup, and puts the old file back if the check fails.", target: "editor" },
      { title: "Every version is kept", body: "Config history in the + menu lists every file Orbital kept versions of, compares any of them with now and restores one.", target: "tabAdd" },
    ],
  },
  {
    id: "docker",
    title: "Work with Docker containers",
    summary: "See containers, read logs, restart, set limits or move one to another server.",
    needsServer: true,
    steps: [
      { title: "Open Docker", body: "If Docker runs here, it's in the + menu and already suggested.", target: "tabAdd", go: { closeDialogs: true } },
      { title: "Your containers", body: "Click a container for its logs (live, or a time range), details and Compose files. Start, stop, restart and open a shell from the buttons.", target: "page", go: { closeDialogs: true, tool: "docker" } },
      { title: "More from one container", body: "Limits caps memory and CPU, Forward opens its port on this computer, and Move copies it with its data to another server (Orbital shows what is tied to the old one).", target: "page" },
      { title: "Images, volumes and stacks", body: "Switch the page's mode to see images and volumes, and what's taking the space. Stacks (in the + menu) installs ready-made apps.", target: "page" },
    ],
  },
  {
    id: "website",
    title: "Put a website online with HTTPS",
    summary: "A domain, an nginx site and a certificate, step by step.",
    needsServer: true,
    steps: [
      { title: "Open nginx", body: "It's in the + menu if nginx is installed (Install it from the same menu if not).", target: "tabAdd", go: { closeDialogs: true } },
      { title: "Sites on this server", body: "Every site, its routes and its files. “New website” walks through the domain, the folder and the certificate.", target: "page", go: { closeDialogs: true, tool: "nginx" } },
      { title: "DNS first", body: "The domain must point here before a certificate can be issued. The wizard can create the records at Cloudflare, or tell you what to add by hand, and waits until the world sees them.", target: "page" },
      { title: "Check afterwards", body: "Uptime (in the sidebar) watches the site from this computer and tells you if it goes down.", target: "activityNav" },
    ],
  },
  {
    id: "find-and-undo",
    title: "Find anything and undo a change",
    summary: "The search box, the activity log and what can be put back.",
    needsServer: false,
    steps: [
      { title: "Search everything", body: `${KEYS.commandMenu} opens a box that finds servers, tabs, services, containers, sites and files, and runs quick actions like restarting a service.`, target: "home" },
      { title: "Every change is recorded", body: "The Activity log lists what was changed on which server, when and with what result. It can't be edited.", target: "activityNav", go: { closeDialogs: true } },
      { title: "Put it back", body: "Open a recent service, container or firewall change: a button does the opposite after saying what it will do.", target: "page", go: { page: "activity" } },
    ],
  },
  {
    id: "monitor",
    title: "See how a server is doing",
    summary: "Load, memory, disks, what is using them, and the history behind it.",
    needsServer: true,
    steps: [
      { title: "Monitor", body: "Live CPU, memory, disks and network for the server.", target: "tabMonitor", go: { tab: "monitor", closeDialogs: true } },
      { title: "What is using it", body: "The usage list further down names the programs and services using CPU and memory right now. Stop a runaway one from there.", target: "page" },
      { title: "History", body: "Pick a time range above the charts; point at a minute to see which programs were busiest then. Disk growth shows when a disk will fill.", target: "page" },
    ],
  },
];
