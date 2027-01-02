# Changelog

All notable changes to Orbital are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/).

## Unreleased

## 3.22.0 (2027-01-02)

- **Put my project online**: give Orbital a GitHub or GitLab address or a folder on your computer, and it puts the project on your server step by step. It sees what the project is (Node.js, Python, plain pages, a Dockerfile or a Compose file), asks for the settings it needs, installs what is missing, builds it, keeps it running and checks that it answers. Then it helps you connect a domain with HTTPS. Private repositories get a read-only key, and when something fails Orbital says what to do about it.
- **Deploy from a folder**: a project that came from your computer is updated with the same Deploy button. Orbital copies the folder again, builds it and restarts it.
- **One-page apps in New website**: a checkbox for React, Vue and similar apps makes every address of the site open the app.
- **Hidden files stay private**: new websites made from a folder no longer give files such as .env or .git to visitors.

## 3.21.0 (2027-01-01)

- **AI sessions**: start Claude Code, Codex, OpenCode or Antigravity CLI on a server with one click, in the folder you choose and with a first task if you like. It goes on when you disconnect or close Orbital. The new AI sessions tab shows which ones work, wait for your answer or are done, and a message tells you when one needs you. Orbital asks for no API key: each program signs in with your own account.
- **Seven more apps to install**: Immich (photos), Jellyfin (films and music), Paperless-ngx (documents), Open WebUI with Ollama (private AI chat without an API key), FreshRSS, Stirling PDF and Actual Budget. As before, each app is open only to the server itself until you publish it.
- **Find my servers**: Orbital lists the servers in your Tailscale network, and the virtual machines and containers of a Proxmox server you are connected to. Add opens the form with the name and address filled in, and machines behind Proxmox connect through it. No key is needed.
- **Podman**: a server that runs Podman gets the same containers page as Docker: start and stop, logs, a shell, images and volumes. Orbital adds Podman's own docker command first, after you agree, and never where Docker is installed. Stacks and Apps still need Docker.
- **Remote desktop through a tunnel**: on the Port forwarding page, a desktop (VNC or RDP) that the server offers opens in your computer's own viewer with one click, and nothing is opened in the firewall. Forwarded web pages have an Open button too.
- **Hide groups and servers you don't need now**: right-click a group or a server in the sidebar and choose Hide. Nothing is deleted: Show hidden at the end of the list shows them again, and Home and Jump to… still find them. A hidden server stays in the list while it is connected.

## 3.20.0 (2027-01-01)

- **Newer terminal and editor**: Orbital now uses the latest versions of the libraries behind its terminal, editor and interface. Option+← and Option+→ (Alt on Windows and Linux) still jump by word in the terminal, and its scrollbar stays slim.
- **Newer connection libraries**: encrypted connections, FTP storage and the app itself use up-to-date libraries.

## 3.19.0 (2027-01-01)

- **Your Cloudflare domains in Orbital**: connect Cloudflare on the Domains page and all your domains there appear by themselves, with their DNS records to add, change and delete. Orbital opens Cloudflare's token page with the right permissions already chosen, keeps the token in its encrypted vault, and watches each record you save until the world sees it. If your account shows no domains, Orbital explains why and how to add one. Every change is in the activity log.
- **New website sets up DNS for you**: when the domain is in your Cloudflare account, Orbital shows what will be added or changed and saves it with one click. It never replaces an alias, several addresses or another server's IPv6 address.

## 3.18.0 (2026-12-29)

- **Trash in Files**: Delete now moves files and folders to a trash on the server, with Undo in the notification. They stay there for 30 days and take space until then; the Trash button puts them back or deletes them for good. Hold ⌥ (Alt) to delete at once. Files on another disk than your home folder can't be kept, and Orbital asks before it deletes those.
- **Compare two files**: select two files, or copy one and select another, also on a different server, to see them side by side.
- **Rename several files**: replace text in all the names, add something before or after, or number them. You see every new name first, and nothing is ever replaced.
- **Select several files**: click with ⌘ or Shift (Ctrl on Windows and Linux), or press ⌘A, then copy, download, send to another server, pack or delete them together. Downloads never replace a file you already have.
- **Quick look**: press Space on a file to see it without opening it. It shows pictures, and the beginning and end of a log of any size. The arrow keys go to the next file.
- **Folder sizes**: one button in Files measures what each folder takes and puts the biggest first.
- **Sort files**: click Name, Size or Changed above the list.
- **Move files**: copy files, open another folder on the same server and press ⌥⌘V (Ctrl+Alt+V) or Move here. Nothing is ever replaced. ⌘D (Ctrl+D) makes a copy beside the original.
- **Files from the keyboard**: the arrow keys choose a file, typing its first letters goes to it, and ⌘↑ goes up one folder.
- **Update all**: updates your Docker Compose apps one after another, each as a safe update. Apps with a new major version, possible breaking changes or data that can't be copied are left for you, and it stops if one app needs your help.
- **Ask AI what to do first**: Checkup hands your server to your own AI program, which looks at it and names the three most urgent things. No API key is needed.
- **Ask AI about a command**: the list of commands in a terminal has a button that prepares a command and what it printed for any AI chat, with likely secrets hidden.
- **Ready questions**: Ask AI has questions you can send with one click, such as "Is it safe?" and "What fills the disk?". AI programs connected to Orbital get them as commands too.
- **AI agents can update apps**: they see which containers have a newer image and what fills the disk, and can propose a safe update. It runs only after you approve it.
- **Ask AI about a file**: the editor prepares the file, or the part you selected, for any AI chat. It does the same for a change you haven't saved, and for one the check refused. Likely secrets are hidden.
- **Ask any chat about your server**: a question of your own can now go to ChatGPT, Gemini or any other chat with a short summary of the server: its load, disks, services and containers.
- **Ask about all your servers**: Ask AI on the Home page opens your own AI program with every server you opened to it, for questions such as "Which server needs me?".
- **AI agents understand containers**: they can also see why a container keeps restarting, read an app's Compose files with likely secrets hidden, and list who signed in. All of these only read.
- **Group similar lines**: logs can show each kind of message once, with how often it was written, so a rare error stands out.
- **Paths open from the terminal**: ⌘-click (Ctrl-click) a path in a terminal to open it in Files, at its line for paths like /etc/nginx/nginx.conf:12.
- **Hidden values in quick look**: a quick look at a .env file or a key shows the names and hides the values until you ask for them.
- **Undo a saved file**: Activity puts the earlier version of a config back, and warns if the file was changed again since. It also undoes a rename or a move.
- **A new look, Mono**: black, white and grey, your computer's own font, and colour only where something needs you. The earlier look is one click away in Settings, Appearance, Interface style, and stays on if you had picked Midnight, Graphite or Nord.
- **Servers open faster**: Orbital asks a server its first questions all at once, so one far away opens in a little over half the time. Files and a service's details open sooner too.
- **Faster lists**: searching and clicking in Processes and Services stays instant with hundreds of rows.
- **Faster logs**: a log that writes many lines a second no longer slows the window down.
- **Faster folders**: a folder with thousands of files opens and scrolls smoothly, one you visited shows at once while it loads again, and folders full of links load much faster.
- **The right folder**: opening another folder while a slow one was still loading could show the slow folder's files. That no longer happens.

## 3.17.0 (2026-12-28)

- **Safe updates**: updates a Docker Compose app and puts the old version back by itself, data included, if the new one doesn't work. You see the release notes first, with possible breaking changes marked, and choose what is copied. The server does the work, so it finishes even if your connection drops. For 7 days you can go back with one click. A database's new major version, which can't read the old files, is refused with the reason. Needs root or sudo on the server.
- **Ask your AI**: opens Claude Code, Codex or Gemini CLI beside your server, already connected to it, with your question. It uses the account you signed in to there, so no API key is needed. The Ask AI button is on the logs of services and containers and on error messages, and in the search (⌘K) for a question of your own. The program can only look until you allow more, and every change waits for your Approve.
- **Copy for AI**: the same button prepares the details and log lines with likely secrets hidden, ready to paste in ChatGPT, Claude, Gemini or any other chat.
- **AI agents see more**: they can also search logs, list recent changes, busy processes, open ports, certificates, scheduled jobs and waiting updates, and run the security audit. All of these only read.
- **Dates in Files**: every file and folder shows when it was last changed.
- **Connect with one click**: Settings, AI agents adds Orbital to Claude Code or Gemini CLI for you, for using them outside Orbital. Gemini CLI is new in that list.

## 3.16.0 (2026-12-27)

- **More in the anonymous statistics**: they now also count which pages and features are used, crashes, your system's version, language and theme. They are on by default, and Orbital no longer asks about them when it starts. If you turned them off, they stay off. Settings → Privacy lists what is sent and turns them off. Server names, addresses, files, commands and anything you type are never sent.

## 3.15.0 (2026-12-25)

- **Reconnects by itself**: when the connection to a server is lost, Orbital keeps trying until it answers, for example after a restart. It does this only for the server you have open in the selected window. Others wait until you go back to them, and a server that needs a password or a code from you waits for Reconnect.
- **Add names to a certificate**: ask for example.com and www.example.com when you already have one for example.com, and the new name is added to it. Before, certbot stopped with "Missing command line flag". Add or remove names changes any certificate's names.
- **Connect a certificate to its site**: Orbital shows when nginx serves a name without HTTPS although a certificate for it is on the server, and turns HTTPS on with one click.
- **Renewals that reach visitors**: Orbital finds certificates that renew without nginx or Apache noticing, or that can't renew at all, and repairs the first kind. If automatic renewal is off, you can turn it on.
- **What do visitors get?**: opens each name of a certificate from your computer and says whether visitors get this certificate, another one, or one from before the last renewal. New website checks this by itself when it finishes, for the www. name too.
- **Scheduled jobs that fail**: Cron marks a job whose last run failed and shows its exit code, and Server alerts can tell you when it happens, and Checkup lists it. Debian and Ubuntu don't record failures by default, so Orbital offers to turn that on. Red Hat and its relatives have no way to record them.
- **What is running after a start**: when you start or restart a service or a container, the notification says whether it is really running, how long it took and how much memory or which ports it uses. If the program stopped again right away, you see that with its exit code instead of "done".
- **Tabs that fit**: tabs that don't fit in the row are in a menu beside it, instead of being cut off. Drag a tab to put it where you want it; every server follows the same order.
- **Calmer notifications**: one notification shows at a time, with a small number for the ones behind it. Point at it to open them all. The bell in the sidebar keeps the ones you missed until you close Orbital.
- **Simpler sidebar**: Activity log, Domains, Snippets and Settings stay in sight, and Security, Changes, Handbook, Help and Feedback are under More.
- **Arrange Home**: drag the summary cards into your own order, or hide the ones you don't need with the button beside the dates. They now fill the row without a gap.
- **Status stays visible**: opening the details panel of a list no longer pushes the status out of sight. Less important columns step aside instead.
- **Faster Changes page**: it opens at once. Older versions appear as you scroll.
- **Fixed**: with several notifications at once, the first one floated in the middle of the page with empty cards under it.
- **Fixed**: Cron didn't find the last run of many short jobs.
- **Fixed**: asking for a real certificate after a test one for the same names kept the test one, which browsers don't trust.

## 3.14.0 (2026-12-23)

- **Mosh terminals**: a terminal that goes on when your network drops or changes, or the computer sleeps. Open one from the layers button above a terminal; Orbital can install Mosh on the server. It needs UDP ports 60000 to 61000 open and a direct way to the server, not a jump host.
- **tmux windows as tabs**: the same menu lists the windows of each tmux session. Open one, or all of them, in their own Orbital tabs, and add new windows.
- **Interrupted transfers go on**: an upload or a file download cut off by a lost connection continues where it stopped, instead of starting again. A folder download starts again.
- **Wildcard certificates**: get a certificate for *.example.com, proved through your DNS at Cloudflare, DigitalOcean or Linode. It renews by itself.
- **firewalld**: the firewall of RHEL, Rocky, Alma and Fedora has its own tab with rules by zone. Orbital stops a change that would lock you out, and permanent blocks and Checkup work with it too. Server alerts also tell you when it stops running.
- **Explain with your own model**: Explain this can use a model on your computer through Ollama, LM Studio or anything with an OpenAI-style address. It's free and nothing leaves your computer.
- **Security keys**: sign in with a YubiKey or another FIDO2 key, and make a new key on one in SSH keys. Orbital tells you when to touch it and asks for its PIN when it needs one. Not on Windows yet.
- **Smoother motion**: menus and messages fade out instead of vanishing, what is below a message glides instead of jumping, and every movement takes about the same short time. A closing dialog no longer shows its fields empty for a moment, and nothing waits for an animation. Settings → Motion still turns it down.
- **Fixed**: an archive made with Compress could be readable by other users of the server in a folder with default access rules (ACLs). It's now always private to its owner.

## 3.13.0 (2026-12-23)

- **Terminals survive a reconnect**: when the connection drops, what a terminal shows stays on screen, and a new shell opens in the same place once the server is back. One in tmux picks its session up again. Splits, tabs and workspaces stay as they were.
- **Your edits survive it too**: Reconnect now keeps open files with unsaved changes, the folder, the tab and the graphs. Servers lost while the network was away reconnect by themselves when it returns.
- **Docker prune**: one Prune… button in Docker removes stopped containers, unused images, networks and build cache together. It shows what would go and how much space it frees first, and can be limited to things older than a day, a week or a month. Volumes are never touched.
- **Newer container images**: Check for updates in Docker asks each image's registry whether its tag has moved on, without downloading anything, and marks the containers that are behind. For one from Compose, Update… downloads the image and recreates it.
- **Search inside files**: the search in Files can now look for text in the files of a folder and everything below it. Click a line to open the file there.
- **Compress and unpack on the server**: pack a file or folder into a .tar.gz or .zip, and unpack archives into a new folder, without downloading them. Nothing is overwritten.
- **Owner and group**: a file's Permissions now also change who owns it, for a whole folder if you like. Orbital stops you before a change that could break your SSH sign-in or sudo.
- **Commands that ran**: the clock button in a terminal lists its commands with how long each took. Jump to one, copy only its output or type it again, and search the server's history in the same place. ⌘↑ and ⌘↓ (Ctrl+Shift+↑ and ↓) scroll from command to command.
- **Say when a long command finishes**: if a command ran for 30 seconds or more and its terminal isn't in view, a message says it's done. Choose the time, or turn it off, in Settings → Terminal.
- **Your own keyboard shortcuts**: change them in Settings → Shortcuts. They now work on any keyboard layout, Russian included, and on a Mac also while a terminal has the focus. New: ⌘T (Ctrl+Shift+T) opens a terminal.
- **SSH certificates**: a certificate next to your key (`id_ed25519-cert.pub`) or in your SSH agent is used to sign in, and an expired one is named as the reason when the server refuses you.
- **Restart an ended shell**: after `exit`, press Enter to start a new shell in the same terminal.
- **Less work in the background**: new CPU and memory readings redraw only the numbers that show them instead of the whole window, fast terminal output arrives in fewer, larger pieces, and hidden terminals give their graphics memory back.
- **Empty cache empties it**: clearing Docker's build cache now removes all of it, not only the part no image refers to, and shows how much was freed on newer Docker versions.
- **Readable names in Files**: in a narrow file list, names no longer disappear behind the buttons; those show when you point at a row or select it.
- **Fixed**: a divider between terminals could stay stuck to the pointer after an interrupted drag, and command suggestions stayed empty for a server if reading its history failed once.

## 3.12.0 (2026-12-22)

- **Open a group like a folder**: in Home's Groups view each group is a card; click it to see its servers and the groups inside, and use the path at the top to go back.
- **Rename a group from Home**: Edit group opens its name and servers together.

## 3.11.1 (2026-12-22)

- **Groups from the Home page**: New group asks for a name, where it goes and which servers belong to it. In the Groups view, drag a server onto a group to move it, and use a group's buttons to choose its servers, add a group inside or delete it.
- **Calmer, consistent motion**: everything now moves on the same few speeds and one curve, without overshoot; rolling numbers follow Settings → Motion, and dialogs still close properly with motion reduced.
- **Smoother pane dividers**: dragging the line between Docker's two panes redraws once per frame, and double-click eases them back to half and half.
- **Smoother sidebar folding**: hiding or showing the sidebar no longer lays the window out again on every frame, and clicking again turns it around mid-way.
- **Back and Forward move like they mean it**: the page slides in from the side you're heading to, and switching tabs with the keyboard is instant.
- **A swipe you can see**: on a Mac, swiping back or forward now shows an arrow that follows your fingers and fills when letting go will switch pages. Swipe the other way to call it off.
- **One-time codes (2FA)**: you can now sign in to servers that ask for a code from your authenticator app, after a password or a key, jump hosts included. Orbital shows the server's question and never saves the code.
- **Duplicate a server**: right-click a server → Duplicate to start a new one from its settings, tags, proxy and shared credential. Saved passwords aren't copied.
- **Copy from the server**: programs such as tmux and vim can now put text on your computer's clipboard, and a note shows what was copied. They can't read your clipboard. Turn it off in Settings → Terminal.
- **SSH agent forwarding**: turn on “Forward my SSH agent” in a server's settings to use your keys there, for example to pull from a private repository. It is off unless you choose it, and only for that server.
- **Disk space at a glance**: Monitor now shows the server's total, used and free space over all its disks, and each disk says how much of its size is used.
- **Workspaces**: keep terminals from several servers together. Make one from Workspaces in the sidebar, add terminals on any server, split them by dragging, and open it later: its servers connect and the terminals come back arranged as you left them. It keeps running while you look at something else.
- **No more garbled prompts**: opening a terminal next to another could turn the other's text into odd symbols until a command ran; every terminal now redraws together.
- **A steadier completion list**: the list stays in one place while you type a word instead of sliding with the cursor.

## 3.9.0 (2026-12-21)

- **Groups inside groups**: server groups now nest like folders (for example orbital → development → environment). Create them from the sidebar's +, drag a server onto a group to move it, and right-click a group to add one inside it, rename, move or delete it. Deleting a group keeps its servers.
- **Completion at the cursor**: the terminal now lists what can come next as you type: commands, subcommands, options, files under a path and lines from your history, each with a short note. ↓ chooses and Tab types it; until you press ↓, Tab works as in any shell. Turn it off in Settings → Terminal.
- **The connected dot is whole again**: in the narrow sidebar the green dot on a server was cut in half.
- **Split terminals stay split**: with several terminals on screen, opening a new one or picking another tab swaps it into the pane you're in, and the others stay where they are. With a single terminal, the + buttons add one without switching to it.
- **Faster typing after corrections**: typed keys keep appearing at once after a Backspace or Tab, even when you type faster than the server answers.
- **Terminals as rounded cards**: when several terminals share the screen, each one is a rounded card with a gap between them, and the one you're typing in has an amber outline.
- **Save terminal layouts**: the grid button on the Terminal tab saves the arrangement you dragged together (which terminal sits where, their sizes, folders, root or not) under a name, and opens it again on any server in one click. Each terminal can also have a command that is typed when it opens, such as `tail -f` on a log.
- **Hide secrets in recordings**: next to "Record new terminals" (and in Settings → Terminal) a switch, on by default, saves passwords, tokens, Authorization headers, cloud keys, logins in addresses and private key blocks as `[hidden]`. It catches the usual shapes, not everything.
- **SFTP-only users**: Users → "SFTP-only user" makes an account that can upload and download files in its own folder and nothing else (no shell, no forwarding), with a password, an SSH key or both. Orbital checks sshd's configuration and takes everything back if sshd refuses it or doesn't apply the rule. Connect to it from Orbital as an SFTP server. Removing the account keeps its files.
- **Smoother terminals while you move them**: dragging a divider or resizing the window no longer redraws the letters at every step (they used to flicker and vanish for a moment); the terminal refits once when the movement stops, and dragging panes no longer redraws every terminal.
- **Zoom the terminal with the scroll wheel or a pinch**: ⌘ (Ctrl) + scroll, or a pinch on the trackpad, changes the text size of the terminal or editor under the pointer. ⌘+ ⌘− ⌘0 still work.
- **Open any page in its own window**: right-click Settings, Activity log or any other page in the sidebar, or a terminal tab, and choose "Open in new window". "New window" in the sidebar's + menu opens another empty Orbital window.
- **Terminal text no longer scrambles after switching terminals**: going back to a terminal you left could show garbled letters until the next command. The terminal now redraws its letters when it is shown again.

## 3.7.0 (2026-12-21)

- **Drag terminals into place**: drag a terminal's tab, or the title bar of a pane, onto the terminal area: near the left, right, top or bottom edge it docks there (with a preview), in the middle it swaps places. Layouts can nest, and the lines between panes can be dragged to resize. The two split buttons still work.
- **Terminal full screen**: a button on the terminal's tab bar, or ⇧⌘Enter (Ctrl+Shift+Enter on Windows and Linux), hides the sidebar and the server header so only the terminal and its tabs are left. Press it again to go back.
- **Any of 256 colours as the accent**: Settings → Appearance → Accent colour ends with "More…", which opens the 256-colour palette. Orbital nudges the colour only as far as needed so text in it stays readable on every panel and under button text, in both themes. The seven named accents stay.

## 3.6.0 (2026-12-20)

- **Home opens on Groups**: new installs show servers under their group names by default; "All" is one click away. A choice you already made is kept.
- **All 256 colours for a server's label**: the label colour row in the server form ends with "More…", which opens the full 256-colour palette (16 base colours, the 6×6×6 colour cube and 24 greys). The six quick colours stay.
- **Home no longer jumps when Compare servers closes**: the page header stays where it is instead of sliding to the middle of the window.
- **See what happened on the server itself**: a server's Activity tab has a new "This server" view next to "Orbital". It lists sign-ins (with the key each one used, named from the server's authorized keys, and flagged when no account allows that key now), failed sign-ins grouped by address, sudo and su commands, new users and password changes, administrator-group changes, crontab edits and changed authorized_keys files, up to 14 days back. It reads the server's own journal or auth log, so it shows what nobody did through Orbital. Passwords and tokens in sudo commands are hidden, and a sign-in from an address that was guessing passwords is marked "Look".
- **Choose which servers connect at launch**: each server's settings (Edit server) have a "Connect when Orbital starts" switch. It opens that server by itself at launch and lets Orbital visit it quietly to keep its alert script current; the switches in Settings → Starting Orbital are now just the default for servers that haven't chosen.
- **Nothing connects by itself on a first start**: a new install begins with auto connect off and shows a one-time hint on Home saying where to turn it on. Closing the hint ends it. Existing installs keep their settings.

## 3.5.0 (2026-12-18)

- **Order your servers**: drag a server onto another one in its group, in the sidebar or on Home → Groups, to put it there. A line shows where it will land. The order is kept on this computer and both places follow it; a short click still opens the server, and dragging a sidebar row far to the side still opens it in its own window.
- **Small server tiles in Groups**: Home → Groups shows each server as a compact tile (name, address and its health colour) in a grid, so many servers no longer fill the page. All still shows the full cards with their numbers.
- **Teams, shared snippets and key-based server access are gone**: sharing servers and snippets with a team, and giving a teammate access to a server through a key, are removed. Orbital keeps nothing of them: team keys saved on this computer are deleted when it starts. Security comes first, and your credentials now stay only on your own computer.
- **No more connected DNS providers**: Orbital no longer signs in to Cloudflare or changes DNS records. The saved API tokens are deleted when it starts. My domains (with expiry reminders) and Check a domain stay, and New website now shows the record to add at your DNS provider and checks until it is live.
- **Uptime is no longer in the sidebar**: the page and its alerts are unchanged. Open it from the main page or ⌘K.

## 3.4.2 (2026-12-18)

- **Windows build checks**: two tests that run Linux server scripts now run on macOS and Linux only, so the Windows checks pass again. Nothing changes in the app.

## 3.4.1 (2026-12-18)

- **AI agents through MCP**: Settings → AI agents lets Claude Code, Codex or Cursor look at servers you open to them (status, services, logs, containers, disks, configs, why a website is down) and propose changes. Every change waits for your Approve with the exact text or command, a config edit is tested and rolled back if it fails, and everything the agent does is in Activity under its name. A usage guide next to the connect command shows what to ask and what each tool does.
- **Uploads that continue**: a file of 64 MB or more is uploaded to a part file beside its target and renamed when whole, so a failed upload never leaves half a file under the real name, and trying again continues where it stopped. An overwritten file keeps its permissions.
- **Your own highlight words**: Settings → Terminal lets you colour words in command output as errors, warnings or done ("OOM killed", "deployed"), and export or import the rules as a small file to share with a team. Plain words only, so a shared file can only colour text.

## 3.4.0 (2026-12-18)

- **Proxy for a server**: Edit server → Proxy reaches a server through a SOCKS5 or HTTP CONNECT proxy, for networks that only let SSH out that way. The proxy takes no sign-in yet; a failure names the proxy, not the server.
- **Shared credentials**: Settings → Security keeps named sign-ins (user name and password or key file) that several servers use. Pick one in Edit server, change it once and every server follows; a server edited to another account leaves it.
- **Tags and proxies in exports**: an export file now carries each server's tags and proxy (no secrets), and an import restores them for the servers it adds, leaving existing ones as they are.
- **Big files to S3**: files over 256 MB go up in parts, each tried again if it fails, so files past 5 GB (up to 5 TB) upload and a failed upload leaves nothing half-stored.
- **Tags on servers**: give a server several tags (Edit server → Tags) and click them in the sidebar or on Home to show only servers that have all the chosen ones, next to the group.
- **Terminal colours per server**: Edit server → Terminal colours gives one server's terminals their own colour scheme, whatever Settings says.
- **Colour what commands print**: errors and failures, warnings, IP addresses, links and times in a terminal's output get colours from the theme (Settings → Terminal turns it off). Only the screen changes; programs' own colours and full-screen programs are left alone.
- **Servers by group on Home**: when servers have groups, Home can list them under their group names (All / Groups switch) instead of one grid.
- **Reopen terminals and files**: at launch, Orbital now also brings back a server's open terminals (a plain shell starts again empty in its folder; a tmux one picks its session up) and the files open in its editor.
- **Send a crash report**: when a page or the window stops working, Send a report shows exactly what would be sent, with an optional note, and sends it to the feedback server only when you click Send.
- **Terminal copy on Windows and Linux**: copying from a terminal now uses the system clipboard first, so Ctrl+C with a selection no longer fails silently when the web view refuses; the selection stays if nothing could be copied.
- **Full-screen logs**: every log pane (Docker, Services and tool pages) has an expand button that shows the log over the whole window; search, Live and time ranges keep working, and Esc leaves.
- **Ask before closing a tab**: closing a terminal tab asks first (unless it runs in tmux), and a new setting does the same for tool tabs.
- **Copy host and username**: a server's right-click menu has Copy host and Copy username next to Copy ssh command.
- **Background connections at launch**: a new setting in Starting Orbital stops Orbital from opening connections by itself to update the alert script on servers that have it.
- **Auto-lock**: in Settings → Security, lock Orbital after 5 to 60 minutes without use, when the Mac sleeps or the screen locks, or with Lock now. A cover hides every window and takes no input until Touch ID or the Mac password; connections and terminals keep running behind it. It is a screen lock, not encryption, and is offered only where the computer can check who you are (macOS for now).

- **Saved tunnels**: keep a port forward or the SOCKS proxy in Tunnels → Saved tunnels, then Start and Stop it without typing it again. Each shows Stopped, Connecting, Listening or Failed with the reason, and Check opens a test connection through it, so "listening on this computer" is told apart from "reaches the server".

## 3.3.0 (2026-12-17)

- **Why is it down?**: type a website and Orbital checks everything between a visitor and your app (DNS, disk space, the firewall, nginx, the app or its container, the certificate), says what is wrong in one sentence and, when it can, offers the button that fixes it. In a server's Add a tab menu.
- **Deploy on git push**: turn it on for an app in Deploy and the server pulls, builds and restarts it within a minute of your push, with Orbital closed too. If the build fails or the app doesn't answer, it puts the previous version back, and can tell you on Telegram.
- **Know that your backups restore**: Test now in Backups restores the newest backup into a throwaway place (a database goes into a temporary container) and tells you what came back. It can also do that every week by itself; a failure shows on the job and in Server alerts.
- **A public status page**: a page your clients can open to see whether your websites are working, with 90 days of history. The server checks and writes it itself; put it on a domain with one more click. In Add a tab.
- **Access that ends by itself**: when you give a teammate access to a server, choose 1 hour, 24 hours, 7 days or 30 days, and the server stops accepting their key after that.
- **Compare two servers**: see what is different between them when something works on one and not the other: versions, packages, open ports, services, containers and websites. In Add a tab.
- **What your servers cost**: type what each server costs a month and see the total, next to how much of each you used in the last 30 days and which ones you hardly use. Costs… on the main page.
- **Give a teammate access to a server in one click**: each person in a team chooses their SSH key, and an admin lets them into any of their own servers from Teams, without sending a password. Removing someone from the team shows every server their key is still on and takes it off them.

## 3.2.1 (2026-12-17)

- **Creating a team needs only a name**: Orbital uses its own team server, so you no longer type a server address or a setup token.

## 3.2.0 (2026-12-16)

- **Backups of linked config files go to the right place**: editing a site through its link in `sites-enabled` used to leave the backup in that folder, where nginx loaded it as a second site. The backup is now kept next to the real file.
- **Teams (early)**: share server addresses and snippets with teammates, through Orbital's team server or one you run yourself. Everything is encrypted on your computer first, passwords and SSH keys are never shared, new members are let in after you compare a code with them, and nothing a teammate shares or edits reaches your computer until you accept it.
- **No dark flash on buttons**: highlighted buttons such as Add a server no longer turn dark for a moment when you point at them.
- **The Telegram bot updates itself**: when you connect to a server whose bot is from an older Orbital, the bot is brought up to date, so new commands such as /menu appear without looking for an Update button.
- **Server alerts from a second computer**: you can change the alert settings of a server that was set up from another computer, without adding its bot again, and you no longer get the same alert from both. An older Orbital no longer puts an older alert script or bot back.
- **Orbital stays running when you close its window**: the close button hides the window and leaves an icon in the menu bar (the notification area on Windows), so connections, terminals, jobs and uptime checks carry on. Open Orbital or quit it from that icon; turn this off in Settings → Starting Orbital. On a Linux desktop without tray icons, closing still quits.

## 3.1.1 (2026-12-15)

- **Smoother guided tours**: a tour now waits until it has found the control before showing its card, so the card no longer flashes in the middle of the window first. Between steps the highlight and the card glide to the next control instead of jumping.

## 3.1.0 (2026-12-15)

- **Domains without paid accounts**: Orbital looks up .com and .uz domains for free (registrar, expiry date, who serves the DNS) and warns before they expire. The Namecheap connection is gone, since Namecheap allows its API only for large or paying accounts; Cloudflare, which is free, stays.
- **Tables and side panels**: table rows, the list of pages in the sidebar and the details panel of a service or container follow the new look.

## 3.0.1 (2026-12-15)

- **Telegram bot commands**: a bot paired before the buttons arrived now lists /menu, /status and /help in Telegram. Update the bot from its tab.

## 3.0.0 (2026-12-15)

- **A new look**: the sidebar and pages are now rounded panels, servers have coloured initials with a status dot, and tabs are pills.
- **What needs attention, up front**: Monitor lists a server's problems at the top, and each one opens where you can look into it.
- **Restart and Open terminal beside the server's name**: two common actions are one click away, and restarting still asks you to type the server's name.
- **Clearer Monitor and Home**: bigger figures, filled charts, a ring for each disk, and server cards with their initials.
- **A tidier, calmer interface**: controls share one height, hovering a server no longer shifts its name, and pages, menus and dialogs move more quickly and smoothly.

## 1.29.0 (2026-12-14)

- **All your domains in one list**: Domains now opens on every domain you own, whoever sold it to you: where it is registered, when it expires and who serves its DNS. Add one by name and the public registry fills in the rest (including .uz); keep the registrar's sign-in page and notes beside it, and get a warning 30 days before it expires.
- **Namecheap**: connect a Namecheap account to change records and nameservers from Orbital, next to Cloudflare. Namecheap itself allows its API only for larger or paying accounts.

## 1.28.0 (2026-12-14)

- **Copy and paste in terminals on Windows and Linux**: no shortcut worked there. Now Ctrl+Shift+C and Ctrl+Shift+V copy and paste, as do Ctrl+Insert, Shift+Insert and right-click; on Windows, Ctrl+C copies selected text and Ctrl+V pastes. It works with any keyboard layout.
- **Set up a new server**: a new tab walks a fresh server through updates, an administrator account, key sign-in, the firewall, Fail2ban, SSH hardening, automatic security updates and Telegram alerts, in an order that doesn't lock you out.
- **Backups that leave the server**: a scheduled backup can also be copied to S3, R2, B2 or other S3-compatible storage you have saved, and a copy that fails counts as a failed backup.
- **Telegram buttons**: the bot on your server now shows services, containers, images and logs, and can restart them or the server, asking first; tapping through pages rewrites one message. It works without an AI key.
- **Timeline**: what happened before something broke, in one list: failures, restarts, out-of-memory kills, package updates, sign-ins, changed config files, your own changes and resource spikes.
- **The Jobs list opens again**: clicking Jobs in the sidebar showed nothing, because the sidebar cut off the list beside it; the "+" menu for adding a server and the ghost of a dragged server were cut off the same way. Domains seen also keeps its result when you leave the tab while it is still watching.

## 1.27.4 (2026-12-13)

- **Steadier checks**: the new update-count test runs only where a Unix shell is native.

## 1.27.3 (2026-12-13)

- **Monitor no longer loads the server**: opening Monitor ran Ubuntu's update checker (apt-check), which kept a small server's CPU near 70% for 10 to 15 seconds. The pending-updates count now comes from the small file apt itself keeps up to date, so it costs nothing; it shows the numbers from the last time apt refreshed, and the Updates tab still refreshes on demand. The AI agent's status check on the server still runs it when asked.

## 1.27.2 (2026-12-13)

- **Light with many servers**: a server you have left for a minute takes its header and Files page down (open files, edits, folders and filters are kept, and terminals stay alive), so 100 connected servers draw about 6,800 elements instead of 116,000 and use about a tenth of the memory and a quarter of the script time. Coming back to a server rebuilds the page at once.

## 1.27.1 (2026-12-13)

- **Steadier checks**: the live test for the new site-name log signs in with sudo like the other server tests.

## 1.27.0 (2026-12-13)

- **Site names for every web request**: in Requests, one click makes nginx also write a log with the site name, how long each request took and which backend answered (and with what status). It adds one file of its own in /etc/nginx/conf.d, checks nginx before and after, and takes it back out if nginx refuses it; stock nginx files are never touched. Turn it off again from the same page.
- **Domains seen**: a new Requests view that listens for 15 to 120 seconds (tcpdump, as root) and lists the domains in new HTTPS connections and HTTP requests, in and out, with counts, addresses and the first request line. Only names are read, never page contents. Needs tcpdump on the server.
- **Monitor: What uses the CPU and memory**: switching Programs, Services, Users, Processes or the sort no longer pulls the page up, and a new When box shows what was running at an earlier time (from Orbital's own history, up to 30 days).

## 1.26.1 (2026-12-13)

- **Russian and Uzbek for the new screens**: the Requests tab, the Handbook and its tours, tool tips and the log-access notice are translated.
## 1.26.0 (2026-12-13)

- **Requests tab**: see who asks your server for what. Web requests from nginx, Apache, Caddy and Traefik access logs (also from such containers) with site, address, method, path, status, size and the raw line, filtered by site, address (or range), status class, method, time and text; click a request for the full request and response details, copy the line or a curl command. A second view lists open connections, incoming and outgoing, with the program and the remote name. Headers and bodies aren't in access logs, and HTTPS is encrypted, so those can't be shown.
- **Side panels start closed**: the right-hand panel of a tab is closed whenever you open the tab and opens when you pick something. It is no longer remembered between visits, so pages open at full width.
- **Steadier with many servers**: hidden servers no longer redraw on every sample, servers out of view are read every minute once more than eight are open, and servers connecting one after another share one health check.
- **Tours wait for the control**: the guide's highlight waits until a control has finished sliding in, so it lands in the right place at once.
## 1.25.1 (2026-12-13)

- **Errors no longer vanish**: if an action fails without a message of its own, Orbital now shows what went wrong once (repeats are quiet) instead of the button doing nothing.
- **More robust reading of server output**: another fifteen parsers (databases, keys, firewall rules, file listings, ports, system settings and more) are now tested against garbled and cut-off output.
## 1.25.0 (2026-12-13)

- **Handbook with guided tours**: a Handbook page (sidebar, Help and ⌘K) with short tours that point at the real buttons and explain each step: first server, server alerts, safe editing, Docker, a website with HTTPS, finding and undoing changes, and Monitor. Tours that need a server wait until one is connected.
- **One-line tips on tool tabs**: each tool opens with a short "what is this for" bar (dismiss it once and it stays away) and, where a tour exists, a "Show me how" button.
- **Service and container logs for users without journal access**: when the system journal answers with its "you can't see messages" hint, Orbital reads it again with sudo, and says what to change if it can't.
- **Your place is kept in Logs and elsewhere**: followed logs, their lines, search and filters in Logs, the log pane's search and range in Services/Docker/tools, Files find, Config history, Domains, Uptime, Activity filters and the Monitor sort are kept when you switch tabs and come back. Log search remembers recent searches per server.
- **Touch ID once per launch**: with the sign-in check on, Orbital asks once after you open it, when the first saved credential is needed. Reconnecting a dropped connection or opening other servers no longer asks again. Turning the check on or off, revealing host fingerprints and using DNS or AI keys still ask every time.
- **Gentler Monitor sampling**: the commands Orbital runs to measure CPU and processes now run at the lowest priority on the server, so they yield to your own services, and the live usage list follows your refresh setting (never faster than every 5 seconds).
## 1.24.0 (2026-12-12)

- **Undo in Activity**: recent service start/stop/enable/disable, container start/stop/pause and firewall on/off entries get a button that does the opposite, after saying in plain words what it will do. Restarts, deletions and anything about ssh itself have no undo.
- **Interrupted downloads continue**: a download that was stopped or failed carries on from where it ended if the file on the server hasn't changed; a changed file starts over.
- **Drag files onto a server**: drag a file or folder from the Files list onto another server in the sidebar to send it there.
- **Compare folders**: the compare button on a folder lists the files only on one side, those with a different size and how many match, against a folder on any connected server.
- **Share snippets**: Import and Export on the Snippets page move your saved commands as a small file; imports are checked and renamed if a name is taken.
- **Quick actions in ⌘K**: restart a detected service (nginx, Apache, databases, Docker…) or renew certificates on a connected server, each after a confirmation.
- **Guided alerts setup**: Server alerts can connect a Telegram bot right from its own page, and Getting started has a step for it.
- **Moving a container: what's tied to the old server**: the Move dialog now lists settings that only make sense on the old server (its own address, private network addresses in variables and arguments, memory and CPU limits sized for it, hosts entries) and lets you change each one, leave a variable out, or not carry the limits over.
- **Transfer queue**: uploads and downloads (files and folders) wait in a queue and run two at a time, even if you leave the folder. Downloads show progress and can be stopped, waiting ones can be cancelled from Jobs, and a failed one has Retry.
- **Config history**: a new tab lists every config file Orbital has kept earlier versions of on the server, compares any version with the file as it is now, and puts it back through safe save.
- **Two more server alerts**: the alert script (1.5.0) tells you when someone signs in over SSH from an address the server hasn't seen before, and when a web server answers a fifth or more of its recent requests with a 5xx error. Both have switches in Server alerts and update by themselves like the rest.
- **Clearer empty tabs**: Disks and Processes say what an empty list means instead of showing blank tables.

## 1.23.0 (2026-12-12)

- **Server alerts watch Orbital's tools too**: besides disks, memory, load and failed services, the watcher on the server now tells you when a service Orbital knows (nginx, databases, Docker, Fail2ban, cron, PHP-FPM, services made in Orbital and more) is set to start but isn't running, the firewall is turned on but not filtering, a container meant to keep running stopped with an error or ran out of memory, a backup scheduled in Orbital failed, an nginx, Apache or HAProxy config would fail its next reload, or a disk reports it is failing (SMART). Two new switches, Backups that failed and Web server configs with errors, are on by default.
- **Alert script updated with Orbital**: when an Orbital update brings a new alert script, servers that are connected get it at once, and Orbital opens a connection by itself to the other servers that have it (when that needs no typed password, host key confirmation or Touch ID), updates them and closes the connection. Each update is one line in the Activity log, such as "Opened connection to update the alert script (1.3.0 → 1.4.0)". Servers it couldn't reach are listed in a warning you can close, with a Connect button; they're updated as soon as you connect.

## 1.22.0 (2026-12-06)

- **Tunnels in Monitor**: a new Tunnels section lists WireGuard peers, OpenVPN clients and IPsec (strongSwan) tunnels with the address they connect from, how long (WireGuard: time since the last handshake) and traffic, plus the server's tunnel interfaces. Keys are never read out. WireGuard peers and IPsec tunnels need admin access.

- **Caches tab**: Redis (or Valkey, KeyDB) and Memcached now live in one tab. Pick the cache, then Overview (memory, items or keys, hit rate, evictions, flush), Settings (what each setting is set to and what it does, with a button to edit the config file) and Service and logs. Both also work inside Docker containers.
- **Suggested cards in the + menu**: the amber gradient behind them is gone; only the thin border remains.

- **Plain reasons for service errors**: when Nginx, Apache, HAProxy, Docker, the firewall, Fail2ban, databases, Redis, certificates or SSH settings can't be read, and when a service fails to start or stop on the Services tab, a "What it means" sentence above nginx's or the service's own message says the likely cause and what to do in Orbital (turn on admin access, start the service on the Services tab, open a port, fix the line shown, and so on).

- **Sidebar folds to an icon strip**: hiding the sidebar now slides it down to a narrow strip of icons (Home, your servers as coloured dots, and the pages) instead of removing it at once, and opening it slides back. Hover an icon for its name. With reduced motion it still switches at once.

- **Side panels start closed**: the panel on the right of a tab (details, logs, editor) no longer opens by itself when you open a tab. It opens when you pick a row or use the panel button, and stays open for that tab afterwards.

- **Where SSH sessions come from**: Monitor → Connections now shows the address of the computer behind each SSH session. It needs the server to show which program holds each connection (root, or sudo allowed), otherwise the column shows a dash.

- **Choose servers for the report**: Home → Report… now has a checkbox per server (and one for all), so a report can cover just one or two servers. Your choice is remembered, and Copy and Save use only the ticked servers.

## 1.21.1 (2026-12-05)

### Changed
- **Recordings on the Terminal tab**: before a shell is open, the tab lists this server's latest recordings; click one to play it.
- **Slimmer Activity filters**: narrower lists and search box, and Terminal recordings is an icon that names itself on hover.

### Fixed
- **Server colours show when connected**: a connected server's dot keeps the label colour you gave it, instead of turning to the app's accent; a problem still shows in the warning or alarm colour.

## 1.21.0 (2026-12-04)

### Added
- **Add a tab by keyboard**: arrow keys move between tools, and the one Enter opens is highlighted while you search.
- **Everyone's SSH keys** (SSH keys → All accounts): every account's authorized keys in one list, with weak and shared ones marked, and remove from there.
- **Account expiry** (Users): set the last day an account can sign in, or ask for a new password at its next sign-in.
- **Held packages** (Packages): keep a package at its version, so updates leave it alone (apt).
- **Hosts file** (System): see, add and remove the names in /etc/hosts.
- **Boot time** (System): how long the last start took and which services were slowest.
- **Coloured commands** (Terminal): the command, its options and its arguments are coloured as you type, in the terminal theme's colours; Settings → Terminal turns it off.

### Changed
- **Home puts your servers first**: once you have servers, the heading is one line, so they show without scrolling.
- **Add a tab moves smoothly**: while you search, tools slide out, in and into their new place instead of jumping.
- **Colour and motion**: each area of Add a tab has its own colour, Home's server cards show CPU, memory and disk bars, and cards lift as you point at them.
- **Home at a glance**: servers that need attention, waiting updates, expiring certificates, uptime checks and today's changes, each a click away; it replaces the Terminal recordings button, which stays in the Terminal tab and Activity.
- **One Export button** (Activity): choose CSV or JSON.
- **Hints in your theme**: the message shown on hover is dark in a dark theme and light in a light one.
- **Terminal limit follows the server**: how many terminals one connection holds now comes from the server's `MaxSessions` setting, when Orbital can read it (it needs root), and stays 7 otherwise.
- **Terminal background follows the app**: in a dark app the terminal sits on the same background, such as Midnight; Settings → Terminal can keep the theme's own.
- **No hover hint on files**: rows in Files no longer pop up a note; the selected file's owner and date are still shown below the list.
- **Shorter statistics notice**: two lines, with the details in Settings → Privacy.

### Fixed
- **Notifications no longer overlap**: stacked notifications showed their text through each other; only the front one is read now, and pointing at the stack opens it.

## 1.20.0 (2026-12-04)

### Added
- **Russian and Uzbek** (Settings → Appearance → Language): the interface in your language, applied after a restart. Messages from your servers and some technical text stay in English.
- **Sudo rules**: see who may run what as root, and add or remove rules; each is checked by visudo, and one that could cost you your own sudo asks first.
- **End SSH sessions** (Logins): see every open session and end one; the one Orbital uses can't be ended.
- **Docker security check** (Docker → Security): privileged containers, the Docker socket, server folders and ports open to the network.
- **Automatic updates settings** (Updates): turn them on or off and, on Debian and Ubuntu, choose a restart time.
- **Interfaces and routes** (Network check): addresses, routes and DNS servers at a glance.
- **Setup reminders**: Uptime and new Telegram channels say what else is needed for alerts while Orbital is closed.
- **Export and import** (Settings): servers, notes, bookmarks, snippets, uptime checks and preferences in one file, with an optional password. Passwords, keys and tokens are never in it.
- **Connections** (Monitor): who is signed in over SSH and what is connected to each port.
- **Block a port** (Open ports): close a port with ufw from its row.
- **More AI services for the agent**: Gemini, Grok, DeepSeek, Mistral and OpenRouter besides Claude and ChatGPT.
- **More to install**: Git, tmux, htop, rclone, restic, RabbitMQ, Mosquitto, Varnish, Squid and Netdata.
- **Dark styles to try** (Settings → Appearance): Midnight, Graphite and Nord.
- **Backup options**: every hour or month as well, and a folder of your choice for the files.
- **Uptime alert choices**: turn a check's alerts off, or be told again if it stays down for an hour.
- **Record a terminal when you want to**: each terminal has a record button, off until you click it; Terminal recordings are a click away in the Terminal tab and on Home.
- **Terminal themes** (Settings → Terminal): Orbital, Dark, Black, Bilibili Dark, One Dark, Nord, Solarized and Gruvbox, with a choice of text colour.
- **How often server alerts check** (Server alerts tab): every 1, 2, 5, 10 or 15 minutes; 5 is the default for new setups.
- **Alerts while Orbital is closed** (Settings → Monitoring): shows which servers have server alerts, and sets them up on connected ones after you confirm.
- **Changed limits reach your servers**: new warning limits are sent to installed watchers without reinstalling them.
- **Go to a search result's location** (Files → Find files): a button on each result opens the folder it is in and selects it.
- **Find on the page**: ⌘F (Ctrl+F) searches the page in view and a terminal's scrollback.
- **Several notes per server**, each with a title, and a search over them.
- **Hide any side panel**: every right-hand panel has a hide button.
- **Updates show what comes with them**: before updating chosen packages, the others that must be updated too are listed.

### Changed
- **Less load on your servers**: the server in view is sampled every 5 seconds instead of 2, others every 30, and failed services are checked every 2 minutes.
- **Jobs are remembered**: finished jobs stay for 7 days (or 1 or 3) after a restart.
- **Activity log is quieter**: server alert and package update entries show only with "Show every activity".
- **Terminal buttons stay put**: with many terminals, only the list of them scrolls.
- **One Logs tool**: following and searching logs are two views of the same tab.
- **Tools only where they work**: Compose stacks needs Docker Compose, Deploy needs Git.
- **Notes are encrypted** on this computer; existing ones move over by themselves.
- **Host key fingerprints are hidden** until you ask for them (with Touch ID on a Mac).
- **Smoother pages**: pages, tabs and the "Add a tab" window ease in.

### Fixed
- **Too many terminals**: a server now holds up to 7 per connection, so the next one no longer fails and files and other pages keep working.
- **"Logged in: 0"**: sessions are counted on systems that no longer keep the old login records.
- **Activity search**: every word is looked for in any field, and a slower answer no longer replaces a newer one.
- **Unfinished snippets**: switching away keeps what you typed, listed as a draft.

## 1.19.0 (2026-12-03)

### Added
- **Ask before closing with open terminals**: closing Orbital's window while terminals are open (and not in tmux) asks first, since whatever runs in them would stop. Turn it off in Settings → Terminal.
- **Copy on select** (Settings → Terminal): selecting text in a terminal copies it at once.
- **12- or 24-hour clock** (Settings → Appearance): times in the activity log, charts, jobs and alerts follow your choice instead of only the system's.
- **Fonts** (Settings → Appearance): the interface in IBM Plex Sans or the system font, and terminals, the editor and paths in JetBrains Mono or the system's monospace font.
- **Motion setting** (Settings → Appearance): Match system, Reduce (fewer animations, whatever the computer says) or Full.
- **Sidebar without addresses** (Settings → Appearance): show only server names, so more fit in the list; pointing at one still shows its address.
- **Choose the tab servers open on** (Settings → Starting Orbital): Files, Monitor or Terminal when you connect.
- **Terminal cursor and scrollback** (Settings → Terminal): a block, bar or underline cursor, blinking or not, and how many lines of earlier output to keep (1,000 to 50,000). Open terminals change at once.
- **Editor tab width and visible spaces** (Settings → Editor): tabs as 2, 4 or 8 spaces, and spaces and tabs shown never, at the edges, at line ends or always.
- **Export and import preferences** (Settings → Reset): save the Settings page to a file and load it on another computer. Nothing secret is in it, and values a version doesn't know are left out.

### Changed
- **Faster activity log by date**: the date filter and a chart's change markers read only the rows in range, and Orbital's database flushes to disk less often (safe with its write-ahead log).
- **Monitor does less work per sample**: the history chart, the disk forecast and "What uses the CPU" no longer redraw on every new reading, and the chart's lines are built only when its data changes, not while you move the mouse over it.
- **Dialogs close smoothly**: dialogs and the ⌘K menu fade out when closed, instead of vanishing in one frame.
- **No blank pages while a server answers**: Cron, Disks, Users, Updates, Firewall, Fail2ban, SSH server, Apache, HAProxy and the database tabs show a placeholder until the first answer arrives, instead of an empty page.
- **Quieter while hidden**: Processes, Docker, Uptime, the AI agent's pairing check and Monitor's "What uses the CPU" stop asking the server while Orbital's window is hidden or minimised, and catch up as soon as you return.

### Fixed
- **Old chart history is cleared again**: history older than 30 days was only removed when a server happened to be connected at the start of an hour, so short sessions never removed any. It's now removed at the first reading after launch and hourly after that.
- **What's new reads properly**: summaries start with a capital letter ("Tick the packages…" rather than "tick the packages…"), program names such as nginx stay as written, and a short note like "A light logo in light mode on the main page" is shown whole instead of as a fragment.

## 1.18.0 (2026-12-02)

### Added
- **Choose which updates to install** (Updates): tick the packages you want and click Update chosen, or Choose security updates to pick only those. Install all still updates everything. Only packages that have an update waiting can be chosen, so nothing new is installed.
- **Activity by date and time**: show the last hour, today, the last 24 hours, the last 7 days, or any range from one date and time to another.
- **Network traffic on Monitor**: a fourth panel with live download and upload graphs and the total since the server started. The panels now fill the row: four across, or two by two in a narrower window.
- **Settings in sections**: a list of sections on the left (Appearance, Editor, Terminal, Monitoring and more) shows one at a time. Searching still looks through all of them.
- **A light logo in light mode** on the main page.
- **Catch slow SSH attacks** (Fail2ban → Protect SSH): an address with 40 failed logins within 12 hours is banned for a day, even if it stays under the quick limit (5 in 10 minutes). The numbers can be changed or the rule turned off. Servers protected before need Save once to get it. fail2ban counts failure lines in the log, and some servers log two for one wrong password, so it can take fewer real tries.
- **Ignore one problem in Server alerts**: Ignore next to an open problem (for example a certificate for a site you no longer run) stops messages about it, without a "fixed" message; Watch again brings it back. It's kept when you save the settings again.
- **Daily summary from Server alerts**: once a day at a time you choose (server time), "all fine" or what's open, with disks, memory, load and uptime. If it stops arriving, the server or its watcher is down.

### Changed
- **Import from ~/.ssh/config only when there's something to import**: the button on the main page, in the sidebar's + menu and in ⌘K shows only when that file lists servers you haven't added yet. Settings → Security still offers it, to import from another file.
- **Lighter in the background**: while Orbital's window is hidden or minimised, servers are measured every 30 seconds instead of every few, and fresh numbers come in as soon as you return. Server alerts read HTTPS certificates once an hour instead of every minute.

### Fixed
- **Scrolling the tabs no longer switches pages**: a sideways swipe on the trackpad means Back and Forward, and once the tab strip reached its end the rest of the swipe opened another page. Swipes over the tab strip (or anything else that scrolls sideways) now only scroll.
- **Closing a tab goes back to where you were**: it used to jump to Files. Now it returns to the tab you were on before; if that one is closed too, to the tab on its left.
- **Smoother theme changes**: switching between light and dark, or changing the accent colour, cross-fades instead of snapping. Monitor, Files and Settings fade in like the other pages.
- **Finding a service that runs now and then** (Services): searching looked only inside the chosen filter, so a service like certbot, which runs for a few seconds twice a day, couldn't be found from Running. A search now looks at every service, and the tab opens on Failed when something has failed.
- **Orbital's database after a crash during an update**: if the computer stopped at the wrong moment while Orbital upgraded its database, the next launch could fail with "table already exists". Each step and its record are now saved together.
- **One failure no longer spreads**: an internal error while reading saved passwords, accepting a server's fingerprint or streaming a job's output could make every later attempt fail until Orbital restarted. Each attempt now starts clean.
- **What's new**: a summary that followed "(where to find it):" could start with a small letter.

## 1.17.0 (2026-12-02)

### Added
- **Server alerts, even while Orbital is closed** (+ on a server → Server alerts): a small watcher on the server checks it every minute and messages your Telegram bot itself when a disk fills up, memory or CPU runs out, a service fails, a container keeps restarting, the server restarts or an HTTPS certificate is about to expire, and again when it's fixed. Each problem is told once, after it lasted, and at most 20 messages go out in an hour. It's one file using only Python, run by a systemd timer (or cron), in /opt/orbital-watch; the bot token stays on the server, readable only by the administrator.
- **Server alerts stop when Telegram says no**: if you block the bot, delete the chat, remove the bot from the group or revoke its token, the server stops sending at once instead of retrying, and the tab says why and what to do. Send a test message once it's fixed and alerts start again. When Telegram or the network is down, messages wait up to a day and arrive marked as late; Telegram's "slow down" is respected, and a group that became a supergroup is followed to its new id.

### Changed
- **No double alerts**: health alerts from Orbital on this computer skip the Telegram chat a server's own watcher already messages.

### Fixed
- **Alerts to a chat that blocked the bot**: Orbital tried again with every alert. It now stops after Telegram refuses and starts again when Test on that channel gets through.
- **The AI agent's alerts after you blocked its bot**: it tried again every 5 minutes, and could send the same alert twice when Telegram failed halfway. It now waits until you write to the bot again, and records each alert as it's sent (agent 1.4.1; click Update agent).
- **Update notes**: the "what's new" text in the update dialog was empty for 1.15.0 and 1.16.0, because the Windows and Linux builds overwrote it. They now keep it.
- **Choosing a folder as the key file on Windows**: if its path ended in `\`, Orbital said the key file wasn't there. It now says to choose the key file itself, not a folder.

## 1.16.0 (2026-12-01)

### Added
- **Explain this, with AI** (the Explain button above logs in Services, Docker and tool tabs): Claude or ChatGPT explains in plain words what went wrong and how to check and fix it, using your own API key. You see the text before anything is sent and can shorten it. Likely passwords, keys, email addresses and public IP addresses are hidden first (it can miss some, so read it before sending). Nothing in the answer is run. Set it up, change the model or remove the key in Settings → AI explanations.
- **Search Settings**: type a word to see only the settings that match, including other words for them ("lag" finds Show typing at once). Every setting can also be found with ⌘K (Ctrl+K).
- **Lists work from the keyboard**: Tab to a list (services, containers, processes, websites, users and more, or your servers in the sidebar), move with the arrow keys, Home and End, and open a row with Enter or Space. The current row has a clear outline.
- **Test connection** (when adding or editing a server): tries the address, port and sign-in without saving the server or its password, then disconnects. For a server it hasn't seen before, it shows the fingerprint first. A saved password is used only if the address and everything about the sign-in are unchanged, so it's never sent somewhere new.
- **When a connection fails, Orbital explains why and what to try**: a wrong address, a closed port, a firewall, a web server on that port, a server that only accepts keys, too many keys in the SSH agent, a missing or public key file, a jump host in the way and more. From there you can try again or edit the server that failed.
- **A problem in one page no longer blanks the window**: if a page or dialog stops working, only that part shows a message, with Try again and Report it. Other tabs, open terminals and unsaved file edits carry on. Report it opens the Feedback page with a short report that leaves out error text that could be private; you can read and change it, and nothing is sent until you click Send.

### Changed
- **Text is easier to read**: small grey text, status colours, log colours and coloured text now have enough contrast (WCAG AA, 4.5:1) on the app's panels in both themes, with every accent colour. Some light-theme accent buttons are slightly darker too.
- **Adding a server is simpler**: just the address, username and how to sign in; the rest is under Advanced, which shows what you've changed. If this computer has SSH keys, one is already chosen and the others are a click away. Paste `user@host:2222` or a whole `ssh` command and it fills in the form.
- **Orbital starts faster**: it loads about 0.7 MB of its interface at launch instead of 4.9 MB. Pages load the first time you open them, the code editor when you open a file or a SQL query, and the terminal when you connect.

### Fixed
- **A saved password stays with its server**: if you change a saved server's address, port, username or connection type, its saved password and sudo password are removed, so they can't be sent to a different server or account. The form tells you before you save. A key's passphrase is kept, because it only opens the key file on your computer.
- **A refused key asked for its passphrase** even though the key had opened: Orbital now says that the server doesn't accept it. A wrong passphrase is asked for again, and a password isn't asked for again when the server only accepts keys.

## 1.15.0 (2026-12-01)

### Added
- **Getting started** (Home, for new users): four steps that tick themselves off: add a server, connect, see how it's doing, open a tool. Each has a button that takes you there; hide it any time. If you already have servers saved, it never shows.

### Changed
- **The "+" menu is easier to find your way in**: up to four suggestions for this server come first, with the reason (a disk filling up, failed services, high load, Docker or nginx found), then everything else grouped by area (Health & logs, Web & apps, Data & backups, Security & access, System, Notes & AI), with buttons to show one area.

## 1.14.1 (2026-11-30)

### Fixed
- **A list could disappear behind its side panel** (Docker showed "All 15" but no containers): a side panel widened in a bigger window, at another zoom or with the sidebar hidden kept that width in a smaller window and squeezed the list to nothing. Side panels, the file browser and the docked editor now always leave the other side room, whatever width was saved.

## 1.14.0 (2026-11-29)

### Added
- **Container limits** (Docker → a container → Limits…): cap a container's memory and CPU and choose whether Docker starts it again (never, when it fails, or always), changed live without a restart. For a Compose container it says that the compose file wins on the next `up`. Docker can't take a limit away once set, so the dialog says so and suggests a higher value instead.
- **Restart later** (System tab): schedule a server restart in so many minutes or at a time of day, with an optional message for everyone logged in, and cancel it until then. The tab shows a pending restart with a countdown.
- **Docker networks** (Images & volumes): every network with its driver, Compose project and attached containers; remove one nobody uses, or all unused custom networks at once. Docker's own (bridge, host, none) are kept.
- **Server report** (Home → Report…): every saved server in one table (OS, CPUs, memory, fullest disk, uptime, updates, security updates, restart needed, addresses), saved as CSV for a spreadsheet or Markdown for a wiki, or copied as a Markdown table.

### Changed
- **Many tabs fit better**: the tab row fades at the edge where more tabs are hidden, scrolls sideways with the mouse wheel, and brings the tab you pick into view.
- **Fold server groups** in the sidebar: click a group's name to fold it (the open server stays visible); folded groups show how many servers they hold and are remembered.
- **Compact density** (Settings → Appearance): tighter rows, tabs and buttons, and one line per server in the sidebar, to see more at once.

## 1.13.0 (2026-11-29)

### Added
- **Docker images and volumes** (Docker tab → Images & volumes): every image and volume with its size and the containers that use it, plus the build cache. Pull an image, remove one, or clean up untagged or all unused images and the build cache, with the space freed shown afterwards. Volumes hold data, so they're deleted one at a time, only when no container uses them, after typing the name; Show files opens one to look at or download.
- **System tab** (from the "+" menu): change the server's name (`/etc/hosts` follows, so sudo keeps resolving it), its time zone (with a preview of the time there), and whether its clock is kept in sync. It also warns when the server's clock is off from yours.
- **Browse through a server** (Port forwarding tab → Start proxy): a SOCKS5 proxy on this computer. A browser or app set to use it reaches websites, and machines on the server's private network, as if it were on the server. It listens on 127.0.0.1 only.
- **Service limits** (Services → Limits…): restart a service when it fails, cap its memory and CPU, and set how many processes and open files it may have. Saved as Orbital's own settings file beside the unit (the unit file isn't touched), checked by systemd (the old file comes back if it refuses), and applied with a restart if you choose. Limits on the SSH service need "lock me out" typed first.
- **Block an address permanently** (Fail2ban tab): a Fail2ban ban ends after the jail's ban time (10 minutes by default), after which the address disappears from the list. Block permanently adds a firewall (ufw) rule ahead of all others that keeps the address out on every port until you unblock it, and the tab lists these blocks. This connection's own address can't be blocked; it needs ufw installed and on.
- **New website's DNS step says why an old address still shows**: when resolvers still return a previous server's address (often for `www.`), it names that address and how long they will keep it cached (the record's TTL), and what to check if it doesn't change after that.

### Changed
- **Smoother interface**: the selection in every switch (like Running / Failed / All) and the line under the current tab slide to what you pick. Pages fade in as you switch tabs, dialogs open with a soft spring over a blurred background, and rows in lists such as services, firewall rules, bans and port forwards slide in and out instead of jumping. Buttons respond to a press, and fields glow when focused.
- **Tooltips appear quickly beside what they explain**, styled like the rest of Orbital instead of the system's late plain ones, and show at once while you move along a toolbar. Keyboard focus shows them too.
- **Loading shows the shape of what's coming** (shimmering lines) in Services, Docker, Files, the System tab and recordings, instead of an empty page or "Loading…". With "Reduce motion" on in your system settings, all animation is turned off.

### Fixed
- **Monitor's panels spilled over each other in a small window**: the Disks table ran into the Uptime panel. Panels now stack by the room Monitor really has (not the screen's width), and a wide table scrolls inside its panel.

## 1.12.1 (2026-11-28)

### Added
- **Typing in the terminal appears at once**, even on a far-away server: what you type at a shell prompt is drawn immediately instead of after a round trip, and the server's own echo confirms it (if it shows something else, its version wins). Never used for passwords, which aren't echoed, or in full-screen programs like vim and htop; Settings → Terminal → Show typing at once turns it off. Keys also go out in order, several at a time when typed quickly.
- **Drag a tab out to open it in its own window**, as in a browser: pull a tab (or a server in the sidebar or the server strip) away and let go, and it opens in a new window right there on the same connection. Right-click a tab or a server for Open in new window, Close tab, Copy ssh command, Edit and Disconnect. The new-window buttons are gone.

### Fixed
- **Saving a new file left an empty backup beside it** (`name.orbital-bak-<date>`, 0 bytes): an empty file has nothing worth keeping, so no backup is made for it any more. Backups of files with content work as before.

## 1.12.0 (2026-11-28)

### Added
- **Zoom with ⌘+ ⌘− ⌘0** (Ctrl on Windows and Linux): in a terminal they change its text size, in the editor the editor's, anywhere else the size of the whole interface. Each size is kept, and can also be set in Settings (Interface size is new).
- **Go to folder** (Files, ⇧⌘G or Ctrl+Shift+G, or the toolbar button): type or paste a path to jump straight there, as in the Finder. Folders are suggested as you type (Tab completes), `~` is your home folder, relative paths start where you are, a file's path opens the file in its folder, and recent folders are remembered per server.
- **Install Docker Compose** (Compose stacks tab): when Docker is there without its Compose plugin (as when only the engine and CLI were installed from Docker's own repository), one click installs Compose and Buildx with the packages that match how Docker came: docker-compose-plugin and docker-buildx-plugin for Docker CE, docker-compose-v2 and docker-buildx for Ubuntu's docker.io. Installing Docker from the "+" menu now brings Buildx along with Compose.

### Fixed
- **Smoother terminal**: the terminal now draws with the GPU (WebGL), like Warp or iTerm, instead of as page elements, so typing and fast output keep up with the screen. Without WebGL it falls back to the old way on its own.
- **Copying between servers failed with "permission denied"** for files and folders only root may read (under /root, /etc, /var/lib…), even for admins. When either server refuses, Orbital now streams the copy with sudo on both sides (tar through this computer), keeping contents and permissions; downloading root-only files and folders to this computer works the same way.

## 1.11.0 (2026-11-28)

### Added
- **SSH keys for a new user without leaving the dialog** (Users → Add user): the public keys in ~/.ssh on this computer are listed under the key box and added with a click, and New key makes a key pair for that user on the spot (named after them), its public half added at once.
- **Open in a new window**: the window button at the end of a server's tabs opens that tab in a window of its own, on the same connection; the one on a server in the sidebar opens the whole server in a new window (connecting there if it isn't open yet). Each window works on its own; alerts, update checks and reopening servers at launch stay with the main window, so nothing is sent twice.
- **More jails** (Fail2ban tab): ban addresses that keep failing on other services, like Protect SSH does for SSH: nginx password-protected pages, bots probing for files and malformed requests, Apache, Postfix, Dovecot, FTP and MySQL. Choose how many failures within how long, and how long the ban lasts, for each one; only services this server runs can be turned on. Every jail's limits can also be changed from its panel.

## 1.10.1 (2026-11-28)

### Added
- **Protect SSH** (Fail2ban tab): choose how many failed logins within how long ban an address, and for how long; longer bans for repeat offenders, a week for addresses banned again and again, and your own address never banned. Checked by Fail2ban before it's kept; the stock files aren't changed.
- **Banned now** (Fail2ban tab): every banned address is listed in the main view with its jail and an Unban button, and the tab refreshes on its own every 20 seconds.

### Fixed
- **False "server restarted" alerts**: an old reading (from before the Mac slept, or from a connection that was just replaced) no longer looks like a restart. Only a server whose uptime started counting again since the last reading is reported.
- **Health alerts repeating**: a server going back and forth around a limit no longer sends alert after alert. "Back to normal" waits for three calm minutes, and a new alert within half an hour of recovering needs five minutes in trouble.
- **"Show" on an alert opened an empty page** after the connection had been renewed in the background; it now opens that server, or Home if it's no longer open.
- **The firewall could lock you out**: adding a deny rule for the SSH port when an allow rule for it existed slipped past the lock-out check, because ufw replaces the existing rule instead of adding one after it. The check now sees it and stops it.

## 1.10.0 (2026-11-27)

### Added
- **One date range for all monitoring** (Monitor, Home and Uptime): pick the last hour, 6 hours, a day, 7 days, 30 days or your own dates once, and every chart follows it. History is now kept 30 days (it was 24 hours) and includes the load and network traffic; what Orbital had recorded before is kept.
- **See any moment in history**: point at Monitor's charts to see that minute's numbers, the changes Orbital made then and the busiest programs at the time; click to keep it. Only program names are recorded, never their arguments, which can hold passwords.
- **Changes and restarts on the chart**: service and container actions, config saves, package changes, deploys and server restarts are marked along the chart, so a spike can be matched with what caused it.
- **Growth per disk**: Monitor's disk table shows how fast each disk grows a day over the last week, with a small trend and when it fills at that pace.
- **Compare servers** (Home): one metric (CPU, memory, disk, load or network) for up to six servers on one chart over the chosen dates, with averages and peaks.
- **Network chart**: Monitor's history shows network traffic in and out beside CPU, memory and disk, with averages and peaks for the range.
- **Export history as CSV**: save the chosen range of a server's history to a spreadsheet from Monitor.
- **Disk-full forecast**: at last week's pace, Monitor and the Home card say when the fullest disk fills up (within a month).
- **Restart alerts**: when a connected server restarts, you're told, and so are your Telegram, email or agent channels.
- **Long job alerts**: installs, backups, uploads and updates that ran 2 minutes or more report how they ended to the channels that ask for job alerts.
- **Quiet hours** for alert channels: at night (or any hours you choose) only problems are sent; recoveries, warnings and finished jobs are left out.
- **Copy ssh command**: one click in the sidebar copies the command for a terminal outside Orbital, with port, key and jump hosts.
- **Keyboard shortcuts sheet**: ⌘/ (Ctrl+/ on Windows and Linux) lists every shortcut anywhere in the app.
- **Files opens in your folder of choice** (Settings → Starting Orbital): the home folder, /, the last folder you had open on that server, or a fixed folder such as /var/www.

## 1.9.0 (2026-11-27)

### Added
- **Alerts on Telegram, by email or through the AI agent** (Settings → Monitoring → Also send alerts to): health and uptime alerts go out the moment they happen, to a Telegram bot of your own, any SMTP mailbox, or the AI agent's bot on one of your servers. Pick which alerts each one gets, send a test, and turn one off without deleting it. Tokens and passwords stay encrypted on this computer.

### Fixed
- **Empty space before the sidebar and back/forward buttons in a browser** (the demo): the room for the window buttons is only left in the desktop app on a Mac.
- **Server name stayed indented with the sidebar hidden**: when several servers are open, the name and address now line up with the tabs below them; only the top row leaves room for the window buttons.
- **Changing a process's priority or stopping it asked for a sudo password**: for your own processes it now runs as you, and uses sudo only when the server refuses.
- **The security audit could time out on big disks**: its file scans now skip Docker data, caches and other bulky folders, run side by side and stop after 25 seconds each. The report says when one was cut short.

## 1.8.0 (2026-11-26)

### Added
- **Processes** (a tab on every server): every process as a ranked list or a tree of which started which, refreshed every 5 seconds, with CPU, memory, run time and priority. Pick one to see its threads, open files, listening ports, service and working folder, then stop, kill, pause, resume, reload (HUP) or change its priority; PID 1 and sshd are protected.
- **Disks** (a tab on every server): disks and partitions with sizes, SSD or spinning and SMART health, every filesystem with space and inode use, and what /etc/fstab mounts at boot. Warnings for full disks, running out of inodes, failing disks and fstab entries that aren't mounted.
- **Packages** (a tab on every server): everything installed (apt or dnf) with versions and sizes, a search of the repositories, and install or remove after a dry run lists every package that would change. Removing anything the server needs to boot or let you in (openssh-server, sudo, systemd, the kernel, …) asks you to type "lock me out".
- **Certificate check** (⌘K → Certificate check): any HTTPS, mail or other TLS server's certificate, checked from this computer the way a browser would: trusted or why not, who issued it, which names it covers, days left, key, protocol and cipher, with the whole chain.
- **New timer** (Cron tab): schedule a command as a systemd timer instead of a cron line, with presets (every 15 minutes, daily, weekdays …), systemd checking the schedule and showing the next run as you type, output in the journal and missed runs caught up after a reboot. Timers Orbital made can be removed from the list.


## 1.7.0 (2026-11-26)

### Added
- **SQL console**: run a query against any PostgreSQL or MySQL/MariaDB database, on the server or in one of its containers, from the Query button in the database tab. Results come back as a table you can copy into a spreadsheet; read-only by default, so the database itself refuses changes until you allow them. ⌘↵ runs it, and recent queries are kept per database. The activity log records each query's kind, size and fingerprint, never its text.
- **One-click SSH hardening**: the SSH server tab's Harden button fixes root login, password login, attempts per connection, X11 forwarding and the login time in one step. The settings go into Orbital's own file in sshd_config.d, checked with sshd -t before sshd reloads (open connections stay); changes that would lock this connection out need you to type "lock me out", and one click removes the file again.
- **Security audit** (a tab on every server): a read-only scan for extra root accounts, empty passwords, readable password files, unusual setuid programs, world-writable files and folders, databases listening on every address, passwordless sudo, docker group members and SSH key files others can change, worst first.
- **Kernel tuning** (a tab on every server): the sysctl settings that matter for a server (network and kernel hardening, swappiness, connection queue, file watches, Redis's overcommit), with the value now and the recommended one. Apply them in one step through Orbital's own file in /etc/sysctl.d; if the kernel refuses a value, the previous file is put back. Add any other sysctl key too.
- **Terminal recordings**: turn on "Record terminals" (Settings, or Activity log → Terminal recordings) and every new terminal's output is saved on this computer, never your keystrokes. Play recordings back at 1–8× with a seek bar and long pauses shortened, save them as asciinema .cast files, or delete them; recorded terminals show a REC badge, and each recording is in the activity log.


## 1.6.0 (2026-11-24)

### Added
- **Apps** (Compose stacks → Apps): install Uptime Kuma, Portainer, Vaultwarden, Gitea, n8n, Grafana, WordPress, Nextcloud, Metabase or Adminer in one click. Each one runs as a Compose stack that only the server itself can reach (127.0.0.1). Open opens it in your browser through SSH, and Publish with a domain sets up New website with HTTPS. Passwords are generated for you and shown once. They live only in a private `.env` file on the server, never in Orbital or its activity log. The name, the port and free memory are checked first.
- **More software to install** (the "+" menu): Caddy, PHP-FPM, Node.js, Memcached, Supervisor, chrony time sync, automatic security updates, WireGuard and the Prometheus node exporter, from the server's own package repositories. Each one gets its own tab.
- **Docker comes with Compose**: installing Docker from the "+" menu now also installs the Compose plugin when the system packages it.
- **Logins** (a tab on every server): who is signed in now, recent sign-ins, and failed SSH attempts over the last 24 hours with the busiest addresses and the user names they try. With Fail2ban, ban an address in one click.
- **Search logs** (a tab on every server): find a word or an error across the system journal or the files in /var/log, over the last hour to 7 days, with the matches highlighted and files one click away.
- **Certificates on Home**: a server's card says when one of its HTTPS certificates expires within three weeks (or has expired); click it for the certificates tab.

### Fixed
- **PHP-FPM on Debian and Ubuntu wasn't found**: Orbital only looked for its unit under one name. Versioned names such as php8.2-fpm are now found too.
- **New service with a folder failed** ("WorkingDirectory= path is not absolute"): the folder was written in quotes, which systemd takes literally. Nothing was left behind (the unit check refused it and it was rolled back); now it works.

## 1.5.0 (2026-11-24)

### Added
- **New service** (Services → New service): turn a command into a systemd service that starts at boot and restarts when it stops, with its folder, user and environment. The unit is checked by `systemd-analyze verify` before it's kept; environment variables go into a root-only file (fine for passwords and tokens), never into the unit or the activity log. A name the system already uses is refused, so nothing is overwritten.
- **Compose stacks** (a tab on every server with Docker): every Compose project on the server, wherever it was deployed from, plus new ones made here in /opt/stacks/<name>. A new stack's file is checked by `docker compose config` before it's saved. Deploy, pull and redeploy, restart, stop and read the logs, with live output; edit the file in the editor.
- **Add swap** (Monitor, on servers without swap): a swap file of a suggested size, on now and after reboots, with low swappiness. Nothing changes when swap is already on or the disk hasn't room.
- **Updates on Home**: each connected server's card says how many updates are waiting (security ones counted) and whether it needs a reboot; click it for the Updates tab. Checked when a server connects and every hour.
- **Last 24 hours** (Monitor tab): CPU, memory and the fullest disk, one point a minute, recorded while Orbital is connected and kept on this computer; gaps show when it wasn't. Each server's card on Home shows its CPU trend for the last two hours.
- **Compare a file across servers** (editor → the compare button): the open file next to the same path, or any path, on another connected server, side by side. Spot configuration drift between servers before it bites.
- **Notes** (a tab on every server): what runs where, how to deploy, who to call, saved as you type on this computer. Servers with notes show a note mark on Home.
- **Allow an SSH key on several servers at once** (SSH keys → Allow a key → "Also allow it on"): the same key on other connected servers, each with its own checks and activity-log entry, and a summary of where it worked.
- **When to warn** (Settings → Monitoring): choose the disk, memory and load levels that turn a server orange or red (and alert).

### Fixed
- **nginx broken by any site whose certificate (or file) was deleted** ("cannot load certificate … No such file or directory"). New website and the Nginx tab now name the file that breaks nginx and why, and offer **Turn this site off**: only its link in sites-enabled is removed, the site's file is kept (turn it back on or create the site again later), and if nginx still fails the link is put back. Files in conf.d, which have no link, open in the editor instead. This replaces the default-site-only button.

## 1.4.7 (2026-11-22)

### Added
- **Containers count too**: the health dot and alerts include containers stuck restarting or reported unhealthy by their health check, and favourite actions can restart a Docker container.

### Fixed
- **Backups find databases wherever they run.** The new-backup dialog lists every PostgreSQL, MySQL/MariaDB and MongoDB Orbital finds: installed or running on the server, and in running Docker containers ("MongoDB in the container analytics-mongo"), then the databases of the one you pick. A database in a container is dumped and restored inside it (`docker exec`), with the login its image's variables give (POSTGRES_USER, MYSQL_ROOT_PASSWORD, …); the backup is kept on the server like the others. With none found, "A database" is off and says so. Saving a database backup is refused when its dump tool is missing (on the server or in the container).
- **Network check lost its results when you switched tabs**, including a traceroute still running. Results now stay per server: a check carries on while you're elsewhere and is there when you come back, along with what you typed. The last 30 results, with their output, are kept on this computer between launches (Clear empties the list).

## 1.4.6 (2026-11-22)

### Added
- **Scheduled backups** (Backups tab, on every server): back up a folder (as .tar.gz) or a PostgreSQL, MySQL/MariaDB or MongoDB database every day or every week at a time you choose, and keep the last few. Backups run on the server from cron, so they happen when Orbital is closed too; they're kept in /var/backups/orbital (root only). Run one now, see each job's last run (and why it failed), download a backup, or restore it: a folder into a new copy beside the original (or over it, after typing its name), a database after typing its name.
- **Health alerts**: a notification when a connected server needs attention for a minute or more (a disk nearly full, memory or load high) or a service fails, and when it's back to normal. Mute one server with the bell on its card on Home; turn them all off in Settings → Monitoring.
- **Search everywhere** (⌘K): type two letters to find services, containers, nginx sites, bookmarked folders and open files on every connected server; choosing one opens it with that item selected.
- **Split terminals**: show two of a server's terminals side by side or one above the other (buttons at the right of the terminal tabs). **Type in several terminals**: choose terminals on any servers that get the same keys as you type; each shows a stripe while it's on.

## 1.4.5 (2026-11-22)

### Added
- **nginx routes** (Nginx tab → a site → **Routes**): send a path to an app on a port (`/api` → `127.0.0.1:3000`, with WebSockets), serve a folder (`/static` → `/var/www/…`), or redirect (`/old` → `https://…`, 301/302/307/308). Add, change or remove routes; each change is previewed as the lines that change, written to the site's own file (the real file behind its sites-enabled link) through safe save: a backup, `nginx -t`, and rolled back if nginx rejects it, then nginx reloads. The rest of the file stays exactly as it was. Routes written by hand are listed (and can be removed); nginx's own files (`default`, nginx.conf) are never changed.
- **All your servers on Home**: a card for every saved server, connected ones first, with CPU, memory, the fullest disk and uptime, and what needs attention (a disk nearly full, memory or load high, a failed service). Click a card to open or connect.
- **Health dots in the sidebar**: a connected server's dot turns orange or red when something needs attention, with the reason under its name (for example "Disk / 93%" or "nginx failed"); hover for all of them. Failed services are checked every minute.
- **Reopen where you left off**: at launch, Orbital connects again to the servers that were open, on the same tab, folder and tool tabs, with the same one in front. Servers that need a password or a new host key are left for you (one note says which). Turn it off in Settings → Starting Orbital.
- **Favourite actions**: the ☆ at the end of a server's tabs adds a one-click button under its name: restart or reload a service, open a file or a folder, or run a snippet. Hover a button and click × to remove it.

### Changed
- **A dropped connection reconnects by itself.** When the Mac slept, the network changed or the server restarted, the next action used to fail with "the connection to this server was lost" and a Reconnect button. Now Orbital reconnects in the background (right away, then after 3 and 10 seconds) and finishes what you were doing on the new connection: same tab, folder, open files with unsaved edits, and selections. Terminals end with the connection, as before (tmux sessions carry on). Only when it can't reconnect, or needs you (a password that isn't saved, a changed host key), does it ask.

## 1.4.4 (2026-11-22)

### Fixed
- **Getting an HTTPS certificate could change nginx's `default` site.** certbot writes HTTPS into the server block that serves the name, and into the default site when no block does; deleting that certificate later broke nginx for every change ("cannot load certificate … No such file or directory"). Orbital now lets certbot change only the name's own site file. When no site of its own serves the name (or it's named in `default` or nginx.conf), it gets the certificate alone (`certbot certonly`) and changes no nginx file, and says so.
- **nginx broken by its default site** (it still points at a deleted certificate, so nothing else can change): New website now says so and offers **Turn off nginx's default site**. That removes only its link in `sites-enabled/`; the file itself stays exactly as it is, and if nginx still fails the link is put back. Orbital never edits or deletes nginx's own files (`default`, `default.conf`, `nginx.conf`); "Delete website…" refuses them.

## 1.4.3 (2026-11-22)

### Added
- **Hide the right-hand pane** to give the list the whole width: the editor in Files, the details panel in Services, Docker, Nginx, Users, Cron and the other list pages. Use the button at the right end of the tab row, or ⌘\ (Ctrl+\ on Windows and Linux). Each tab remembers its choice; opening a file shows the editor again.

### Changed
- **Installing from the "+" window shows how far it got**: a ring fills up with the percentage instead of a spinning icon. It follows apt's own download and install progress, or dnf/yum's package count, then the first-time setup and starting the service.

## 1.4.2 (2026-11-22)

### Added
- **Copy and paste in Files** (⌘C / ⌘V on macOS, Ctrl+C / Ctrl+V on Windows and Linux, or the new Paste button):
  - files and folders copied in Finder, Explorer or a Linux file manager are uploaded to the open folder;
  - a file or folder copied in Orbital is pasted into another folder on the same server, or into a folder on another connected server;
  - a copied screenshot or image is uploaded as a PNG.

  The most recent copy wins, so copying something on your computer after copying in Orbital pastes that. A name already in the folder gets " copy" added (like Finder), so nothing is replaced. Copies on the same server keep permissions and times, use sudo when the folder needs it, and are recorded in the activity log.

### Changed
- **Usage statistics never show an error.** Sending already failed silently (no network, the statistics server down); now saving your answer does too.

### Fixed
- **Deleting an HTTPS certificate could break nginx** ("cannot load certificate … No such file or directory"). The check that a certificate isn't in use only searched /etc/nginx and skipped folders reached through links, so a site that nginx loads from elsewhere was missed. It now asks nginx itself for every file it loads (`nginx -T`).

## 1.4.1 (2026-11-22)

### Added
- **What's new**: after an update, a window in the middle of the screen says what changed since the version you had before (every version in between), and the main page shows the new version's changes, each with a short description, until you remove the card with ×. The new **Changes** page in the sidebar lists every version at any time. Each version links to its full notes on GitHub; the notes come with the app, so they work offline.
- **Feedback** (sidebar, and ⌘K "Send feedback…"): report a problem, suggest an idea or say what works, about Orbital in general, one part of it, or one change from the Changes page (each has a **Feedback** link). Only what you type, the Orbital version and your system are sent, to Orbital's own server; an optional contact lets us answer. It doesn't depend on the usage statistics setting.
- **Help** (sidebar): getting started, common tasks, what to do about "Not connected", "Permission denied", cloud firewalls, host key warnings and certificates, keyboard shortcuts, and where your data is kept.
- **Home** at the top of the sidebar (and in ⌘K) goes back to the main page; open servers stay connected.

### Changed
- **The usage statistics question is asked once at all**: not again after an update, a restart or closing it without an answer. Settings → Privacy turns statistics on or off any time.

### Fixed
- **The Orbital logo on the main page could be missing.** In a window shorter than the page, the top of the page (the logo) was cut off instead of the page scrolling; the logo is now also built into the app instead of loaded as a separate file.

## 1.4.0 (2026-11-22)

### Added
- **Test a website** (Nginx tab → a site → **Test**, and by itself after New website creates a site or gets its certificate): nginx's own check (`nginx -t`), a request on the server for that name (is nginx serving it?), and one from this computer over the internet (are DNS and the firewalls right?). A failure says where to look, for example a cloud firewall such as Oracle's security list or Hetzner's firewall.
- **Delete a website** (Nginx tab → a site → **Delete website…**): removes its nginx file and the links that enable it, then reloads nginx. A copy goes to /var/backups/orbital-nginx, and if `nginx -t` fails without the site everything is put back. Optionally also deletes its HTTPS certificate and its folder under /var/www. You type the domain to confirm, and it says when the same file serves other names too.

### Fixed
- **"Not connected (session …)" when the connection dropped** (the Mac slept, the network changed or the server restarted). The message now says so in plain words, any screen that finds the connection gone marks the server as disconnected at once, and **Reconnect** keeps your tab, folder, selections and an open New website dialog with everything filled in (which also has its own Reconnect button now).

### Fixed
- **HTTPS certificate: "points at <your server's address>, not this server".** The check asks two public resolvers and called the name "not this server" unless both confirmed, so one resolver that was slow or hadn't seen a new record yet made a correct record look wrong. Now a name points here when a resolver sees this server's address and none sees a different one (a lagging resolver is mentioned, not held against it); "not this server" appears only for a different address, and names it. New website goes on as soon as the record points here, while the Domains check keeps waiting until every resolver agrees.

### Added
- **Adjust a container for its new server before moving it** (Move to server… → "Adjust for the new server"):
  - **ports**: publish each one on every address (public) or on this server only, on any port number, or not at all; public ports come with a reminder about the cloud firewall (for example Oracle Cloud's security list);
  - **arguments** after the image: edit, remove or add (for example drop `--trusted-origins old.domain`);
  - **environment variables**: change, remove or add; values that look like passwords or tokens stay hidden and are kept unless you type a new one.

  The preview checks the target again as you edit (a port already in use there, …). It also points out what may still tie the container to the old server: domain names in its arguments or variables, and nginx sites on the old server that send a domain to this container's port (their certificate and DNS record stay behind).

### Changed
- **Switching tabs keeps your place.** Coming back to Docker, Services, Nginx, Users, Cron, Ports, Certificates, Fail2ban, Deploy, Updates, SSH server, Files or Monitor shows the same container, service or row selected, with the same search, filters, sort and sub-tab, while Orbital is open (forgotten when you disconnect). An open Move dialog stays open too.

## 1.3.9 (2026-11-21)

### Fixed
- **Files: "permission denied" in folders only root can change, even with sudo allowed.** The Files tab works over SFTP, which always runs as the login user and can't use sudo. Now, when the server refuses and the server's profile allows sudo, every action is done with sudo instead:
  - creating files and folders, renaming, deleting and permissions;
  - saving (in place, so the file keeps its owner and mode);
  - opening and listing folders the login user can't read;
  - downloading files and whole folders;
  - uploads and server-to-server copies into protected folders (sent to a private folder in /tmp first, then put in place with sudo and the temporary copy removed);
  - finding files (now also searches folders only root can read).

  Files and folders made this way belong to root, as with sudo on the command line. Each action is still recorded in the activity log.
- **Sudo when the server refuses, everywhere else too:**
  - **Deploy**: a step refused as the login user (an app folder owned by root, git's "dubious ownership" check, `EACCES` from npm) runs once more with sudo, and the log says so; git trusts the folder for that one run only. The checkout view (commit, changes) reads the same way.
  - **Snippets** run without sudo that the server refuses show **Run again with sudo** (not automatic, since running a command twice isn't always safe).
  - **Software detection** looks as root when sudo works, so config files only root can read are found.

  Reading screens (disk usage, processes, ports, users, cron, logs, nginx, sshd, updates, cleanup, databases) already looked as root when sudo works, and changes to the system (services, Docker, firewall, packages, certificates, users) already used sudo.

## 1.3.8 (2026-11-21)

### Fixed
- **Port forwarding that couldn't work said nothing.** The tunnel opened ("Portainer is on your computer at localhost:9000"), then the browser just failed when the server refused each connection. Orbital now tries the route once when you open a tunnel and says why it can't work: nothing listens on that port on the server, or the server's SSH settings don't allow forwarding (`AllowTcpForwarding no`). A tunnel that stops working later shows the reason in the Port forwarding tab.

## 1.3.7 (2026-11-21)

### Fixed
- **Docker: "permission denied while trying to connect to the docker API" in a container's logs** (and in Compose actions) on servers where the login user isn't in the docker group, even with sudo allowed. Orbital retries Docker commands with sudo when the daemon refuses the user, but only looked for that refusal in the error output, while logs and Compose fold errors into normal output. It now looks at both.

## 1.3.6 (2026-11-21)

### Fixed
- **AI agent: "Problem: telegram: The read operation timed out" filled the activity list.** The agent waits for new Telegram messages over one long request; now and then the network between the server and Telegram stalls, that request gets no answer, and the next one works, so nothing was lost. Now:
  - a stall is silent; only Telegram being unreachable for 5 minutes or more is shown, once, in plain words ("Telegram didn't answer in time", "this server couldn't look up api.telegram.org", …), with a line when it's back;
  - after two stalls the agent talks to Telegram over IPv4 only (on servers with IPv6, such as Hetzner's, the IPv6 route to Telegram is the usual cause);
  - a revoked bot token, or the same bot used by another program, is said at once with what to do;
  - retries back off from 1 to 30 seconds.

  The agent is now version 1.3.3: the AI agent tab offers **Update agent**. Repeated lines in its activity list show once with a count.
- **Moving a container: "permission denied while trying to connect to the docker API".** Whether Docker needs sudo on a server was decided from the wording of Docker's error, which newer Docker versions changed, so the move ran without sudo. It's now decided by whether `docker ps` works for the login user. If sudo isn't allowed either, the message says what to change (add the user to the docker group, or allow sudo for the server).
- **Software installed from "+" works without reconnecting.** After installing Docker, its tab said Docker wasn't installed until you reconnected; Orbital now looks at Docker again whenever it looks for software.
- **The server tabs at the top line up with the window buttons** (with two or more servers open): the strip is as tall as the top row, and many tabs scroll in their own space instead of sliding under the sidebar and back/forward buttons.

## 1.3.5 (2026-11-21)

### Added
- **Move a container to another server** (Docker tab → a container → **Move to server…**): Orbital recreates it there with everything it needs: the image (pulled by its exact version when it came from a registry, otherwise copied), its volumes and bind-mounted files and folders, its network, ports, restart policy, labels, user, limits and environment. **Move** stops it here first so its data is copied as it is (and starts it here again if anything fails); **Copy** leaves it running. Before anything starts it shows what will be copied and what's in the way on the target (a container with that name, a port in use, files that would be overwritten). Environment variables travel in a private temporary file, so passwords in them never reach a command line or the activity log. Data goes through this computer; the servers don't connect to each other.
- **"You may try" in the "+" window**: software Orbital has a tab for that isn't on this server yet (Docker, nginx, PostgreSQL, MariaDB, Redis, certbot, Fail2ban, ufw, HAProxy, Apache), installed from the server's own package repositories and started with one click, then its tab opens. ufw is installed switched off; a second web server when port 80 is taken asks first.


## 1.3.4 (2026-11-21)

### Changed
- **Usage statistics go only to Orbital's own server**, never to an outside analytics service: `stats-server/` is one Python file with SQLite and a password-protected dashboard, set up with `install.sh`. Builds ask and send only when the `ORBITAL_STATS_URL` address is set (https only). What is sent is unchanged.

## 1.3.3 (2026-11-21)

### Added
- **Anonymous usage statistics, only if you agree.** Orbital asks once whether it may send: the app version, your OS, how long it's open, and how many servers are connected and saved (numbers only), with a random install id. Never server names, addresses, user names, files, commands or anything typed. Change it any time in Settings → Privacy.

### Changed
- README: Download first, a "Your data" section, and wording for Windows and Linux too.

## 1.3.2 (2026-11-20)

### Added
- **Network check** (new tab on every server, from "+"): is a host, port or web address reachable *from the server*? Port (nc), HTTP(S) with status and time (curl), DNS, ping and traceroute, each with its full output one click away; recent checks are remembered per server. Answers "why can't my app reach the database/API?" without typing commands.
- **Databases, Redis and Apache in Docker.** Their tabs now work inside the container: a picker next to the toolbar chooses this server or a container (shown when there is a choice). Inside a container Orbital uses the login the image was started with (POSTGRES_USER/POSTGRES_PASSWORD, MYSQL_ROOT_PASSWORD/MARIADB_ROOT_PASSWORD, REDIS_PASSWORD); those values stay in the container. One-click backups are for databases installed on the server itself.

### Changed
- **Updates arrive sooner**: Orbital checks at launch, every hour (was every six), and when you come back to it after 20 minutes or more; one small request each time, and each new version is announced once.

### Fixed
- **"Couldn't read Redis: Redis is not installed on this server"** (also Apache, PostgreSQL, MySQL, MongoDB) when the program runs in Docker. Detection saw the container's process on the host and offered the tab, but the tab looked for the client on the host. A process inside a container no longer counts as installed on the server; running containers whose image is the program (postgres, mariadb, redis, valkey, mongo, httpd, …) are attached to the tab instead.

## 1.3.1 (2026-11-19)

### Added
- **Live logs** for containers (Docker tab), services (Services tab) and the service of every tool tab: new lines appear as they're written, no Refresh needed; **Live** pauses and resumes. The view keeps the newest 2,000 lines and follows the end unless you scroll up.
- **Logs between two times** (the calendar button next to Logs): pick from and to, or the last 15 minutes, hour, 6 or 24 hours, in this computer's time zone (`docker logs --since/--until`, `journalctl --since/--until`, up to 5,000 lines).
- **Search a log and show only errors and warnings** (the filter button next to Logs); errors and warnings are coloured.
- **Save a log to a file** (the download button next to Logs): the lines shown, filters included.
- **Bookmarks in Files**: the ☆ next to the path saves the folder for this server; saved folders show as chips under the path, one click away.
- **Find files by name** (the magnifier in the Files toolbar): searches below the current folder on the server, case-insensitive, skipping .git and node_modules, up to 200 matches, nearest first. Click a match to open the file or folder.
- **Download a whole folder** (select a folder → **Download folder**): packed on the server and streamed as one .tar.gz into Downloads, with live bytes, and stoppable.
- **AI agent: daily summary** in Telegram at a time you choose (AI agent tab): health, disks, memory, failed services and waiting updates, once a day in the server's time. Built from the server's own data, so it uses no AI credit.
- **AI agent: Send a test message**: the agent messages your Telegram account, proving the whole path (server → Telegram → you) works without spending anything on AI.

### Changed
- **Change the AI agent's model** (AI agent tab → **Change model**): pick another model your key can use, for example Opus ↔ Sonnet, without typing the key again. The agent on the server lists the models (Orbital never keeps the key) and uses the new one from your next message, starting a fresh conversation.
- **AI agent setup: choose the model from a list.** Check now loads the models your key can use (newest first; for ChatGPT only models that can chat) and you pick one; Claude Opus 5.5 is preselected when the key has it. Install waits until the check passed.
- **Docker: one log view, resizable.** A selected container showed its log twice (in the crash explanation and in the Logs tab below). Now Logs is the top pane and Inspect/Compose the bottom one; drag the line between them to change their heights (double-click resets), fold either with its arrow, and the layout is remembered.
- **Server tabs in order of use**: Files, Monitor, Terminal, Services, Activity.
- **The "+" for tabs opens an "Add a tab" window**: a searchable grid of everything that can open here, the software found on the server (with whether it runs) and the tools every server has, scrollable, with Enter opening the first match. The old drop-down ran off the screen once the list grew.

### Fixed
- **AI agent: "this agent is too old to list models" with no way forward.** When a server runs an older agent, the AI agent tab now shows a banner with **Update agent** at the top (the button used to sit among the others), the Change-model dialog offers **Update agent now** right where the error appears, and an agent whose version can't be read counts as out of date instead of hiding the button.
- **AI agent: it started but never answered** ("Telegram.call() got multiple values for keyword argument 'timeout'"). Telegram's getUpdates has its own `timeout` parameter (how long to wait for new messages), and the agent's HTTP wait was also called `timeout`, so every poll failed. The agent is now version 1.3.1: on a server that runs the old one, the AI agent tab shows **Update agent**.
- Setting up the AI agent shows plain steps (setting up, installing, saving your settings, starting) instead of what the installer downloads.
- **AI agent: "the AI provider answered 400" said nothing useful.** The provider's own reason is shown now (for example "Your credit balance is too low…" or "OAuth authentication is currently not supported"), and a Claude subscription token (sk-ant-oat…, the kind Claude Code uses) is recognised before anything is sent, with where to create a real API key.


## 1.3.0 (2026-11-19)

### Added
- **AI agent in Telegram** (new tab on every server): ask about a server from Telegram, any time, in plain words ("is everything OK?", "why is the site slow?", "show nginx errors from the last hour"), answered by Claude (Claude Opus 5.5 by default) or ChatGPT with your own API key. The agent runs on the server itself, so it answers when this computer is off.
  - Set up in two steps: a bot from @BotFather (token) and an AI key; **Check** tests both before anything goes to the server. **Install** adds Python's AI libraries in their own folder (/opt/orbital-agent) and a service, with live progress.
  - **Paired to your Telegram account only**, with a one-time code (`/start CODE`, valid 15 minutes, 5 tries); everyone else gets no answer.
  - **It looks freely, and asks before changing anything**: restarting or stopping a service or container, or running a command, is shown in the chat with the reason and runs only after you tap **Approve**.
  - It never reads keys, passwords or its own config; the bot token and the AI key are stored only on the server, in a root-only file, written through stdin, and never kept in Orbital.
  - **Telegram alerts**: it messages you when a service fails, a disk is over 90% full or a container keeps restarting (checked every 5 minutes, each problem once, and again when it's fixed).
  - The tab shows who it answers, its recent activity (questions, what it looked at, approvals), and lets you make a new pairing code, turn alerts off, stop, update, change the bot or key, or remove it with everything it stored.


## 1.2.0 (2026-11-18)

### Added
- **Port forwarding is easy to find and use**: the Tunnels tab is now **Port forwarding**, and opens with a **From** (port on the server) → **To** (port on this computer) form, for example a container started with `-p 127.0.0.1:8080:8080` at `http://localhost:8080`. Docker shows each running container's published ports with a one-click forward (server-only ones marked); ⌘K has "Forward a port…".
- **tmux**: the Terminal tab's tmux menu lists the server's tmux sessions to reattach and opens a new named one; a tmux session keeps running when Orbital disconnects. Settings → "Open terminals in tmux" makes every new terminal a tmux session (orbital-1, orbital-2, …, so after a restart the first terminal picks its session up again). Without tmux on the server you get a normal shell and a note.
- **"Why did it stop?" for containers**: a container that crashed, keeps restarting or fails its health check gets a panel in Docker that explains it in plain words: the exit code (137 killed, often out of memory; 139 crashed; 127 command not found; …), whether Docker killed it for using too much memory and its memory limit, how many times it was restarted, and the usual causes found in its last log lines (a port already in use, a database it can't reach, a missing file or environment variable, permission denied), with those lines below. Checkup lists containers that keep restarting or stopped with an error.
- **Shell inside a container**: Docker → a running container → **Shell** opens a terminal in it (`docker exec`, bash if it has it, else sh).
- **Disk cleanup** tab: how much the system journal (beyond 7 days), the package download cache, rotated old logs and Docker leftovers use, and **Free** for each, as a job with live output. Files, databases, current logs and Docker volumes are never touched. Checkup's "disk full" now points here.
- **Stop a process** from Monitor → What uses the CPU and memory → Processes: asks, sends SIGTERM, and offers to force it if it doesn't stop. PID 1 and sshd are refused.
- **Mouse back and forward buttons** go back and forward through folders in Files too (and between tabs and pages as before). On macOS Orbital catches the buttons itself, since the web view doesn't pass them on reliably.

### Fixed
- Clicking a server several times while it was connecting opened several connections and tabs for it; now only the first click connects.


## 1.1.1 (2026-11-17)

### Added
- **Stop a running job.** Running jobs have **Stop** (in their progress bar and in the sidebar's Jobs list). It ends the command on the server (SIGTERM, passed on by sudo) or the transfer between chunks; the job shows "Stopped" and the activity log records it.
- **Updates** tab on every server: the packages that can be upgraded (security updates first), **Check for updates** (`apt-get update` / `dnf makecache`), **Install updates** as a job with live output (configuration files you changed are kept), and **Reboot** when the server needs one (type the server's name to confirm). apt, dnf and yum.
- **Checkup** tab on every server: one click looks at disk space, memory, CPU load, failed services, waiting (security) updates, a needed reboot, the firewall, risky SSH settings and expiring certificates, and lists what needs attention worst first, in plain words, each with a button to the tab that fixes it.
- **Accent colour** in Settings → Appearance: amber, blue, teal, green, violet, rose or graphite, for primary buttons, selection, charts and running jobs (the terminal cursor follows).
- **Send several files at once**: the send button (⇄) in the Files toolbar, next to the terminal button, opens a picker to tick one or more files and folders, across folders; they go in one job with one progress and one Stop. Also in ⌘K: "Send a file to another server…".
- Every file row shows its permissions (`rwxr-xr-x`) with rename, permissions and delete buttons; owner and modification time are in the tooltip and the bottom bar.

### Changed
- Monitor and the server header show memory as used **of** total (for example "9.0 GB of 16 GB").

### Fixed
- **Test renewal (and Renew now) took minutes**: without a terminal, certbot renew first sleeps a random 0–8 minutes, so Orbital now passes `--no-random-sleep-on-renew`. While another certbot run holds its lock, the certificates page keeps showing the last list with a "certbot is busy" note and checks again every 10 seconds, instead of showing nothing.
- The Test renewal button explains what it's for: a rehearsal against Let's Encrypt's test servers, to make sure automatic renewal will work.

## 1.1.0 (2026-11-17)

### Added
- **See what's happening during long operations.** Renewing or requesting a certificate, copying between servers, uploads, database backups, `docker compose pull`/`up`, container and service actions and the New website wizard now show what Orbital is doing in words ("Asking Let's Encrypt for a certificate for example.com …"), the latest line the tool printed (certbot's "Waiting for verification…"), files and bytes for transfers, and the time so far, with "Details" for everything it printed.
- **Jobs keep running when you move on, and tell you when they're done.** Leave the tab (or the server) while a job runs: when it finishes, a notification says how it went, with **Show** to go back to it; when Orbital is in the background the system notification appears too. The new **Jobs** list in the sidebar shows what is running and what finished on every server, with its current step and time.
- **Send files to another server** from the Files tab ("Send to server…" when a file or folder is selected): any saved SSH server, connected on the spot if needed, with a folder browser for the destination, live files and bytes, and the option to carry on in the background. Data passes through this computer; the servers never connect to each other.
- **Import from another SSH config file**: the import dialog shows which file it reads and can read another one (**Choose file…**), remembered until you switch back to `~/.ssh/config`; Includes inside it still resolve against `~/.ssh`.
- **Command suggestions in the terminal**: under the terminal, commands from the server's shell history (bash, zsh, fish) and this session that start with what you typed, and common next steps after the last command (after `nginx -t`, `systemctl reload nginx`; after `systemctl restart x`, its status and logs; after `git clone`, `cd` into it; and more). **→** at the end of the line or a click types it; Enter is always yours. Text counts as a command only when the shell echoed it, so passwords typed at a prompt are never kept; history lines that look like they hold a password, token or key are left out. Turn it off in Settings.
- **One-line install scripts** with no security warnings: `install.sh` (macOS: the .dmg into /Applications; Linux: the .deb, .rpm or AppImage, whichever fits) and `install.ps1` (Windows: a silent per-user install). Both download the latest release from GitHub and check its SHA-256 checksum first. macOS and Windows only warn about unsigned apps a browser downloaded, so these open normally. The README and every release page show the commands; `.github/workflows/install-scripts.yml` runs them on macOS, Ubuntu, Fedora, AppImage and Windows.

### Fixed
- Settings → About gave the Linux data folder as `~/.local/share/.orbital`; it is `~/.local/share/orbital`.
- Development builds (`npm run tauri dev`) used the installed app's data folder, so servers added while testing appeared in the installed app. They now keep their own (`.orbital-dev` beside `.orbital`; `orbital-dev` on Linux, `Orbital-dev` on Windows); the installed app's data stays as it is.

## 1.0.1 (2026-11-17)

### Added
- **Import from `~/.ssh/config`** (Welcome screen, the sidebar's "+" menu, or ⌘K): every `Host` in the file and the files it includes, with its address, user, port, key and route shown before anything is saved. `ProxyJump` (including chains such as `bastion,admin@10.0.0.5:2200`) and the old `ProxyCommand ssh -W %h:%p` form become jump hosts, created first and reused when they are already saved. Hosts already saved (same host, port and user) are marked and skipped. `Match` blocks, unsupported `ProxyCommand`s, loops and routes with more than three jump hosts are pointed out instead of guessed at. Only the config files are read; keys stay where they are and nothing secret is copied.
- **Uptime monitoring** (sidebar → Uptime, or ⌘K): add websites (HTTP or HTTPS, with the status code to expect and optionally text the page must contain) and ports (TCP `host:port`), checked every 1, 5 or 15 minutes from this Mac while Orbital is open. Each check shows its state, the last 30 results, a latency sparkline, uptime over 24 hours and 7 days and the last error; pause, edit, delete or check now. When a check goes down or comes back, macOS shows a notification, the app a toast, and the activity log records it (new "Uptime" category). A failure is retried once a few seconds later before it counts, and restarting Orbital doesn't repeat an alert. HTTPS checks warn when the certificate expires within 14 days. With a server connected, its nginx sites' domains are offered as one-click checks. Results are kept for 7 days, up/down changes for 90.
- **Monitor: memory details.** How much memory is installed and how much Linux can use, what's in use, what's available, and a breakdown (programs, cache and buffers, free) with programs' own data, shared memory, kernel, file cache, data waiting to be written, memory promised to programs, active/inactive and swap. The Memory card says how much is installed and the share in use.
- **SSH keys tab** on every server: the keys that can sign in to the account (comment, type, fingerprint, restrictions, and which are on this computer); allow a key (one of yours, or one pasted) and remove one. Removing the last key this computer signs in with asks you to type "lock me out". Make new Ed25519 keys on this computer, with an optional passphrase, without ssh-keygen; after allowing one, switch the server's profile to it in one click.
- **Snippets** (sidebar, or ⌘K): saved commands with `{{blanks}}` filled in when you run them, as root or not, on one server or several at once, with each server's output side by side. Values are always passed as one quoted word. Eight examples to start with (disk space, biggest folders, failed services, restart a service, recent errors, …). Every run is in the activity log per server.
- **Earlier versions of config files**: the editor's history button lists the backups safe save keeps (the last 5), compares one with the editor side by side, and restores it through safe save, so it's checked and the current version is kept.
- **New website** (nginx tab, or ⌘K → New website): one domain from nothing to HTTPS in four steps. Orbital creates the A records in Cloudflare when an account there has the domain (or shows the records to add elsewhere), waits until public resolvers answer with the server's address, writes an nginx server block from a template (a folder of static files, or a reverse proxy to a local port) through safe save, enables it on Debian-style layouts, runs `nginx -t` and removes it again if the test fails, reloads nginx, then requests the Let's Encrypt certificate through certbot's nginx plugin. Refuses domains nginx already serves, existing files, system folders and ports 22/80/443. Every step is in the activity log (`website.create`).

- **Linux**: `.deb`, `.rpm` and AppImage packages for x86_64 (pre-release versions such as 1.1.0-beta.1 ship without the `.rpm`: RPM doesn't allow `-` in a version; `scripts/linux-bundles.sh` decides) (WebKitGTK 4.1: Ubuntu 22.04+, Debian 12+, Fedora 38+). Data lives in `~/.local/share/orbital`; the vault is tied to the machine-id. The AppImage updates itself, .deb and .rpm installs update after asking for your password. CI and releases build them, and an install test installs the .deb, starts Orbital headless, checks its data folder and private vault, and removes it again.

### Fixed
- Windows: `Include` lines in `~/.ssh/config` found no files, so hosts from included files were missing from the import; paths are also shown as `~/.ssh/…` there.
- On Linux the vault no longer accepts an empty or "uninitialized" machine-id, which would have given every such machine the same key; WebKitGTK's DMA-BUF renderer is off by default, because it shows a blank window with NVIDIA drivers and in many VMs.
- Running Orbital from a development build showed a blank document as its icon in the Dock, ⌘Tab and Mission Control; it now shows Orbital's icon.

## 1.0.0 (2026-11-17)

The first release, for macOS and Windows.

### Added
- **Domains page** (sidebar, or ⌘K → Domains and DNS): connect Cloudflare with an API token and manage the DNS records of your domains: add, change and delete A, AAAA, CNAME, TXT and MX records, proxied or DNS only, with the connected servers' public addresses one click away. Saved records are checked against public resolvers (Cloudflare and Google, over HTTPS) every 10 seconds until they are live. "Check a domain" checks any name at any provider. Tokens go to the vault, behind the Touch ID gate; every change is in the activity log under DNS.
- **Windows**: a per-user installer (`Orbital_x.y.z_x64-setup.exe`, no admin rights needed) built by the release workflow next to the Mac app, with the same in-app updates. Data lives in `%LOCALAPPDATA%\Orbital`; the vault key uses the Windows machine GUID; SSH-agent sign-in uses the Windows OpenSSH agent or Pageant; shortcuts use Ctrl (Ctrl+K, Ctrl+N, Ctrl+Shift+S) and Alt+← / Alt+→ for back and forward. Touch ID is macOS-only.
- The HTTPS certificate dialog checks that each name already points at the server before asking Let's Encrypt, and links to Domains when one doesn't.
- **Updates inside the app**: Orbital looks for a new version at launch and every six hours (Settings → Updates, or ⌘K → Check for updates). Click Update to download it, Restart to use it; servers, passwords and settings stay. Updates are checked against Orbital's signing key before they are installed. `npm run release -- patch|minor|major|beta` bumps the version everywhere, dates this file, commits and tags.
- **More kinds of connection**: FTP, FTPS (explicit TLS), WebDAV over HTTP or HTTPS (Nextcloud, ownCloud and others) and S3 with S3-compatible storage (Amazon S3, Backblaze B2, Cloudflare R2, Google Cloud Storage with HMAC keys, Wasabi, DigitalOcean Spaces, MinIO). Pick one in the server dialog; presets fill in endpoints and regions. These connections have the Files tab (browse, edit, upload files and folders, download, rename, delete) and the activity log; server tools stay SSH-only. Passwords and S3 secret keys go to the vault like the others.
- **Deploy tab**: register an app (folder, branch, build command, how to restart: service, Compose or a command), then deploy in one click: fetch, fast-forward only, build, restart, with each step's output live. Refuses when tracked files were changed on the server. Roll back to any recent commit; history with full logs.
- **Logs tab**: follow log files, service journals and container output live, several at once in different colours, with search, an errors-and-warnings filter, pause and wrap.
- **Tunnels tab**: use a port of the server (or of a machine only it can reach) from this Mac, for example a database for TablePlus. Listens on 127.0.0.1 only; suggestions from the server's listening ports; Open ports has a "Forward" button. Shows connections and traffic.
- **Cron tab**: every scheduled job (users' crontabs, /etc/crontab, /etc/cron.d) with its schedule in words, next runs in server time and last run from the cron log; add, edit, pause, resume and delete jobs in users' crontabs (through `crontab`, with a live schedule preview); Run now; systemd timers with Run now; the hourly/daily/weekly/monthly scripts.
- **Monitor: what uses the resources.** CPU (measured over one second) and memory by program, service, user or process, refreshed every 5 seconds; disk usage by folder, from any disk, clicking into folders to find what takes the space.
- Folders opened from a tool tab (Cron, nginx, fail2ban, …) are listed in the right-hand panel, with files opening in the editor below, instead of switching to Files.
- Terminals open as root (`sudo -i`, or `sudo -s` in a chosen folder) when the server's settings allow sudo, typing a saved sudo password invisibly. A `#` marks root tabs; a button opens a shell as your own user instead; Settings has the default.
- The window can be dragged by its top bars (Tauri drag regions; `-webkit-app-region` does nothing in the macOS web view).
- **Database tabs**: PostgreSQL, MySQL/MariaDB and MongoDB list databases with size, tables and connections, and back any one up to this Mac in one click (dumped on the server, downloaded, removed from the server). Redis shows memory, keys per database, clients and hit rate, with snapshot and flush (typed confirmation).
- **Apache tab**: virtual hosts from `apachectl -S`, Debian sites to enable or disable (undone if configtest fails), loaded modules, reload.
- **HAProxy tab**: frontends, backends and servers from haproxy.cfg; with a stats socket, live server status and Drain / Maintenance / Back in rotation.
- **Users tab** on every server: accounts with groups, admin rights, shell, sign-in status and SSH keys; add a user with password and/or SSH keys, groups, shell, home, primary group, UID, expiry and system-account options; change groups, shell, password, add keys, lock, unlock, delete. Your own account and root are protected from lockout.
- The sidebar can be resized by dragging its edge, and hidden (button or ⌃⌘S); the sidebar and back/forward buttons stay in the same place either way.
- Light theme, with a sun/moon switch at the top of the sidebar and "Match macOS" in Settings.
- **Settings page** (bottom of the sidebar): theme, editor font size, word wrap and minimap, terminal font size, monitoring refresh rate, reset remembered tabs, about.
- **⌘K command menu** (cmdk): jump to any server, tab or page, open detected software, reconnect, switch theme.
- Drag the line between the two parts of any page to resize them; widths are remembered, double-click restores the default.
- Close buttons (and Esc) on detail panels: nginx sites, containers, services.
- Docker: filter containers by state, sort by name, state, image, CPU or memory, ascending or descending; a **Compose** tab beside Logs and Inspect with the compose file, Edit, Apply changes (`up -d`), Restart service and Pull images.
- Monitor: **Server details** with hostname, OS, machine type and vendor, addresses, gateway, DNS, time zone, boot time, pending updates, reboot needed, failed services, logged-in sessions and AppArmor/SELinux.
- **HTTPS certificates tab** (certbot): certificates with expiry and auto-renewal status; request, renew, test renewal and delete; "Get HTTPS certificate" from an nginx site.
- **Firewall tab** (ufw): add, change and delete rules, turn the firewall on and off, with a check that the current SSH connection stays reachable.
- **Fail2ban tab**: jails, banned addresses, ban and unban.
- **SSH server tab**: effective sshd settings checked against hardening advice, and who is logged in.
- **Open ports tab**: listening ports with program, service, exposure and firewall verdict.
- Tool tabs behind a "+" button for software detected on the server, and an Nginx tab with sites, upstreams and config files.
- Folder upload, and copying files and folders between two connected servers.
- Jump hosts (ProxyJump), with a separate host-key check and credentials per hop.
- Optional Touch ID before saved credentials are used.
- Back and forward between pages (arrows next to the window buttons, two-finger swipe, ⌘[ and ⌘], mouse side buttons).
- After changing the connection settings of a connected server, Orbital offers to reconnect so they take effect (or later, from a banner).
- Files opened from a tool tab (nginx, SSH server, …) open in an editor beside that tab instead of switching to Files.
- Terminal tabs can be renamed by double-clicking them.
- GitHub release workflow, issue and pull request templates, Dependabot, code of conduct.

### Changed
- **No more Keychain prompts.** Saved passwords live in Orbital's own encrypted vault (ChaCha20-Poly1305, keyed to this Mac). Data moved to a hidden folder, `~/Library/Application Support/.orbital`; the database moves there by itself. Passwords saved in the Keychain before aren't read (that would prompt again): Orbital asks for each once, on the next connect, and remembers it.
- Notifications use Sonner, dialogs use Radix Dialog (focus stays inside, screen readers get titles), live numbers animate with NumberFlow.
- **Renamed from Outpost to Orbital**, with a new logo. On first start Orbital copies the old database (servers, trusted host keys, activity log) from `~/Library/Application Support/app.outpost.desktop`, leaving the original in place, and moves saved passwords from the old Keychain entries the first time each is used. Backups made under the old name (`*.outpost-bak-*`) are still listed.
- The "+" menu only lists software Orbital has something to show for (its own tab, or config and log files it found).
- "Save and connect" on a connected server reconnects it when connection settings changed, instead of keeping the old connection.
- Docker is now a tool tab that opens by default when the server has Docker.
- Security problems are reported through GitHub private vulnerability reporting.

## 0.1.0

First version: SFTP browser, Monaco editor with safe save, systemd services, Docker, monitoring, terminal and a hash-chained activity log.
