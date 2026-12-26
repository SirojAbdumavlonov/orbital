# Orbital usage statistics server

Where Orbital's anonymous usage statistics go: your own server, no outside service. A Python file (standard library only), the dashboard's files in `web/` and a SQLite database.

Orbital reports by default, without asking; Settings → Privacy turns it off. Only these fields are sent:

| Field | What it is |
|---|---|
| `install`, `session` | a random id per installation and one per run |
| `event`, `minutes` | `opened`, or `active` every few hours, and the minutes open since the last report |
| `version`, `updatedFrom` | the app version, and the one before it right after an update |
| `os`, `osVersion`, `distro`, `arch` | the system, its major version, the Linux distribution, the processor type |
| `language`, `theme`, `settings` | the interface's language and theme, and which of eight settings are on |
| `connected`, `saved`, `types` | how many servers are connected and saved, and saved connections per type |
| `views`, `features` | how often each page was opened and each feature used |
| `errors`, `crashes` | how often kinds of error (`command:kind`) and parts of the window failed, never a message |
| `lastSession` | how long the run before was open, as one of five ranges |
| `name` | only when the person turned on "Share details" and wrote one |

Names of pages, features and the like come from fixed lists, the same in `orbital_stats.py` and in the app's `crates/orbital-core/src/stats.rs` (a test compares them). A word the server doesn't know yet counts as "other", so update the server before releasing an app with new ones. Anything else is dropped. Older versions of Orbital send fewer fields and keep working. The server stores no IP addresses, writes no request log, and deletes events after 400 days.

## Feedback

The same server receives what people write on Orbital's **Feedback** page (`POST /v1/feedback`), only when they click Send: the kind (problem, idea, praise, other), what it's about, the message (up to 4000 characters), an optional contact for a reply, and the Orbital version and OS. No IP addresses either; at most 60 messages an hour are taken (a spam brake). They're listed, newest first, on the dashboard's Feedback page and as JSON at `GET /v1/feedback` (same sign-in). Updating an existing server adds the table on start; nothing else to do.

## Set it up

1. On your server, from a copy of this folder:

   ```bash
   sudo sh install.sh
   ```

   It installs `orbital-stats` as a systemd service on `127.0.0.1:8787` and prints the dashboard password once (it's kept in `/etc/orbital-stats.env`).

2. Give it a domain with HTTPS. In Orbital: the server's **Nginx** tab → **New website** → domain (for example `stats.example.com`) → **Reverse proxy** to port **8787** → **Get certificate**. To keep visitors' IP addresses out of nginx's log too, add `access_log off;` inside that site's `server { … }` block.

3. In GitHub: **Settings → Secrets and variables → Actions → Variables** → add `ORBITAL_STATS_URL` = `https://stats.example.com` (a variable or a secret both work). Releases built after that send here.

## The dashboard

Open `https://stats.example.com/` and sign in as `orbital` with the password from step 1. Everything follows the period, version and system chosen at the top, and is compared with the period before.

- **Overview**: active and new people, times opened, hours, errors and crashes, each with its chart; when Orbital is opened; whether people stay
- **Usage**: pages, features, session length, servers per person, connection types, settings
- **People**: versions and updates, systems, processors, language, theme, and names people chose to share
- **Reliability**: errors and crashes over time and where they happen
- **Feedback**: what people wrote, by kind, with search

`GET /v1/summary` gives the same numbers as JSON.

## Update it

Copy this whole folder to the server and run `sudo sh install.sh` again. The password and data are kept, and the database gains the new columns by itself. (`orbital_stats.py` alone is no longer enough: the dashboard is in `web/`.)
