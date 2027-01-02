# Orbital — context for Claude Code

Orbital (working name) is a macOS desktop app for managing Linux servers over SSH: an SFTP file browser, a Monaco editor with "safe save" for config files, systemd services, Docker containers, agentless metrics, an embedded PTY terminal and a tamper-evident audit log. The goal is a product Sirojiddin can promote as a startup. Competitors: Termius and Royal TSX (Cyberduck only overlaps on SFTP).

## Architecture
- `crates/orbital-core/`: the Rust engine, no UI dependency. `Engine` (engine.rs, plus `engine_*.rs` child modules) is the single entry point, and **every state-changing operation goes through it and records an audit event**. One module per feature. Server work is mostly fixed shell scripts plus pure parsers. ssh.rs connects and runs commands, sftp.rs does files, safe save is config_edit.rs, audit.rs is append-only and hash-chained, profiles.rs and db.rs hold SQLite (numbered migrations), vault.rs holds secrets.
- `src-tauri/`: a thin Tauri 2 command layer (commands.rs, registered in lib.rs), no business logic.
- `src/`: React + TypeScript. `lib/api.ts` mirrors the Rust serde types (camelCase). State is in `store.ts` (zustand). Pages in `views/`, shared parts in `components/`, pure logic (with tests) in `lib/`. `demo/mock.ts` is a fake backend for `npm run demo`.
- Data: `~/Library/Application Support/.orbital` (`-dev` for debug builds; see `data_home` for Windows and Linux): `orbital.db`, `vault.bin`, `.install-key`.
- Other programs: `watch/orbital_watch.py` and the AI agent run on servers, `stats-server/` receives statistics. Their `VERSION` must match the constant in Rust.

**Before changing a feature, search `docs/FEATURES.md` for it.** Past checks and unverified items are in `docs/HISTORY.md`.

## UI conventions
- New page: import it only through `lazyView` (top of App.tsx), give it its own `CrashGuard` with a fixed name. Monaco only through `components/CodeEditor.tsx`. Startup stays under 1.2 MB (`npm run build` checks).
- State a page needs on return lives in the store or `useKept`; hidden server pages are unmounted after 45 s. Never call hooks inside an `&&` chain.
- A new setting: a `Row` in SettingsView and an entry in `lib/settingsSearch.ts`; fixed choices also need a `CHOICES` entry (lib/settings.ts).
- Colours are CSS variables, redefined for the light theme; never hard-code one. `styles.css` holds the base and the Orbital look; the default look, Mono (`data-look="mono"`, `src/mono.css`), redefines them: check new UI in both. Accent as text is `--accent-text`.
- Motion: tokens `--ease-out`, `--dur-fast`, `--dur`, `--dur-slow` (never hard-code a duration; only transform and opacity); `lib/glide.ts`, `lib/exitFade.ts` (a new popover's class goes into `MENUS`), `lib/makeRoom.ts` (messages that push content down), `lib/closing.ts`, `Rows`/`Animated` in components/ui.tsx. Everything respects Settings → Motion and `prefers-reduced-motion` (`reducedMotion()`).
- Long operations use `lib/jobs.ts` `runJob`; data loading uses `useRemote` with `<Skeleton />`; a `PreflightFailed` override goes through `withSafetyOverride`.
- A clickable row only needs class `click` (keyboard support). A side `.drawer` starts with `<PaneClose />`.
- Text: English in code, translated at render (`src/i18n/`). Code never reads rendered text (use `data-en`); strings outside JSX need `tr()`. Never add a dictionary entry for a word people name servers or groups with.
- A new tool: `tools::CATALOG` for detection, `TOOL_VIEWS` for its own view, `TOOL_AREA` in `lib/toolAreas.ts`.
- xterm shares one glyph atlas between terminals: clearing it must redraw all of them (`attachGpuRenderer`).

## Engine conventions
- New server-output parsers go into `tests/parsers_robust.rs`.
- Read-only calls use `exec_inspect` and aren't audited; long commands report `progress::step`/`transfer` and can be cancelled.
- CHANGELOG bullets are `**Title**: what it does.` (the first sentence is what users see in the app). No real IPs, domains or names in the CHANGELOG, tests or demo (the repo is public): use 203.0.113.x, 198.51.100.x and example.com.

## Rules
- A feature that depends on a service (a database, a web server, a cache) looks for it wherever it runs: installed or running on the server (binary, systemd unit, process) and in running Docker containers (`DetectedTool.onHost` / `.containers`; commands inside a container go through `docker exec` with `docker::CONTAINER_PRELUDE`). Never offer only the host version.
- Never change nginx's stock files (`default`, `default.conf`, `nginx.conf`), and never let certbot do it: `Engine::certbot_issue` runs the nginx installer only when `certbot::nginx_install_targets` finds the names in their own site files, otherwise `certonly`. Nor are they deleted (`website::validate_site_file` refuses them); sites (the default one included) are only ever turned off by their `sites-enabled/` link (`website::site_off_script`, `Engine::disable_site`), restored if nginx -t still fails; `website::BROKEN_SCRIPT`/`parse_broken` (`Engine::nginx_broken_sites`, `plan.broken_sites`) find enabled files that break nginx (deleted certificate, dangling link), shown by `components/BrokenSites.tsx` in New website and the Nginx tab.
- A safe update (`safeupdate.rs`) never moves an image tag, stops a container or touches data before its copies are complete, and never deletes copies of an update that ended `stuck` or `interrupted`. A database's new major version has no override.
- Sudo fallback: an action refused as the login user is retried with sudo when the profile allows elevation (`sftp::denied`, `deploy::refused`/`deploy::as_root`, `docker::is_socket_denied`); reads use `exec_inspect`. Arbitrary user commands (snippets, run_command) are never re-run automatically: they set `needs_sudo` and the UI offers "Run again with sudo".
- The app was called Outpost until 2026-11-15. The old name stays on purpose for migrating users: `OLD_HOMES` in `src-tauri/src/lib.rs` (moves the database from `app.outpost.desktop` / `app.orbital.desktop` into `.orbital`) and `.outpost-bak-*` in `config_edit::list_backups`. Don't rename those.
- Any value interpolated into a remote command must go through `shell::quote`. Identifiers (unit and container names) must also pass `validate_unit` / `validate_container`.
- Secrets never go into SQLite, logs or the audit trail, and never into the Keychain: they go to the vault (`VaultStore`), which must not prompt the user.
- Saved credentials are read only through the engine's `GatedStore` (`unlock_for` asks once per launch: `launch_verified`, reset when the gate is switched), never the raw store. Any new code path that reads one must first obtain an `Unlock` via `Engine::unlock_for`, and `ssh::saved_secrets_wanted` must stay in sync with the reads in `SshSession::authenticate`.
- A host-key fingerprint is pinned only for the endpoint the user confirmed it for (`ConnectOptions::accept_host`), and a typed secret is used only for the profile it was typed for. A jump-host route never falls back to a direct connection.
- The tool-detection script is built only from `tools::CATALOG`; never interpolate user or server data into it. Tool views don't write configs themselves: edits go through the editor and safe save.
- Anything that can lock the user out (firewall rules, turning ufw on, bans, sshd) needs an engine-side pre-flight check that fails with `PreflightFailed`; the UI may only override it with `force` after a typed confirmation. ufw deletes go by number only after `verify_refs` matched the rule text. Banning the connection's own address is refused with no override.
- Users' crontabs change only through `crontab -u USER -` (it validates), and only after `cron::apply` found the exact line being changed. "Run now" runs only commands that are in a crontab. System cron files are edited in the editor.
- Secrets for the server (new user passwords) go over stdin via `exec_privileged_with`, never into a script or argv; scripts are what gets audited.
- New engine features need unit tests. Anything that touches a server needs a case in `crates/orbital-core/tests/live_ssh.rs`.
- The default UI style is Mono: black, white and grey, hierarchy from size, weight and grey level, colour only for state (`--ok`, `--warn`, `--bad`), the system font. The earlier look, Orbital (slate-blue graphite, IBM Plex Sans), stays as a choice. The accent (`--amber`: ink in Mono, amber in Orbital, or the user's pick) is only for primary actions, selection and live signal. JetBrains Mono only for paths, commands, code and the terminal.

## Commands
- `npm install`, `npm run tauri dev` (the app), `npm run demo` (UI with mock data at :1430)
- `cargo test -p orbital-core`, `cargo clippy -p orbital-core --all-targets -- -D warnings`
- `npm run typecheck`, `npm test`, `npm run build`
- Releases: `npm run release -- patch|minor|major|beta|X.Y.Z` (bumps every version, dates `## Unreleased` in CHANGELOG, commits, tags), push the tag, publish the draft. See docs/RELEASING.md
- Live storage tests: `bash scripts/it-storage.sh`, export what it prints, `cargo test -p orbital-core --test live_storage -- --test-threads=1`, then `bash scripts/it-storage.sh stop`
- Live SSH tests: `sudo bash scripts/it-sshd.sh` on Linux/CI, export the printed vars, then `cargo test -p orbital-core --test live_ssh -- --test-threads=1`
- Live SSH tests on a Mac: `bash scripts/it-docker.sh` (Docker: Ubuntu 24.04 with systemd, sshd on 127.0.0.1:2222, Fail2ban, ufw, nginx, Docker, git), export the printed vars, run the same cargo command, then `bash scripts/it-docker.sh stop`. The firewalld, Mosh and Podman tests need their own servers: `bash scripts/it-docker.sh rocky`, `mosh` and `podman`. All 103 passed there on 2027-01-02 (without the last two servers). ufw adds a rule for an existing target by updating it in place: the lock-out check models that (`firewall::after_add`).
- Known dev-only noise: under React StrictMode, xterm logs "Cannot read properties of undefined (reading 'dimensions')".
