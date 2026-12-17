# Teams

A team shares **servers and snippets** between its members' Orbital apps and keeps one
**audit log** for admins. It runs on a **self-hosted team server** (`orbital-team-server`,
crate `crates/orbital-team`). The same program can be hosted as a service later.

Orbital stays local-first: without a team nothing changes, and a team server that goes
away leaves every member with a working copy of what was last synced.

## What the server can and cannot see

The server is **not trusted with content**. It stores:

| Stored in the clear | Stored encrypted (ChaCha20-Poly1305, team key) |
| --- | --- |
| team and member names, roles, public keys | server records (name, host, port, user, group, jump host) |
| record ids, kinds (`server`, `snippet`), revisions, times, sizes | snippet records (name, command, description) |
| who changed what and when | audit events (commands, targets) |

**No passwords, passphrases, private keys or key file paths ever leave a member's
computer.** Each person signs in to servers with their own key. A team can only share *where*
the servers are, not *how to log in*.

## Keys

- Every member has an **identity** made on their computer: an Ed25519 key (signs requests) and
  an X25519 key (receives the team key). The private halves live in the local vault, never on
  the server. There are no passwords on the team server at all.
- The team has one random **team key** per *epoch* (starts at 1). Records are sealed with it.
  The additional data of every record binds team, record id, kind, revision and epoch, so the
  server can neither swap blobs between records nor present an old revision as a new one.
- The team key reaches a member **wrapped** for their X25519 key (ephemeral X25519 +
  HKDF-SHA-256 + ChaCha20-Poly1305, bound to team, epoch and member).
- Requests are signed (`method`, path and query, time, a random nonce, SHA-256 of the body). The
  server checks the signature against the member's public key, allows 5 minutes of clock
  difference and refuses a signature it has already seen. The nonce is why two identical calls in
  the same second are not mistaken for a replay.

## Joining

1. An admin makes an **invite** (role, label, 7 days). The app creates a random secret and sends
   the server only its hash; the secret is in the link `orbital://join?server=…&team=…&secret=…`.
2. The invitee opens the link, makes an identity and asks to join. The server records them as
   **pending**; they cannot read anything yet.
3. The admin's app shows the pending member with a **fingerprint** (`7F3A-92C1-…`). The admin
   confirms it with the person by voice or chat, then approves: the app wraps the team key for
   that member. The fingerprint is what stops a malicious server from slipping in its own key.
4. The member is **active** and syncs.

## Roles

| Role | Can |
| --- | --- |
| viewer | read servers, snippets |
| member | read and edit servers and snippets, send their audit events |
| admin | the above, plus invite, approve and remove members and viewers, read the audit log, rotate the key |
| owner | everything, including admins and other owners; the last owner cannot leave or be removed |

Roles are enforced for what the **team server** does. They cannot stop someone's laptop from
connecting to a server over SSH: that is decided by the server's `authorized_keys`, which is
what **access** (below) changes.

## Server access

- A member picks one of their SSH keys. The app publishes its public line as a record of kind
  `ssh_key`, id `key-<member id>`, **signed with the member's Ed25519 identity** over team,
  member, time and key. The team key alone is not enough to publish a key in someone's name.
- Each app keeps every verified key it has seen for a member, including replaced ones.
- **Give access** (only to a member this computer has verified, only for the key that was on
  screen) adds that key to `authorized_keys` of the account the admin connects as, over the
  admin's own SSH connection. The team server takes no part in it.
- **Take away** removes every line holding any key that was ever theirs. It is refused if one
  of those keys is also a key on the admin's computer, so publishing someone else's key can't
  get them locked out. It works after the person has left and without the team server.
- Who has access is read from the servers each time; there is no list of grants to drift.
- Not covered: passwords they know, keys they added themselves, other accounts on the server,
  and SSH sessions that are already open.


Access can also be given for a while (1 hour to 30 days in the app). The line is then written
with OpenSSH's `expiry-time` option, in the server's own clock, so sshd refuses the key after
that moment whether or not anyone opens Orbital. The line stays until it is taken away, and is
shown as ended. A key that is also on the giving admin's computer can't be given an end date.

## Leaving and removal

Removing a member blocks them at once. Because they hold the current team key, an admin's app
then **rotates** it: a new epoch, a new key wrapped for everyone who remains, and every record
re-sealed, all in one request. What the removed person already copied stays readable to them;
nothing new does.

## Sync

Records have a revision. A write names the revision it started from (`base_rev`); if someone
else wrote first the server answers `conflict` with the current record and the app keeps both
versions for the user to choose. Deletions are tombstones. Pulling asks for changes since a
cursor.

## One server per team

A team lives on exactly one team server, which is its single source of truth. **Team servers do
not synchronise with each other.** A person can belong to teams on different servers; the app
talks to each separately and nothing passes between them.

What synchronises is each member's app with that server: a pull on start, when the window gets
focus and about every 30 seconds while open (`GET …/records?since=<cursor>`), and a push after
each local edit. Offline, the app keeps working from its last copy and sends queued edits later.

For availability, back up or replicate the server's one SQLite file (for example with
Litestream, or a nightly copy) and restore it on a spare machine. Running two live servers for
one team would need merge rules between servers and is not planned.

## Hosting

`orbital-team-server` speaks plain HTTP and expects to sit behind a reverse proxy that does TLS
(Caddy, nginx). The app refuses `http://` team servers except on localhost.

By default, creating a team needs the **setup token** printed when the server first starts, so
strangers cannot create teams on someone else's server. With `ORBITAL_TEAM_OPEN=1` anyone can
create one, within limits: 5 new teams an hour per address and 100 in all, 5,000 teams, and per
team 50 members, 200 open invites, 5,000 records and 5 MiB. The per-address limit reads
`X-Forwarded-For` only from a proxy on the same machine.

### On a Linux server

1. Point a DNS record at the server, for example `team-test.example.com`.
2. Build the program (needs [Rust](https://rustup.rs) and a C compiler), from a checkout of this
   repository:

   ```sh
   cargo build --release -p orbital-team --features server --bin orbital-team-server
   sudo install -m 755 target/release/orbital-team-server /usr/local/bin/
   ```

3. Save as `/etc/systemd/system/orbital-team.service`:

   ```ini
   [Unit]
   Description=Orbital team server
   After=network.target

   [Service]
   DynamicUser=yes
   StateDirectory=orbital-team
   Environment=ORBITAL_TEAM_DB=/var/lib/orbital-team/team.db
   Environment=ORBITAL_TEAM_BIND=127.0.0.1:8787
   Environment=ORBITAL_TEAM_OPEN=1
   ExecStart=/usr/local/bin/orbital-team-server
   Restart=on-failure

   [Install]
   WantedBy=multi-user.target
   ```

   then `sudo systemctl daemon-reload && sudo systemctl enable --now orbital-team`. The setup
   token is in `journalctl -u orbital-team` from the first start.
4. Put TLS in front. With Caddy, in `/etc/caddy/Caddyfile`:

   ```
   team-test.example.com {
       reverse_proxy 127.0.0.1:8787
   }
   ```

   With nginx, a normal site with a certificate and, in its `location /`:
   `proxy_pass http://127.0.0.1:8787;`, `proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;`
   and `client_max_body_size 16m;`.
5. Check it: `curl https://team-test.example.com/v1/health` answers `{"ok":true,…}`.
6. Back up `/var/lib/orbital-team/` regularly.

### Making it the app's default server

The address is the `ORBITAL_TEAM_URL` build variable. For releases, set it as a repository
variable on GitHub (Settings → Secrets and variables → Actions → Variables). A development build
reads it from its environment: `ORBITAL_TEAM_URL=https://team-test.example.com npm run tauri dev`.
Unset, the app asks for an address and a setup token.

## Built and not built

- Done: crypto core, protocol, the server (teams, invites, approval, roles, removal and key
  rotation, records with revisions, audit upload and read) and a client library, all with tests
  (`cargo test -p orbital-team --all-features`; CI runs them). The database file is created
  private (0600).
- Next: the app side (Settings → Team, create/join, sync into the sidebar, members and roles,
  audit viewer), the install script and Docker image, and "remove this person's key from every
  server".
- Not planned for the first version: sharing passwords or keys, SSO.

## How the app knows whom to trust

Encrypting a key to someone proves nothing about who did it, and the team server knows
everybody's public keys. So:

- A team key is only accepted as a **signed hand-off**, from a member this computer trusts to
  hand out keys. A joiner starts out trusting one person: the inviter, whose id is in the invite
  link (`by=`), which reaches them outside the server. After that, trust comes from the roster a
  trusted admin signed, or from a fingerprint the user compared themselves.
- A key for an older epoch than one already seen is refused.
- A rotation wraps the new key only for members this computer has verified. If the server
  lists anyone else as active, nothing is sent and the admin is asked to check them first.
- Shared servers and snippets wait for the user to accept that exact revision.
