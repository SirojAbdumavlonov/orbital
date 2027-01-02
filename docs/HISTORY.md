# Status history

What each release was checked with, and what was not verified at the time.
Old entries are records, not the current state.

## Status (put my project online; unreleased, 2027-01-02)
- Live on the Ubuntu test server: a private repository by its key (Python service, a setting missing and then corrected, code fetched again), a folder of this computer put online and deployed again, a page project built with a downloaded Node.js 24, a Dockerfile project; also the deploy, service and website tests, with a hidden file refused by the new site.
- On GitHub's runner the home folder has a default ACL, which overrules umask: the project key was readable by others and ssh ignored it. `key_script` now sets the modes itself (the live test checks 600).
- Known random failure there, older than this feature: nginx sometimes stops taking a new configuration, and four live tests (certificate, fail2ban, new website, why is it down) fail together. A failed run now prints the logs of nginx.
- The window was looked at in the demo: key, settings, failure and done, in Mono light and Orbital dark, in English, Russian and Uzbek.
- **Not yet verified**: a private repository at the real GitHub or GitLab; real Next.js, Django and other framework projects; adding swap on a server that is short of memory; Rocky Linux and other Red Hat systems; the window in the built app.

## Status (more apps, Find my servers, Podman, remote desktop; unreleased, 2027-01-02)
- Apps: FreshRSS, Actual Budget, Stirling PDF, Jellyfin, Paperless-ngx and Immich were started from their catalogue files in Docker and their pages answered. Pi-hole and AdGuard Home are left out on purpose: they need port 53 open to everyone, which makes a rented server an open resolver.
- Podman: live test `podman_works_as_docker_after_its_docker_command_is_added` on Rocky Linux 9 (`it-docker.sh podman`, Podman 5.8), root's containers and the login user's own; the formats also on Podman 3.4 (Ubuntu 22.04) and 4.9 (24.04). Podman 3.4 lists no networks.
- **Not yet verified**: Open WebUI with Ollama started (too little disk here; Compose accepts the file), Tailscale on a real network, a real Proxmox server (parsers are tested with output in the documented form), opening a real VNC or RDP desktop, a Podman container's terminal by hand.

## Status (AI sessions; unreleased, 2027-01-01)
- Live test `ai_sessions_start_report_and_stop` on Ubuntu 24.04 with a stand-in program: start, a task with quotes and `$()` passed as one argument, working, waiting, ready, ended, stop, the task not in the log.
- The real Claude Code 2.1, Codex 0.180, OpenCode and Antigravity CLI, installed there with the commands Orbital offers: all found, started and read correctly on their first screens. Claude Code's first menu has no numbers, so a menu's key help counts as a question too. OpenCode was also seen working and finishing an answer.
- **Not yet verified**: permission questions and long tasks of a signed-in Claude Code, Codex or Antigravity CLI; the tab in the real app; servers with tmux older than 3.4.

## Status (hiding servers in the sidebar; unreleased, 2027-01-01)
- Checked in the demo: hiding a group and a server, Undo, a connected server staying until it disconnects, Show hidden, showing again, a reload, the narrow sidebar, both looks, light and dark, Russian. 620 vitest tests.
- Also merged: rusqlite 0.44, png 0.18 and the website publishing steps (configure-pages 6, upload-pages-artifact 5, deploy-pages 5). **Not yet verified**: those steps, which run only when Demo site is started by hand.

## Status (library updates; 3.20.0, 2027-01-01)
- Moved together, because one at a time they refuse each other: React 19, Vite 8 with plugin-react 6 and Vitest 4, xterm.js 6 with its add-ons, Monaco 0.58, the Tauri crates and their npm halves, suppaftp 13, rustls 0.23.49 and the other minor Rust updates.
- xterm.js 6 no longer turns Alt+arrow into word jumps (`altArrow` in `lib/termClipboard.ts` does it now, tested) and draws its own scrollbar (styled in `styles.css`). Vitest stays at 4: version 5 refuses Node 25.
- rustls calls its ring provider deprecated (no post-quantum key exchange). Kept in one place, `tlsinspect::ring_provider`: switching means lettre, reqwest and suppaftp too.
- 615 vitest tests, typecheck, build (1.05 MB at startup), 568 engine tests, clippy, live storage tests (FTP, WebDAV, S3), all 97 live SSH tests on Ubuntu 24.04 (the firewalld and Mosh servers were not started, so those did nothing). In the demo: all server tabs, the terminal, the editor and its diff, without console errors; the production build too.
- GitHub built and tested it on macOS, Windows and Linux (the .deb installed and started). The terminal and editor were tried by hand in the real app on macOS.
- **Not yet verified**: the terminal and editor by hand on Windows and Linux.

## Status (Cloudflare domains again; unreleased, 2026-12-31)
- Engine, commands, Domains page, New website, demo. `dns_mock.rs` runs connect, list, create, change, delete, audit and the Touch ID gate against a fake Cloudflare. In the demo: connecting (wrong token, empty account), records, look-up, New website saving two records and reading them back.
- The real API refuses made-up tokens the way the client expects. Tried by hand with a real Cloudflare account in the development build on 2026-12-31: reported working.
- **Not yet verified**: New website saving records at the real Cloudflare; a domain that is still pending there.

## Status (Mono, faster opening and lists; unreleased, 2026-12-29)
- 608 vitest tests, typecheck, build (0.99 MB at startup), 561 engine tests, clippy; live SSH tests on Ubuntu 24.04: 96 of 97 in one run, and the last (`updates_list_and_refresh`, the container could not reach the package server) passed when run again.
- Measured over a link with 50 ms round trips (debug build, `how_long_opening_takes`): opening a server 0.90 s to 0.55 s, a file 385 ms to 275 ms.
- Measured in the demo (development build): typing in Processes with 600 rows 17 ms to 3 ms a letter, moving its priority slider 13 ms to 2 ms, typing in Services with 400 rows 22 ms to 2 ms.
- Mono: every text, state and accent colour in light and dark is in the contrast test. Looked at in the demo: Home, Files with the editor, Monitor, Docker, a terminal, Settings, Add server.
- Mono became the default the same day. All 45 tool pages were measured in the demo in light and dark for text contrast and leftover colours; six were looked at. Preferences saved before Mono start in it; a picked dark style keeps the Orbital look (unit test).
- **Not yet verified**: Mono in the built app and on Windows and Linux; dialogs other than Add server.

## Status (trash, compare, rename, Ask AI about files; unreleased, 2026-12-29)
- 591 vitest tests, typecheck, build (0.99 MB at startup), 561 engine tests, 11 app tests, clippy; all 96 live SSH tests on Ubuntu 24.04 (the firewalld and Mosh servers were not started, so those two did nothing).
- Live on Ubuntu 24.04: delete to the trash and back, root's files, another disk refused with nothing touched, never over something new.
- Demo: trash with Undo and its window, rename preview with a bad name, comparing and swapping two files, Ask AI from the editor and with a server summary, Ask AI from Home with no server open to agents, grouped lines in a service's log, a path opened from a terminal at its line, hidden values.
- **Not yet verified**: any of it in the built app; the question for all servers inside a real AI program; the three new agent tools over MCP (the engine calls they use are covered live, their filtering by unit tests); a trash older than 30 days being emptied.

## Status (files, Update all, more Ask AI; unreleased, 2026-12-29)
- 574 vitest tests, typecheck, build (0.97 MB at startup), 556 engine tests, clippy; all 95 live SSH tests on Ubuntu 24.04 (the firewalld and Mosh servers were not started, so those two did nothing).
- Live on Ubuntu 24.04: folder sizes, quick look (picture, both ends of a log, a root-only file), moving with sudo and never over something, 1,200 links listed in 65 ms.
- Demo: sorting, picking several, quick look, duplicate, moving two files, deleting several (the question only), a folder of 5,000 files (39 rows drawn), Update all with one app left out, undo of a config and a rename, Ask AI from Checkup and from a command.
- **Not yet verified**: any of it in the built app; Update all against real apps (each step is the safe update tested live before); the ready questions inside Claude Code, Codex or Gemini CLI; an agent's app update approved by hand in the app.

## Status (safe updates, dates in Files; unreleased, 2026-12-29)
- Safe updates: engine, server script, window, demo, translations. Live on Ubuntu 24.04 with Docker 29 and Compose 2.40: a good update and going back with its data, a version that fails and undoes itself, the script killed halfway and then put back by hand, the Stop button, a lost connection, too little room, a disk that fills up during the copy, a pruned old image.
- **Not yet verified**: an update in the built app against a real app, a real database image, a server without systemd, Podman, SELinux labels, a restart of the whole server during an update (only the script was killed). Release notes were read from GitHub for Traefik, Grafana, Redis and Immich versions (`real_notes`, ignored by default).

## Status (Ask AI without an API key; unreleased, 2026-12-28)
- 550 vitest tests, typecheck, build (0.95 MB at startup), Rust unit tests, clippy. Live SSH: 91 passed on Ubuntu 24.04, among them `ai_agent_tools_read_a_real_server` (all eight new tools over HTTP with the key); the firewalld and Mosh servers weren't started, so those two tests did nothing.
- Claude Code 2.1.358 for real: starts through the engine in a terminal (`opens_the_real_program`), takes the key from the environment (checked with a small stand-in MCP server, which got it), keeps its own settings unchanged, and `claude mcp add` works with the arguments of one-click connect (in a separate settings folder).
- Demo: the window's three ways, the panel in both themes, a question from ⌘K, an error message, no AI program found, Settings.
- **Not verified**: a whole conversation with a real server in the built app; Codex and Gemini CLI (not installed here: their options come from their source code and docs); Windows and Linux. Copilot CLI isn't offered, because its docs don't say whether it takes the key from the environment.

## Status (review of everything since 3.14.0; services after a start, faster Changes; 3.15.0, 2026-12-25)
- The first 3.15.0 build (2026-12-24) was never published; this one replaces it under the same number. 539 vitest tests, typecheck, build. Live SSH: 88 of 90 in one run; the other 2 failed because the temporary folder's cleaner had taken a test key's public half, and passed after `it-docker.sh`/`it-sshd.sh` learned to make both halves again. Clippy 1.101 clean. `serviceView` checked against `systemctl show` of real services: one that exits, two that keep restarting, a oneshot, a healthy one. No page in the demo holds the main thread for 50 ms (Changes did, for 190).
- **Not verified**: frame rate on a real screen (the demo pane was throttled); a real Telegram message about a cron job.

## Status (failed cron jobs, what runs after a container restart; 3.15.0, 2026-12-24)
- 536 vitest tests, typecheck, build (0.94 MB at startup), the watcher's selftest on Python 3.6 and current. Live on Ubuntu 24.04 (`failed_cron_jobs_are_noticed`): a failing and a working job, recording switched on through the engine, one alert, the line taken out with the watcher. The restart report was checked against `docker inspect` of a real container that runs and one that exits. Demo-checked in English, Russian and the light theme.
- **Not verified**: a real Telegram message about a cron job; a real container with a slow health check.

## Status (tabs that fit, one notification, simpler sidebar, Home cards, columns beside a panel; unreleased, 2026-12-24)
- 531 vitest tests, typecheck, build (0.94 MB at startup). Demo-checked at 800, 1024 and 1440 px: nothing cut off in nine lists with the panel open or closed, the tab menu, dragging a tab and a card, hiding a card, the bell, More; also in the light theme, with the folded sidebar and in Russian.
- **Not yet verified**: not tried in the installed app (WKWebView), on Windows or on Linux, nor with the keyboard and a screen reader. Uzbek texts weren't looked at on screen.

## Status (automatic reconnect, certificate names, connecting, renewal repair; unreleased, 2026-12-24)
- Rust unit, parser and vitest suites, Clippy, build. All 89 live SSH tests passed on Ubuntu 24.04 (the firewalld and Mosh ones skip there and weren't run on their own servers), the certificate ones with certbot 2.9.0 and a stand-in for Let's Encrypt. Demo-checked: both states in the list, connecting, repairing, adding and removing names, the visitors check (also at the end of New website), reconnect with the window hidden and selected.
- **Not yet verified**: no real certificate was extended or replaced through Orbital (that needs a public domain); Apache wasn't tried; reconnect wasn't tried on a connection that really dropped.

## Status (transfers, wildcard certificates, firewalld, own model, security keys, tmux windows, Mosh, motion; 3.14.0, 2026-12-23)
- Rust, mock-server and vitest suites, Clippy on both crates, build. All 88 live SSH tests passed on the Mac: Ubuntu, Rocky Linux 9 for firewalld (`it-docker.sh rocky`) and `mosh-server` (`it-docker.sh mosh`), Mosh also with 20% of packets lost.
- Demo-checked: the tmux and Mosh menu, firewalld, wildcard certificate form, own model setup, new key on a security key and the touch note, closing menus, messages coming and going.
- **Not yet verified**: no real security key was tried, only a software one signing in to a real sshd; the USB part has never spoken to hardware. No real Ollama or LM Studio, only a mock. No real wildcard certificate (needs a domain and a DNS token). Mosh was tried against `mosh-server` 1.4.0 on Ubuntu only, with the network silenced in a unit test, not by a real Wi-Fi change or sleep. The motion was checked in the demo (Chromium), not in the installed app's WKWebView.

## Status (reconnect, Docker prune, file tools, newer images, commands, shortcuts, certificates; 3.13.0, 2026-12-23)
- Rust, mock-server (certificate: none, expired, not yet, other key, unreadable, refused, accepted) and vitest suites, Clippy on both crates, build. Demo-checked: reconnect with an open terminal and an unsaved file, command list, finish message, `exit` then Enter, prune, changing a shortcut.
- All 82 live SSH tests passed on the Mac (`it-docker.sh`), one of them a real prune of a container, image, network and build cache.
- Added after that: search inside files, archives, owners, newer images. Unit tests, two live tests (`files_searched_packed_and_given_away`, `newer_container_images_are_found`, the second against Docker Hub), demo-checked.
- **Not yet verified** (these): Update… on a real Compose project, private registries. On BusyBox only the main commands were tried by hand: its grep may list a line from a binary file.
- **Not yet verified**: not tried in the installed app: a real dropped connection, tmux picking up again, GPU context release with many terminals, notifications. No real CA or agent certificate. The redraw savings were not measured.

## Status (Server alerts, uncommitted as of 2026-12-02)
- Watcher selftest, unit tests, `watch_mock.rs` (blocked → stops, test resumes; revoked token; 429; 502; nothing listening; supergroup migration; damaged config/state), notify mock (blocked chat skipped until Test), and the live test in Docker (install with Python missing, timer runs, failed unit found, message kept while Telegram is unreachable, pause/resume, nothing left after remove, token never in audit/log/unit). Demo-checked in both themes.
- **Not yet verified**: never sent to the real Telegram; the cron path (no systemd), Alpine/BusyBox df and RHEL/CentOS 7 (Python 3.6) only reasoned through; the AI agent 1.4.1's blocked pause only self-tested; release notes fix applies from the next release.

## Status (1.16.0: Explain this, Settings search, keyboard rows, contrast, connection help, crash guards; 2026-12-02)
- Unit, vitest and mock-provider tests; demo-checked in both themes (Explain setup, refused key, review, Stop, answer; Settings search and ⌘K; service rows by keyboard; changed-address note). The debug Mac app started with a temporary HOME (window shown, page loaded, real data untouched).
- **Not yet verified**: Explain has never called the real Claude or OpenAI API. The new screens haven't been used in the packaged apps (WKWebView/WebView2/WebKitGTK); row keys haven't been tried with a screen reader.

## Status (1.8.0: processes, disks, packages, certificate check, timers; 2026-11-27)
- Unit tests for all five modules (ps parsing/elapsed/details/protection, lsblk/df/fstab/SMART + warnings, package list/search/plan/essential/commands, certificate description + a local TLS server trusted and not, timer validation/rendering/calendar) and `parseTarget` (vitest). Live tests (CI only): `processes_list_renice_and_signal`, `disks_and_packages_read_and_guard`, `systemd_timer_create_and_remove`. Demo-checked: every screen.
- **Not yet verified**: no real server in the app; dnf's dry-run table parsing has only seen a sample; SMART on real hardware; package installs that ask questions (debconf) despite noninteractive.

## Status (1.7.0: SQL console, SSH hardening, security audit, kernel tuning, terminal recordings; 2026-11-26)
- Unit tests for all five modules (sysctl parsing/validation/scripts, hardening render/lockout/effect, audit findings, SQL CSV/TSV/errors/scripts, cast files/UTF-8/registry) and `lib/cast.ts` (vitest). Live tests (CI only): `kernel_tuning_writes_loads_and_removes_its_file`, `ssh_hardening_refuses_lockout_and_writes_its_dropin`, `security_audit_runs`, `sql_console_refuses_bad_input_and_runs_queries` (psql only if installed), `terminal_recording_writes_a_cast_file`. Demo-checked: every screen.
- **Not yet verified**: none of it has run against a real server in the app; the SQL console against MySQL and inside containers, the hardening reload on systems where the unit is `sshd`, and a recording of a long session (file size, playback speed) are untried.

## Status (Apps catalogue and more installable software; uncommitted as of 2026-11-25)
- Unit tests: every app binds 127.0.0.1 only, uses its secrets only as `${VAR}`, `.env` values random and absent from the file, names/ports refused, preflight blockers, scripts valid sh; `docker compose config` accepts every app file (when Docker is on the machine; it ran on macOS). Install list ↔ CATALOG and scripts. Live (CI): `app_installs_privately_with_secrets_only_in_env` (Vaultwarden: taken port/bad name/unknown app refused before writing, .env 0600 with the token, token not in compose.yaml or the audit log, listening on 127.0.0.1). Demo-checked: gallery, install with password shown once, Open/Publish, port refusal, memory override, new "+" entries.
- **Not yet verified**: none of the ten apps has been installed on a real server (image tags `lts`/`latest`, first-run notes); the new packages (caddy on older Debian, golang-github-prometheus-node-exporter needing EPEL on RHEL, docker-compose-v2 names) have never been installed; Open's browser launch through the opener scope is untested in the packaged app.

## Status (New website; branch claude/peaceful-proskuriakova-a74401, 2026-11-16)
- Engine (`website.rs`, `Engine::website_plan`/`create_website`, audited as `website.create`), Tauri commands, the four-step dialog and the demo mock are done. 8 new unit tests (validation, both templates parsed back with `nginx::parse_dump`, probe/plan/blockers). Every step was walked through in the demo: Cloudflare records, the manual-records path, waiting, both templates, refused port/folder/already-served name, create, certificate, nginx tab refresh.
- **Not yet verified**: never run against a real server. `new_website_server_block_is_written_validated_and_rolled_back` (live_ssh, `ORBITAL_IT_NGINX=1`, CI installs nginx) has not run: it needs Linux with nginx. The `conf.d` layout (RHEL, nginx.org packages) has only been unit-tested. Real Cloudflare record creation from this dialog and a real Let's Encrypt issuance through it are untried. AAAA records aren't created (IPv4 only).
## Status (SSH keys, snippets, config versions; uncommitted as of 2026-11-17)
- SSH keys tab (`SshKeysView`, in `ALWAYS_TOOLS`), Snippets page (`SnippetsView`, migration v7 `snippets`), editor Versions dialog (`VersionsDialog` in FilesView). Unit tests for key parsing, generation (loads back with russh, 0600, passphrase), lockout, snippet params/quoting/validation/storage and backup names. Live tests `authorized_keys_add_remove_and_lockout_guard`, `snippet_runs_with_quoted_parameters`, `config_backups_are_listed_read_and_restored` (CI only so far). Checked in the demo.
- **Not yet verified**: none of the live tests has run yet (they need the CI sshd). Generated keys haven't been used to sign in to a real server. authorized_keys with `AuthorizedKeysFile` set elsewhere than ~/.ssh is not handled.

## Status (uptime monitoring, 2026-11-16)
- Engine, Tauri layer, UI and demo mock done. Unit tests cover evaluation, transitions, the certificate warning, DER expiry parsing, validation and storage; `tests/uptime_mock.rs` runs HTTP and TCP checks against local mock servers (alerts, audit, restart without re-alerting, the scheduler). The ignored `https_check_reads_the_certificate_expiry` (needs the internet) passed once against example.com. Checked in the demo, incl. the simulated outage, toasts, nginx suggestions, pause and light theme.
- **Not yet verified**: the real macOS notification (the app hasn't been launched with this change; unsigned dev builds may need notifications allowed in System Settings). Checks only run while Orbital is open; there's no background agent.

## Status (import from ~/.ssh/config, 2026-11-16)
- Engine (`ssh_config.rs`, `Engine::ssh_config_preview`/`import_ssh_config`), Tauri commands, `SshImportDialog` (opened via `store.importingSsh` from Welcome, the sidebar "+" menu and ⌘K) and the demo mock are done; 15 new unit tests pass; the dialog and import were checked in the demo.
- **Not yet verified**: never run against a real user's config in the app. Not imported: `Match` blocks, `CertificateFile`, forwards, `${ENV}` and `%l`-style tokens in IdentityFile, ProxyCommands other than `ssh -W %h:%p`. Hosts without IdentityFile become ssh-agent profiles.

## Status (1.3.5: move containers between servers, install supported software; uncommitted as of 2026-11-21)
- Unit tests: plan from a grafana-like inspect (ports, volume, bind, host paths skipped, network, labels without compose, user, caps, memory, entrypoint; env never on the command line), refusals (container: network, bad name), quoted commands and preflight parsing, tar in/out; install list ↔ CATALOG, scripts valid sh, fixed package names. Live (CI): unknown install id refused, move to the same session refused. Demo-checked: You may try → install → tab opens; Move dialog preview, clashes with overwrite, progress, done.
- **Not yet verified**: a real container has never been moved (needs two Docker servers): docker save|load and tar streams through `pipe`, sudo password on streamed stdin, volume mount points on the target, pull by digest then tag. Installing has never run on a real server (apt/dnf, `moby-engine` on Fedora, postgresql initdb on RHEL).

## Status (1.3.3: opt-in usage statistics, README for the public launch; uncommitted as of 2026-11-21)
- Unit tests: payload fields are exactly the fixed list, answer/id storage, no key = nothing sent, UTC timestamp. Demo-checked: first-run question, Settings → Privacy switch.
- **Not yet verified**: `stats-server/install.sh` has never run on a real server; nothing is sent until the `ORBITAL_STATS_URL` repository variable points at a deployed server behind HTTPS. Checked locally: post, refusal of bad events, auth, summary and dashboard.

## Status (1.3.2: tools in Docker containers, Network check, hourly update checks; uncommitted as of 2026-11-20)
- Unit tests: container-only processes don't count, `image_tool`, `add_containers`, `in_container_args` + the prelude under sh, netcheck commands/summaries. Live (CI only): bad container name refused, network port check against the test sshd, DNS. Demo-checked: MongoDB only in a container, Redis server/container picker, Network check (open port, failed HTTP, recent chips).
- **Not yet verified**: never run against real database/Redis/httpd containers (alpine images without bash/runuser, bitnami images, mongo with auth). Container processes are told apart by `/proc/PID/cgroup`; rootless Podman or unusual cgroup names may still count as host.

## Status (1.3.1: agent fixes and model choice, Add a tab, Files bookmarks/find/folder download, log panes; 2026-11-20)
- Unit tests: agent model list/provider errors/scripts, filetools (find, tar), `docker::logs_args`, `services::journal_command`, `lib/logs.ts` (vitest). Live tests extended (CI only): agent set model/daily/test, `find_files_and_download_a_folder`, container/unit log ranges refused or read. Demo-checked: model dialog and update banner, Add a tab, bookmarks, find, folder download, Docker VSplit (drag, fold), live logs, time range, filter, save.
- **Not yet verified**: never run against a real server in the app: folder download of a large tree, `journalctl --since @N` on old systemd, `docker logs --since/--until` with a real daemon, and the agent's new commands against real Telegram/AI keys. Saving a log uses the save dialog + `save_text` (untested in the packaged app).

## Status (1.3.0 work: AI agent in Telegram with alerts; 2026-11-19)
- Engine/Tauri/UI/demo done. Tests: agent.rs unit tests (setup validation, config JSON, scripts free of secrets, pair codes, status parsing, the Python `selftest`), live `ai_agent_installs_pairs_and_removes` (CI: real venv + SDK install, 0600 config, service up, pairing code, status without keys, remove). Demo-checked: Check, Install with steps, pairing code countdown, paired state, activity.
- **Not yet verified**: never run against real Telegram or a real Claude/OpenAI key (the conversation loop, approvals via inline buttons and alerts have only been reasoned through and the pure parts self-tested). The OpenAI default model name ("gpt-5") is an assumption; it can be changed in the setup.

## Status (1.2.0 work: port forwarding UX, tmux, container shell, disk cleanup, stop process, mouse/folder history, connect dedupe; 2026-11-18)
- Unit tests: terminal launch commands and tmux ls, cleanup scan/commands, published ports (vitest). Live tests (CI only): `tmux_session_survives_closing_the_terminal` (CI installs tmux), `cleanup_scan_and_stop_process`. Demo-checked: one tab for repeated clicks, mouse back/forward through folders, Docker forward + Shell, tmux menu/reattach, Port forwarding form, Disk cleanup Free.
- **Not yet verified**: the macOS native mouse-button monitor (`watch_mouse_buttons`) has only been compiled, never clicked with a real mouse; cleanup actions never run against a real server.

## Status (1.1.1: stop jobs, updates, checkup, accent, multi-send, certbot sleep fix; 2026-11-18)
- Unit tests: progress cancel, updates parsers, certbot busy, checkup (vitest). Live tests added (CI only): `stopping_a_job_ends_its_command_on_the_server`, `updates_list_and_refresh`. Demo-checked: Stop, Checkup, Updates, accent, multi-send.
- **Not yet verified**: installing updates and rebooting have never run against a real server (only the mock); whether every sshd honours the SIGTERM channel request (the live test checks OpenSSH in CI).

## Status (1.1.0 work: jobs, send to server, config file choice, terminal suggestions; uncommitted as of 2026-11-17)
- Engine: `progress.rs` (3 unit tests), transfer meter in sftp.rs, steps in certbot/service/container/compose/backup/website/copy, `history.rs` (4 unit tests), `ssh_config::Context::config_path` (unit test); live tests `job_progress_streams_lines_and_transfers` and `shell_history_for_suggestions` added (run in CI only). UI checked in the demo: certificate renewal progress, the "done" toast with Show and the Jobs list, Send to server (connect on the spot, folder browser, background), terminal suggestions (next step after `sudo nginx -t`, history prefix + →), import from another config file.
- **Not yet verified**: never run against a real server in the app (the live tests are CI-only); the system notification for jobs finishing in the background is untested; jobs can't be cancelled yet.

## Status (install scripts, 2026-11-17)
- `install.sh` (macOS/Linux) and `install.ps1` (Windows) install the latest release (or `ORBITAL_VERSION`) after checking GitHub's SHA-256 `digest` for the file; downloads by curl/PowerShell carry no quarantine flag or Mark of the Web, so Gatekeeper and SmartScreen don't warn for the unsigned builds. `install-scripts.yml` runs them on every platform on release and on script changes. release.yml's last step appends the commands to the release page (not to latest.json's notes). install.sh was checked on macOS (installed, no quarantine, starts); the Linux and Windows paths have only run in CI.

## Status (Linux, 2026-11-17)
- `tauri.linux.conf.json` (deb, rpm, AppImage; plain window frame), `data_home` → `~/.local/share/orbital`, `vault::parse_machine_id` rejects empty/"uninitialized" machine-ids, `prepare_platform` (called first in `main`) sets `WEBKIT_DISABLE_DMABUF_RENDERER=1` unless set. `scripts/linux-bundles.sh` picks the bundles (no .rpm for a version with `-`, which RPM rejects). `scripts/linux-smoke.sh` installs the .deb, starts it under Xvfb in a fresh HOME, checks the data folder (0700) and vault (0600), then removes it. CI's `linux` job (ubuntu-22.04) and release.yml's `linux` job (after Windows, same draft) run it.
- **Not yet verified**: never run on a real Linux desktop (only headless under Xvfb); the updater on Linux (AppImage self-replace, deb/rpm via pkexec) is untested; only x86_64 is built (no arm64).

## Status (Windows; uncommitted as of 2026-11-16)
- Windows support: `tauri.windows.conf.json` (NSIS, per-user, WebView2 bootstrapper, plain window frame), `vault::machine_id` reads MachineGuid, `ssh::open_agent` uses the OpenSSH pipe or Pageant, `ssh::home_dir` falls back to `USERPROFILE`. UI: `lib/platform.ts` (`isMac`, `mod`, `KEYS`, `navKey`, `data-platform` → `--lights-w`), Ctrl shortcuts skip the terminal, "this computer" wording, Touch ID hidden off macOS. CI and release.yml have Windows jobs (release: after macOS, same draft via `releaseId`).
- **Not yet verified**: nothing has compiled for Windows yet (it can't from macOS: ring/SQLite need Windows headers); the first CI run is the first build. Unit tests may assume Unix paths. Never installed or run on Windows; agent sign-in, the vault key and the updater on Windows are untested. Unsigned: SmartScreen warns.

## Status (Domains/DNS; uncommitted as of 2026-11-16)
- Engine, Tauri, UI and demo done (provider accounts removed 2026-12-18). Unit tests for names, DoH parsing and matching; `tests/dns_mock.rs` runs accounts → records → checks → audit → gate against a local fake Cloudflare and DoH resolver. The certificate dialog's `DnsReadiness` uses `dns_points_here`.
- **Not yet verified**: never run against the real Cloudflare API or the real 1.1.1.1/8.8.8.8 DoH endpoints. Only Cloudflare is supported; CAA/SRV/NS records are listed but can't be created or edited.

## Status (in-app updates; uncommitted as of 2026-11-15)
- tauri-plugin-updater + plugin-process. `lib/updates.ts` (`useUpdates`, `useUpdateChecks`: 8 s after launch, every hour, and on focus/visibility if the last check is 20+ min old; setting `autoUpdates`); Settings → Updates; ⌘K "Check for updates…"; nothing installs without a click. `tauri dev` builds never check (`updatesDisabled`); the demo still mocks the flow. The repo is github.com/SirojAbdumavlonov/orbital; until a release is published there, latest.json is a 404. The updater pubkey is in `tauri.conf.json`; the private key is `~/.tauri/orbital-updater.key` (no password, not in the repo) and must become the `TAURI_SIGNING_PRIVATE_KEY` secret. `release.yml` writes the endpoint (`https://github.com/<RELEASES_REPO or this repo>/releases/latest/download/latest.json`) and `createUpdaterArtifacts` into the build via `--config`; local builds don't need the key. Release notes come from the version's CHANGELOG section.
- **Not yet verified**: no update has been installed end to end (needs two published releases on a real GitHub repo, which doesn't exist yet). The local signed build was checked; the demo mocks check, download and restart.

## Status (FTP/WebDAV/S3, deploy, logs, tunnels; uncommitted as of 2026-11-15)
- Implemented in the engine, Tauri layer, UI and demo mock. 105 unit tests pass (incl. two AWS SigV4 reference signatures and PROPFIND parsing). Live: `tunnels_logs_and_deploys` passes against the local sshd; `live_storage` passes against pyftpdlib, WsgiDAV and moto (FTP, WebDAV, S3 incl. folder rename, buckets, uploads of folders, the audit trail, and FTPS refusing a server without TLS).
- **Not yet verified**: real AWS, B2, R2, GCS, Wasabi, Spaces and Nextcloud have never been tried (moto doesn't check signatures; region redirects are untested). FTPS has never connected successfully (no TLS test server). No upload progress; S3 uploads over 5 GB are refused (no multipart). SMB and OAuth drives (Dropbox, Google Drive, OneDrive, Box) are not done.

## Status (1.0.0: databases, Apache, HAProxy, users; uncommitted as of 2026-11-15)
- The project folder is `~/IdeaProjects/orbital` (renamed from `outpost` on 2026-11-15).
- Engine, Tauri, UI and demo done; 75 unit tests and 13 live tests pass on macOS. `user_lifecycle` (needs root on Linux, `ORBITAL_IT_USERS=1`, set in CI) has not run yet. Database backups, Apache site toggling and HAProxy state changes have only run against fixtures and the demo, not real servers.

## Status (security tabs and GitHub setup, uncommitted as of 2026-11-15)
- Firewall (ufw), Fail2ban, HTTPS certificates (certbot), SSH server review and Open ports are implemented in the engine, Tauri layer, UI and demo mock. 54 unit tests pass; `security_views_read_and_bad_input_is_refused` passes live on macOS (ports via `lsof`). Every new screen was checked in the demo, including the lockout dialog, the self-ban refusal, the certificate-in-use check and nginx → "Get HTTPS certificate".
- GitHub: `release.yml` (tag `vX.Y.Z` → draft release with a universal .dmg; signs when `APPLE_*` secrets exist), issue/PR templates, Dependabot, CHANGELOG, CODE_OF_CONDUCT. CI now runs `cargo fmt --check`, installs ufw/fail2ban/certbot and sets `ORBITAL_IT_UFW=1 ORBITAL_IT_FAIL2BAN=1`, and runs clippy on the app crate on macOS.
- **Not yet verified**: `ufw_rules_add_change_delete_and_lockout_guard` and `fail2ban_ban_and_unban` have never run (they need Linux with ufw/fail2ban; CI will run them). In particular, whether `ufw insert N` keeps an edited rule's position when it has an IPv6 copy. The parsers for `ufw status`, `fail2ban-client`, `certbot certificates`, `sshd -T` and `ss` have only seen sample output. Certificate issuance has never run against Let's Encrypt.
- The git author email is a placeholder (`sirojiddin@users.noreply.local`).

## Status (tool tabs, nginx view, folder upload, server-to-server copy; uncommitted as of 2026-11-15)
- Implemented in the engine, the Tauri layer, the UI and the demo mock. 31 unit tests pass; 7 live tests pass on macOS against a local key-only sshd (incl. `folder_upload_and_copy_between_servers` and `detects_installed_software`). The new screens were checked in the demo.
- **Not yet verified**: the nginx parser has only seen a fixture, never a real `nginx -T`. Tool detection ran only against macOS (sshd found); systemd unit detection is untested live. Transfers have no progress display. Nginx site enable/disable is not implemented.

## Status (after v0.1: jump hosts and the Touch ID gate, uncommitted as of 2026-11-15)
- Jump hosts and the Touch ID gate are implemented in the engine, the Tauri layer and the UI. 26 unit tests pass. On macOS against a local key-only sshd, the key-based live tests pass (jump route incl. SFTP, endpoint-bound fingerprint acceptance, bastion key change refused, gate with a saved key passphrase).
- `cargo check -p orbital` (the Tauri crate) now compiles on macOS; the app itself has still not been launched there.
- **Not yet verified**: `jump_host_asks_for_each_hops_own_password` and `full_workflow_password_auth` need password login (Linux/CI sshd) and have not been run since these changes. The real Touch ID dialog has not been exercised: run `cargo test -p orbital-core presence -- --ignored`, and try the toggle in the app.
- Rust was installed with rustup on 2026-11-15 without touching the shell profile; use `~/.cargo/bin/cargo` or add `~/.cargo/bin` to PATH.

## Status (v0.1, first commit)
- Verified: 16 unit tests and 3 live tests against a real OpenSSH server (password, key and encrypted-key auth; host-key trust and MITM refusal; SFTP; conflict detection; sudo; privileged safe save with rollback; metrics; terminal; audit-chain integrity). The frontend type-checks, its 5 tests pass, and the build succeeds. Every screen was reviewed in a browser via the demo.
- **Not yet verified**: the app has never been built or run on macOS (it was developed on Linux, where the Tauri crate compiles). systemd and Docker were tested only against fixture output, not live. ssh-agent auth has not been tested live.
- Known dev-only issue: under React StrictMode, xterm logs "Cannot read properties of undefined (reading 'dimensions')" when a terminal mounts and unmounts quickly.
- Git author email is a placeholder; fix it with `git commit --amend --reset-author`.

## Next steps (see docs/ROADMAP.md)
1. First `npm run tauri dev` on macOS and fix anything platform-specific (ssh-agent socket, WKWebView quirks)
2. Live-test systemd and Docker against a real VM
3. Transfer queue with progress; a backup browser (list, diff, restore `*.orbital-bak-*`)
4. Developer ID signing and notarization for distribution
