import { AlertTriangle, Check, Copy, KeyRound, Link2, LogOut, Plus, RefreshCw, Server, ShieldCheck, TerminalSquare, UserPlus, Users } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { AccessDialog, MyKeyDialog, type AccessSubject } from "../components/TeamAccess";
import { confirm, Modal } from "../components/ui";
import { api, asApiError, Snippet, TeamInviteRow, TeamItem, TeamMember, TeamRole, TeamSummary, TeamView } from "../lib/api";
import { useKept } from "../lib/kept";
import { canManage, rolesFor, ROLE_LABEL, shareable, splitItems } from "../lib/teams";
import { useStore } from "../store";

const why = (e: unknown) => asApiError(e).message.replace(/^Invalid input: /, "");

/** Teams: servers and snippets shared through a self-hosted team server. */
export function TeamsView() {
  const [teams, setTeams] = useState<TeamSummary[] | null>(null);
  const [selId, setSelId] = useKept<string | null>("teams:sel", null);
  const [dialog, setDialog] = useState<"create" | "join" | null>(null);
  // The server this build creates teams on; null = the user types their own.
  const [builtIn, setBuiltIn] = useState<string | null>(null);
  useEffect(() => { api.teamDefaultServer().then(setBuiltIn).catch(() => {}); }, []);
  const load = useCallback(() => api.teams().then((l) => { setTeams(l); return l; }).catch(() => { setTeams([]); return [] as TeamSummary[]; }), []);
  useEffect(() => { void load(); }, [load]);
  const sel = teams?.find((t) => t.id === selId) ?? teams?.[0] ?? null;
  const added = (t: TeamSummary) => { setDialog(null); setSelId(t.id); void load(); };

  return (
    <div className="view">
      <div className="domains">
        <nav className="domains-nav">
          {teams?.map((t) => (
            <button key={t.id} className={`nav-item ${sel?.id === t.id ? "on" : ""}`} onClick={() => setSelId(t.id)} title={t.server}>
              <Users size={14} /> <span className="grow" data-no-i18n>{t.name}</span>
            </button>
          ))}
          <button className="btn domains-add" style={teams?.length ? undefined : { marginTop: 0 }} onClick={() => setDialog("join")}><Link2 size={13} /> Join a team</button>
          <button className="btn domains-add" style={{ marginTop: 6 }} onClick={() => setDialog("create")}><Plus size={13} /> Create a team</button>
        </nav>
        {sel ? (
          <TeamPage key={sel.id} team={sel} onGone={() => { setSelId(null); void load(); }} onRenamed={load} />
        ) : teams ? (
          <div className="empty"><div>
            <h3>Work on the same servers</h3>
            <p>Give a teammate access to a server in one click, and take it away when they leave. Passwords and private keys are never shared: everyone signs in with their own key.</p>
            <p className="faint">{builtIn ? "If a teammate already made a team, ask them for an invite link." : "A team lives on a team server you run yourself. If a teammate already set one up, ask them for an invite link."}</p>
            <div className="row" style={{ justifyContent: "center", gap: 8, marginTop: 14 }}>
              <button className="btn primary" onClick={() => setDialog("join")}>Join with an invite link</button>
              <button className="btn" onClick={() => setDialog("create")}>Create a team</button>
            </div>
          </div></div>
        ) : <div />}
      </div>
      {dialog === "create" && <CreateDialog builtIn={builtIn} onClose={() => setDialog(null)} onDone={added} />}
      {dialog === "join" && <JoinDialog onClose={() => setDialog(null)} onDone={added} />}
    </div>
  );
}

function CreateDialog({ builtIn, onClose, onDone }: { builtIn: string | null; onClose: () => void; onDone: (t: TeamSummary) => void }) {
  const [f, setF] = useState({ server: "", name: "", me: "" });
  // A build with a team server built in always uses it; only one without asks for an address.
  const own = !builtIn;
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const ready = !!f.name.trim() && !!f.me.trim() && (!own || !!f.server.trim());
  async function go() {
    if (!ready || busy) return;
    setBusy(true);
    setError(null);
    try { onDone(await api.teamCreate(own ? f.server : builtIn!, "", f.name, f.me)); } catch (e) { setError(why(e)); setBusy(false); }
  }
  const field = (k: keyof typeof f, label: string, placeholder: string, hint?: string) => (
    <label className="field"><span>{label}</span>
      <input className="input" placeholder={placeholder} value={f[k]} onChange={(e) => setF({ ...f, [k]: e.target.value })} onKeyDown={(e) => e.key === "Enter" && go()} />
      {hint && <small className="hint">{hint}</small>}
    </label>
  );
  return (
    <Modal title="Create a team" subtitle="You will be its owner, and can invite people once it exists." onClose={onClose} keepOnOutsideClick
      footer={<><button className="btn" onClick={onClose}>Cancel</button><button className="btn primary" disabled={!ready || busy} onClick={go}>{busy ? "Creating…" : "Create team"}</button></>}>
      <div className="form">
        {field("name", "Team name", "Platform")}
        {field("me", "Your name, as teammates will see it", "")}
        {own && field("server", "Team server address", "https://team.example.com", "Where orbital-team-server is running. It needs https, except on this computer (http://127.0.0.1:8787).")}
        {error && <div className="notice bad-text" style={{ margin: 0 }}>{error}</div>}
      </div>
    </Modal>
  );
}

function JoinDialog({ onClose, onDone }: { onClose: () => void; onDone: (t: TeamSummary) => void }) {
  const [link, setLink] = useState("");
  const [me, setMe] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const ready = !!link.trim() && !!me.trim();
  async function go() {
    if (!ready || busy) return;
    setBusy(true);
    setError(null);
    try { onDone(await api.teamJoin(link, me)); } catch (e) { setError(why(e)); setBusy(false); }
  }
  return (
    <Modal title="Join a team" subtitle="An admin approves you before you can see anything." onClose={onClose} keepOnOutsideClick
      footer={<><button className="btn" onClick={onClose}>Cancel</button><button className="btn primary" disabled={!ready || busy} onClick={go}>{busy ? "Joining…" : "Join"}</button></>}>
      <div className="form">
        <label className="field"><span>Invite link</span>
          <input className="input mono" placeholder="orbital://join?…" value={link} onChange={(e) => setLink(e.target.value)} onKeyDown={(e) => e.key === "Enter" && go()} />
          <small className="hint">Use a link you got from the person themselves. It is also how Orbital knows who to trust for the team's key.</small>
        </label>
        <label className="field"><span>Your name, as teammates will see it</span>
          <input className="input" value={me} onChange={(e) => setMe(e.target.value)} onKeyDown={(e) => e.key === "Enter" && go()} />
        </label>
        {error && <div className="notice bad-text" style={{ margin: 0 }}>{error}</div>}
      </div>
    </Modal>
  );
}

function TeamPage({ team, onGone, onRenamed }: { team: TeamSummary; onGone: () => void; onRenamed: () => void }) {
  const toast = useStore((x) => x.toast);
  const loadProfiles = useStore((x) => x.loadProfiles);
  const [view, setView] = useState<TeamView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [dialog, setDialog] = useState<"invite" | "share" | "key" | { check: TeamMember } | { access: AccessSubject } | null>(null);
  const alive = useRef(true);
  const sync = useCallback(async () => {
    setLoading(true);
    try {
      const v = await api.teamSync(team.id);
      if (!alive.current) return;
      setView(v);
      setError(null);
      if (v.name !== team.name) onRenamed();
    } catch (e) {
      if (alive.current) setError(why(e));
    } finally {
      if (alive.current) setLoading(false);
    }
  }, [team.id, team.name, onRenamed]);
  useEffect(() => {
    alive.current = true;
    void sync();
    const t = setInterval(() => { if (!document.hidden) void sync(); }, 30_000);
    return () => { alive.current = false; clearInterval(t); };
  }, [sync]);

  async function act(run: () => Promise<unknown>, failed: string, done?: string) {
    try {
      await run();
      if (done) toast({ kind: "success", title: done });
    } catch (e) {
      toast({ kind: "error", title: failed, body: why(e) });
    }
    await sync();
  }

  const accept = (i: TeamItem) => act(async () => { await api.teamAccept(team.id, i.id, i.rev); await loadProfiles(); }, "Couldn't add that");
  async function unshare(i: TeamItem) {
    if (!(await confirm({ title: `Stop sharing "${i.name}"?`, body: "It disappears from the team's list. Everyone keeps the copy they already have.", confirmLabel: "Stop sharing" }))) return;
    await act(() => api.teamUnshare(team.id, i.id), "Couldn't stop sharing it");
  }
  async function removeMember(m: TeamMember) {
    // Someone who shared an SSH key may be able to sign in to servers: deal with that first.
    if (!m.pending && m.sshKey) return setDialog({ access: { mode: "remove", member: m } });
    if (!(await confirm({ title: m.pending ? `Turn ${m.name} away?` : `Remove ${m.name} from the team?`, body: m.pending ? "They will need a new invite to ask again." : "They lose the team at once and the team gets a new key. They never shared an SSH key here, so if you gave them a way into a server some other way, take that away on the server.", confirmLabel: m.pending ? "Turn away" : "Remove", danger: true }))) return;
    await dropMember(m);
  }
  async function dropMember(m: { id: string; name: string }) {
    try {
      const keyProblem = await api.teamRemoveMember(team.id, m.id);
      if (keyProblem) toast({ kind: "error", title: `${m.name} was removed, but the team key was not changed`, body: keyProblem });
    } catch (e) {
      toast({ kind: "error", title: "Couldn't remove them", body: why(e) });
    }
    await sync();
  }
  async function leave(localOnly: boolean) {
    if (!(await confirm({ title: localOnly ? "Forget this team on this computer?" : `Leave ${view?.name ?? team.name}?`, body: localOnly ? "The team server is not told. Your keys for the team are deleted here; servers and snippets you added stay." : "Your keys for the team are deleted here. Servers and snippets you added stay.", confirmLabel: localOnly ? "Forget" : "Leave", danger: true }))) return;
    try { await api.teamLeave(team.id, localOnly); onGone(); } catch (e) { toast({ kind: "error", title: "Couldn't leave the team", body: why(e) }); }
  }

  async function forget(f: { id: string; name: string }) {
    if (!(await confirm({ title: `Stop listing ${f.name}?`, body: "Orbital forgets their SSH keys, so it can no longer find them on your servers for you. Do this once their access is gone.", confirmLabel: "Stop listing" }))) return;
    await act(() => api.teamForgetMember(team.id, f.id), "Couldn't do that");
  }

  const me = view?.members.find((m) => m.me);
  const manage = view ? view.myRole : "viewer";
  const { review, shared } = splitItems(view?.items ?? []);
  const canShare = !!view && !view.pending && view.myRole !== "viewer";
  return (
    <div className="domains-main scroll">
      <div className="team">
        <header className="team-head">
          <div>
            <h2 data-no-i18n>{view?.name ?? team.name}</h2>
            <p className="faint"><span className="mono">{team.server}</span>{view && !view.pending && <> · {ROLE_LABEL[view.myRole]}</>}</p>
          </div>
          <button className="btn" onClick={() => void sync()} disabled={loading}><RefreshCw size={13} /> Refresh</button>
        </header>
        {error && (
          <div className="notice bad-text team-notice">
            {error}
            <div style={{ marginTop: 8 }}><button className="btn" onClick={() => leave(true)}>Forget this team on this computer</button></div>
          </div>
        )}
        {view?.warnings.map((w, i) => (
          <div key={i} className="notice team-notice team-warning"><AlertTriangle size={14} /> <span>{w}</span></div>
        ))}
        {view?.pending && (
          <section className="team-waiting">
            <KeyRound size={22} />
            <h3>Waiting for an admin to let you in</h3>
            <p>Tell the person who invited you this code, in person, on a call or in a chat you trust. They approve you only if they see the same code.</p>
            <Code value={view.myFingerprint} big />
          </section>
        )}
        {view && !view.pending && (
          <>
            {review.length > 0 && (
              <section>
                <h3>To review <span className="badge amber">{review.length}</span></h3>
                <p className="faint team-hint">From your team. Nothing changes on this computer until you say so.</p>
                <ul className="team-list">{review.map((i) => (
                  <ItemRow key={i.id} item={i}>
                    {i.status === "new" && <button className="btn primary" onClick={() => accept(i)}>Add</button>}
                    {i.status === "changed" && <button className="btn primary" onClick={() => accept(i)}>Update mine</button>}
                    {i.status === "removed" && <button className="btn" onClick={() => accept(i)} title="Keep your copy and stop following the team's">Keep my copy</button>}
                  </ItemRow>
                ))}</ul>
              </section>
            )}
            {view.myRole !== "viewer" && me && (
              <section>
                <h3>Your access</h3>
                <ul className="team-list"><li className="team-row">
                  <KeyRound size={15} className="team-row-icon" />
                  <div className="team-row-main">
                    {me.sshKey ? <>
                      <div className="team-row-title">Teammates can give you access to their servers</div>
                      <div className="team-row-detail mono" data-no-i18n>{me.sshKey.fingerprint}</div>
                      {!me.sshKey.onThisComputer && <div className="team-row-problem">This key isn't in ~/.ssh on this computer. If you no longer have it, choose another.</div>}
                    </> : <>
                      <div className="team-row-title">Choose your SSH key</div>
                      <div className="team-row-detail">A teammate can then let you into a server in one click, without sending you a password.</div>
                    </>}
                  </div>
                  <div className="team-row-actions"><button className={`btn ${me.sshKey ? "" : "primary"}`} onClick={() => setDialog("key")}>{me.sshKey ? "Change" : "Choose a key"}</button></div>
                </li></ul>
              </section>
            )}
            <section>
              <div className="team-section-head">
                <h3>Shared</h3>
                {canShare && <button className="btn" onClick={() => setDialog("share")}><Plus size={13} /> Share something</button>}
              </div>
              {shared.length === 0 && <p className="faint team-hint">{review.length ? "Nothing you have added yet." : "Nothing is shared with this team yet."}</p>}
              <ul className="team-list">{shared.map((i) => (
                <ItemRow key={i.id} item={i}>
                  {i.status === "edited" && canShare && <button className="btn primary" onClick={() => act(() => api.teamShare(team.id, i.kind, i.localId!), "Couldn't send your changes")}>Send my changes</button>}
                  {i.status === "edited" && <button className="btn" onClick={() => accept(i)} title="Replace your edits with the team's version">Undo mine</button>}
                  {canShare && <button className="btn" onClick={() => unshare(i)}>Stop sharing</button>}
                </ItemRow>
              ))}</ul>
            </section>
            <section>
              <div className="team-section-head">
                <h3>People</h3>
                {canManage(manage) && <button className="btn" onClick={() => setDialog("invite")}><UserPlus size={13} /> Invite</button>}
              </div>
              <ul className="team-list">{view.members.map((m) => (
                <li key={m.id} className="team-row">
                  <div className="team-row-main">
                    <div className="team-row-title"><span data-no-i18n>{m.name}</span>{m.me && <span className="faint">you</span>}
                      {m.pending ? <span className="badge warn">waiting</span> : m.verified ? <span className="badge ok"><ShieldCheck size={11} /> verified</span> : <span className="badge">not verified here</span>}
                    </div>
                    <div className="team-row-detail mono">{m.fingerprint}</div>
                    {!m.pending && !m.me && !m.sshKey && canManage(manage) && <div className="team-row-detail faint">Hasn't chosen an SSH key yet, so they can't be given access to servers.</div>}
                  </div>
                  <div className="team-row-actions">
                    {m.pending && canManage(manage, m.role) && <button className="btn primary" onClick={() => setDialog({ check: m })}>Review</button>}
                    {!m.pending && !m.verified && <button className="btn" onClick={() => setDialog({ check: m })}>Verify</button>}
                    {!m.pending && !m.me && m.verified && m.sshKey && canManage(manage) && <button className="btn" onClick={() => setDialog({ access: { mode: "manage", member: m } })}><Server size={13} /> Server access</button>}
                    {!m.pending && !m.me && canManage(manage, m.role)
                      ? <select className="input team-role" aria-label={`Role of ${m.name}`} value={m.role} onChange={(e) => { const role = e.target.value as TeamRole; void act(() => api.teamSetRole(team.id, m.id, role), "Couldn't change the role"); }}>
                          {rolesFor(manage).map((r) => <option key={r} value={r}>{ROLE_LABEL[r]}</option>)}
                        </select>
                      : !m.pending && <span className="faint team-role-text">{ROLE_LABEL[m.role]}</span>}
                    {!m.me && canManage(manage, m.role) && <button className="btn" onClick={() => removeMember(m)}>{m.pending ? "Turn away" : "Remove"}</button>}
                  </div>
                </li>
              ))}</ul>
            </section>
            {view.former.length > 0 && canManage(manage) && (
              <section>
                <h3>No longer in the team</h3>
                <p className="faint team-hint">They shared an SSH key while they were here. Check that it isn't still on any of your servers.</p>
                <ul className="team-list">{view.former.map((f) => (
                  <li key={f.id} className="team-row">
                    <div className="team-row-main"><div className="team-row-title"><span data-no-i18n>{f.name}</span></div></div>
                    <div className="team-row-actions">
                      <button className="btn" onClick={() => setDialog({ access: { mode: "former", member: f } })}>Check my servers</button>
                      <button className="btn" onClick={() => forget(f)}>Stop listing</button>
                    </div>
                  </li>
                ))}</ul>
              </section>
            )}
            {canManage(manage) && <Invites teamId={team.id} refreshKey={dialog === null} />}
          </>
        )}
        {view && <div className="team-foot"><button className="btn" onClick={() => leave(false)}><LogOut size={13} /> Leave team</button></div>}
      </div>
      {dialog === "invite" && view && <InviteDialog teamId={team.id} role={view.myRole} onClose={() => setDialog(null)} />}
      {dialog === "share" && view && <ShareDialog teamId={team.id} items={view.items} onClose={() => setDialog(null)} onDone={() => { setDialog(null); void sync(); }} />}
      {dialog === "key" && view && <MyKeyDialog teamId={team.id} current={me?.sshKey ?? null} onClose={() => setDialog(null)} onDone={() => { setDialog(null); void sync(); }} />}
      {dialog && typeof dialog === "object" && "access" in dialog && view && <AccessDialog teamId={team.id} subject={dialog.access} items={view.items} onRemove={() => dropMember(dialog.access.member)} onClose={() => { setDialog(null); void sync(); }} />}
      {dialog && typeof dialog === "object" && "check" in dialog && <CheckDialog member={dialog.check} onClose={() => setDialog(null)} onConfirm={async () => {
        const m = dialog.check;
        setDialog(null);
        await act(() => (m.pending ? api.teamApprove : api.teamVerify)(team.id, m.id, m.fingerprint), m.pending ? "Couldn't let them in" : "Couldn't save that", m.pending ? `${m.name} is in the team` : `${m.name} is verified on this computer`);
      }} />}
    </div>
  );
}

function ItemRow({ item, children }: { item: TeamItem; children: React.ReactNode }) {
  return (
    <li className="team-row">
      {item.kind === "server" ? <Server size={15} className="team-row-icon" /> : <TerminalSquare size={15} className="team-row-icon" />}
      <div className="team-row-main">
        <div className="team-row-title"><span data-no-i18n>{item.name}</span>
          {item.sudo && <span className="badge warn">runs as root</span>}
          {item.status === "edited" && <span className="badge amber">edited here</span>}
          {item.status === "removed" && <span className="badge">no longer shared</span>}
          {item.by && item.status !== "same" && item.status !== "edited" && <span className="faint">from <span data-no-i18n>{item.by}</span></span>}
        </div>
        {item.localDetail != null && <div className="team-diff"><span className="faint">{item.status === "edited" ? "team" : "now"}</span><pre className="mono" data-no-i18n>{item.status === "edited" ? item.detail : item.localDetail}</pre></div>}
        {item.localDetail != null
          ? <div className="team-diff"><span className="faint">{item.status === "edited" ? "yours" : "new"}</span><pre className="mono" data-no-i18n>{item.status === "edited" ? item.localDetail : item.detail}</pre></div>
          : <pre className="team-row-detail mono" data-no-i18n>{item.detail}</pre>}
      </div>
      <div className="team-row-actions">{children}</div>
    </li>
  );
}

function Code({ value, big }: { value: string; big?: boolean }) {
  return <div className={`team-code mono ${big ? "big" : ""}`} data-no-i18n>{value}</div>;
}

function CheckDialog({ member, onClose, onConfirm }: { member: TeamMember; onClose: () => void; onConfirm: () => void }) {
  return (
    <Modal title={member.pending ? `Let ${member.name} in?` : `Verify ${member.name}`} subtitle={`Ask ${member.name} to read you the code their Orbital shows. Use a call, a chat you trust, or ask in person.`} onClose={onClose}
      footer={<><button className="btn" onClick={onClose}>Cancel</button><button className="btn primary" onClick={onConfirm}><Check size={13} /> {member.pending ? "The codes match, let them in" : "The codes match"}</button></>}>
      <Code value={member.fingerprint} big />
      <p className="faint" style={{ marginTop: 12 }}>If the code is different, or you can't check it, cancel. A different code can mean someone is pretending to be them.</p>
    </Modal>
  );
}

function InviteDialog({ teamId, role, onClose }: { teamId: string; role: TeamRole; onClose: () => void }) {
  const toast = useStore((x) => x.toast);
  const [as, setAs] = useState<TeamRole>("member");
  const [label, setLabel] = useState("");
  const [link, setLink] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  async function make() {
    setBusy(true);
    setError(null);
    try { setLink(await api.teamInvite(teamId, as, label)); } catch (e) { setError(why(e)); }
    setBusy(false);
  }
  async function copy() {
    try { await navigator.clipboard.writeText(link!); toast({ kind: "success", title: "Link copied" }); } catch { toast({ kind: "error", title: "Couldn't copy it", body: "Select the link and copy it yourself." }); }
  }
  return (
    <Modal title="Invite someone" subtitle={link ? "Send this to them yourself. It works once, for 7 days, and won't be shown again." : "Each person gets their own link."} onClose={onClose} keepOnOutsideClick
      footer={link
        ? <><button className="btn" onClick={onClose}>Done</button><button className="btn primary" onClick={copy}><Copy size={13} /> Copy link</button></>
        : <><button className="btn" onClick={onClose}>Cancel</button><button className="btn primary" disabled={busy} onClick={make}>{busy ? "Creating…" : "Create link"}</button></>}>
      {link ? <div className="team-link mono" data-no-i18n>{link}</div> : (
        <div className="form">
          <label className="field"><span>Who is it for? (only admins see this)</span><input className="input" value={label} onChange={(e) => setLabel(e.target.value)} /></label>
          <label className="field"><span>Role</span>
            <select className="input" value={as} onChange={(e) => setAs(e.target.value as TeamRole)}>
              {rolesFor(role).map((r) => <option key={r} value={r}>{ROLE_LABEL[r]}</option>)}
            </select>
            <small className="hint">Viewers see what is shared. Members can also share. Admins can also invite and remove people.</small>
          </label>
          {error && <div className="notice bad-text" style={{ margin: 0 }}>{error}</div>}
        </div>
      )}
    </Modal>
  );
}

function Invites({ teamId, refreshKey }: { teamId: string; refreshKey: boolean }) {
  const toast = useStore((x) => x.toast);
  const [rows, setRows] = useState<TeamInviteRow[]>([]);
  const load = useCallback(() => api.teamInvites(teamId).then(setRows).catch(() => setRows([])), [teamId]);
  useEffect(() => { if (refreshKey) void load(); }, [load, refreshKey]);
  const open = rows.filter((r) => !r.used && r.expiresAt * 1000 > Date.now());
  if (!open.length) return null;
  return (
    <section>
      <h3>Invites not used yet</h3>
      <ul className="team-list">{open.map((r) => (
        <li key={r.id} className="team-row">
          <Link2 size={15} className="team-row-icon" />
          <div className="team-row-main">
            <div className="team-row-title"><span data-no-i18n>{r.label || r.id}</span><span className="faint">{ROLE_LABEL[r.role]}</span></div>
            <div className="team-row-detail faint">expires {new Date(r.expiresAt * 1000).toLocaleDateString()}</div>
          </div>
          <div className="team-row-actions"><button className="btn" onClick={async () => { try { await api.teamRevokeInvite(teamId, r.id); } catch (e) { toast({ kind: "error", title: "Couldn't withdraw it", body: why(e) }); } void load(); }}>Withdraw</button></div>
        </li>
      ))}</ul>
    </section>
  );
}

function ShareDialog({ teamId, items, onClose, onDone }: { teamId: string; items: TeamItem[]; onClose: () => void; onDone: () => void }) {
  const toast = useStore((x) => x.toast);
  const profiles = useStore((x) => x.profiles);
  const [snippets, setSnippets] = useState<Snippet[]>([]);
  useEffect(() => { api.snippets().then(setSnippets).catch(() => {}); }, []);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [busy, setBusy] = useState(false);
  const options = shareable(profiles, snippets, items);
  const toggle = (k: string) => setPicked((s) => { const n = new Set(s); if (!n.delete(k)) n.add(k); return n; });
  async function share() {
    setBusy(true);
    const failed: string[] = [];
    for (const o of options.filter((o) => picked.has(o.key))) {
      try { await api.teamShare(teamId, o.kind, o.id); } catch (e) { failed.push(`${o.name}: ${why(e)}`); }
    }
    if (failed.length) toast({ kind: "error", title: "Not everything was shared", body: failed.join("; ") });
    onDone();
  }
  return (
    <Modal title="Share with the team" subtitle="For a server: its name, address, port and user name. For a snippet: its name, description and command. Never passwords or keys." onClose={onClose}
      footer={<><button className="btn" onClick={onClose}>Cancel</button><button className="btn primary" disabled={!picked.size || busy} onClick={share}>{busy ? "Sharing…" : "Share"}</button></>}>
      {options.length === 0 && <p className="faint">Everything you have saved is already shared with this team.</p>}
      <ul className="team-pick">{options.map((o) => (
        <li key={o.key}><label>
          <input type="checkbox" checked={picked.has(o.key)} onChange={() => toggle(o.key)} />
          {o.kind === "server" ? <Server size={14} /> : <TerminalSquare size={14} />}
          <span data-no-i18n>{o.name}</span><span className="faint mono" data-no-i18n>{o.detail}</span>
        </label></li>
      ))}</ul>
    </Modal>
  );
}
