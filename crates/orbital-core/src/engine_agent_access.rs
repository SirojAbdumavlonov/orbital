//! The local door for AI agents: an MCP server on 127.0.0.1, per-server access
//! levels, and the approvals a change waits for. A child of `engine`, so it uses
//! the same audit plumbing. Protocol and tool definitions are in `agent_access.rs`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex as StdMutex, RwLock as StdRwLock};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use serde::Serialize;
use serde_json::{json, Value};
use tokio::sync::oneshot;

use super::{Engine, SessionInfo};
use crate::agent_access::{self as aa, Incoming, Level};
use crate::audit::{self, Category, NewEvent, Outcome};
use crate::docker::ContainerAction;
use crate::error::{Error, Result};
use crate::secrets::SecretStore;
use crate::services::ServiceAction;
use crate::shell::quote;

const TOKEN_KEY: &str = "agent-access:token";
const ENABLED_KEY: &str = "agent_access.enabled";
const LEVELS_KEY: &str = "agent_access.levels";
/// How long a proposed change waits for an answer.
const ANSWER_WITHIN: Duration = Duration::from_secs(120);
/// How many changes may wait at once, so an agent can't bury the user in windows.
const MAX_WAITING: usize = 5;
/// How long an agent waits for an approved update before it is told to look again.
const ANSWER_UPDATE_WITHIN: Duration = Duration::from_secs(45);
const MAX_OUTPUT: usize = 30_000;

fn default_port() -> u16 {
    // A dev build runs beside the installed app.
    if cfg!(debug_assertions) {
        47392
    } else {
        47391
    }
}

/// A change an agent proposed, as the approval window shows it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentRequest {
    pub id: String,
    pub agent: String,
    pub server: String,
    /// restartService, reloadService, restartContainer, editConfig, updateApp or runCommand.
    pub kind: String,
    /// The unit, container or file.
    pub target: String,
    pub reason: String,
    pub command: Option<String>,
    pub sudo: bool,
    pub old_text: Option<String>,
    pub new_text: Option<String>,
    /// For an update: the data folders copied first, and those that aren't.
    pub copied: Vec<String>,
    pub not_copied: Vec<String>,
    /// Unix milliseconds after which it counts as refused.
    pub expires_at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentAccessState {
    pub enabled: bool,
    pub running: bool,
    pub error: Option<String>,
    pub port: u16,
    /// Only while turned on: the UI puts it in the commands the user copies.
    pub token: Option<String>,
    pub levels: HashMap<String, Level>,
}

type Listener = Arc<dyn Fn(Vec<AgentRequest>) + Send + Sync>;

#[derive(Default)]
pub(super) struct Runtime {
    server: StdMutex<Option<(tokio::task::JoinHandle<()>, u16)>>,
    error: StdMutex<Option<String>>,
    waiting: StdMutex<HashMap<String, (AgentRequest, oneshot::Sender<bool>)>>,
    listener: StdRwLock<Option<Listener>>,
    /// Tests listen on a free port.
    port: StdMutex<Option<u16>>,
}

/// Takes a request off the list however its wait ends, including the agent hanging up.
struct Waiting<'a> {
    engine: &'a Engine,
    id: String,
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.engine.agent_access.waiting.lock().unwrap().remove(&self.id);
        self.engine.agent_requests_changed();
    }
}

#[derive(Clone)]
struct Door {
    engine: Arc<Engine>,
    token: Arc<str>,
    port: u16,
}

fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

async fn handle(State(door): State<Door>, Path(client): Path<String>, headers: HeaderMap, body: Bytes) -> Response {
    let get = |k: header::HeaderName| headers.get(k).and_then(|v| v.to_str().ok()).unwrap_or_default();
    // A web page can reach localhost too: it always sends Origin, and a rebound name shows in Host.
    let host = get(header::HOST);
    if headers.contains_key(header::ORIGIN) || (host != format!("127.0.0.1:{}", door.port) && host != format!("localhost:{}", door.port)) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let given = get(header::AUTHORIZATION).strip_prefix("Bearer ").unwrap_or_default();
    if !same(given.as_bytes(), door.token.as_bytes()) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Ok(msg) = serde_json::from_slice::<Value>(&body) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    match aa::incoming(&msg) {
        Incoming::Nothing => StatusCode::ACCEPTED.into_response(),
        Incoming::Reply(v) => axum::Json(v).into_response(),
        Incoming::Call { id, name, args } => {
            let r = door.engine.agent_call(aa::client_name(&client), &name, &args).await;
            axum::Json(aa::tool_result(id, r.map_err(|e| e.to_string()))).into_response()
        }
    }
}

fn text_arg<'a>(args: &'a Value, key: &str) -> Result<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| Error::InvalidInput(format!("{key} is required")))
}

fn lines_arg(args: &Value) -> u32 {
    args.get("lines").and_then(Value::as_u64).unwrap_or(100).clamp(1, 500) as u32
}

fn hours_arg(args: &Value, most: u32) -> u32 {
    args.get("hours").and_then(Value::as_u64).unwrap_or(24).clamp(1, most.into()) as u32
}

/// What goes back to the agent: likely secrets hidden, the newest part if it's long.
fn for_agent(text: &str) -> String {
    let (clean, _) = crate::explain::clean(text);
    if clean.len() <= MAX_OUTPUT {
        return clean;
    }
    let mut from = clean.len() - MAX_OUTPUT;
    while !clean.is_char_boundary(from) {
        from += 1;
    }
    format!("[earlier output left out]\n{}", &clean[from..])
}

/// Data folders an update can't or shouldn't copy, as the update window starts out.
fn left_out(look: &crate::safeupdate::Look) -> Vec<String> {
    look.data
        .iter()
        .filter(|d| d.problem.is_some() || !d.shared_with.is_empty())
        .map(|d| d.path.clone())
        .collect()
}

fn pretty<T: Serialize>(v: &T) -> String {
    for_agent(&serde_json::to_string_pretty(v).unwrap_or_default())
}

impl Engine {
    fn agent_enabled(&self) -> bool {
        matches!(self.db.get_setting(ENABLED_KEY), Ok(Some(v)) if v == "1")
    }

    fn agent_levels(&self) -> HashMap<String, Level> {
        self.db
            .get_setting(LEVELS_KEY)
            .ok()
            .flatten()
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default()
    }

    fn record_agent(&self, action: &str, target: &str, outcome: Outcome, details: Option<Value>) {
        self.record(
            None,
            NewEvent {
                category: Some(Category::Agent),
                action: action.into(),
                target: Some(target.into()),
                outcome: Some(outcome),
                details,
                ..Default::default()
            },
        );
    }

    pub fn agent_access_state(&self) -> AgentAccessState {
        let enabled = self.agent_enabled();
        let server = self.agent_access.server.lock().unwrap();
        AgentAccessState {
            enabled,
            running: server.is_some(),
            error: self.agent_access.error.lock().unwrap().clone(),
            port: server.as_ref().map(|s| s.1).unwrap_or_else(default_port),
            token: if enabled {
                self.secrets.get(TOKEN_KEY).ok().flatten().map(|t| t.to_string())
            } else {
                None
            },
            levels: self.agent_levels(),
        }
    }

    /// For tests: listen on this port (0 = any free one).
    pub fn set_agent_access_port(&self, port: u16) {
        *self.agent_access.port.lock().unwrap() = Some(port);
    }

    /// Turns the door on or off. Off closes it and forgets the token, so turning
    /// it on again cuts off every agent that was set up before.
    pub async fn set_agent_access(self: &Arc<Self>, enabled: bool) -> Result<AgentAccessState> {
        if enabled {
            if self.secrets.get(TOKEN_KEY)?.is_none() {
                let token = format!("orb_{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
                self.secrets.set(TOKEN_KEY, &token)?;
            }
            self.db.set_setting(ENABLED_KEY, "1")?;
            self.start_agent_access().await;
            self.record_agent("agent.enable", "AI agent access", Outcome::Success, None);
        } else {
            self.db.set_setting(ENABLED_KEY, "0")?;
            if let Some((task, _)) = self.agent_access.server.lock().unwrap().take() {
                task.abort();
            }
            for (_, (_, answer)) in self.agent_access.waiting.lock().unwrap().drain() {
                let _ = answer.send(false);
            }
            self.agent_requests_changed();
            *self.agent_access.error.lock().unwrap() = None;
            self.secrets.delete(TOKEN_KEY)?;
            self.record_agent("agent.disable", "AI agent access", Outcome::Success, None);
        }
        Ok(self.agent_access_state())
    }

    /// Opens the door if the user left it on. Called once when the app starts.
    pub async fn start_agent_access(self: &Arc<Self>) {
        if !self.agent_enabled() || self.agent_access.server.lock().unwrap().is_some() {
            return;
        }
        let token = match self.secrets.get(TOKEN_KEY) {
            Ok(Some(t)) if !t.is_empty() => t,
            _ => {
                *self.agent_access.error.lock().unwrap() =
                    Some("the access token is missing; turn AI agent access off and on again".into());
                return;
            }
        };
        let port = self.agent_access.port.lock().unwrap().unwrap_or_else(default_port);
        let bound = async {
            let l = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
            let port = l.local_addr()?.port();
            Ok::<_, std::io::Error>((l, port))
        };
        match bound.await {
            Ok((listener, port)) => {
                let door = Door {
                    engine: self.clone(),
                    token: token.as_str().into(),
                    port,
                };
                let app = axum::Router::new()
                    .route("/mcp/{client}", post(handle))
                    .layer(DefaultBodyLimit::max(1024 * 1024))
                    .with_state(door);
                let task = tokio::spawn(async move {
                    if let Err(e) = axum::serve(listener, app).await {
                        tracing::error!("AI agent access stopped: {e}");
                    }
                });
                *self.agent_access.server.lock().unwrap() = Some((task, port));
                *self.agent_access.error.lock().unwrap() = None;
            }
            Err(e) => {
                *self.agent_access.error.lock().unwrap() = Some(format!("port {port} on this computer can't be used: {e}"));
            }
        }
    }

    pub fn set_agent_level(&self, profile_id: &str, level: Level) -> Result<AgentAccessState> {
        let profiles = self.list_profiles()?;
        let p = profiles
            .iter()
            .find(|p| p.id == profile_id)
            .ok_or_else(|| Error::InvalidInput("that server isn't saved any more".into()))?;
        let mut levels = self.agent_levels();
        levels.retain(|id, _| profiles.iter().any(|p| &p.id == id));
        if level == Level::Off {
            levels.remove(profile_id);
        } else {
            levels.insert(profile_id.to_string(), level);
        }
        self.db
            .set_setting(LEVELS_KEY, &serde_json::to_string(&levels).unwrap_or_default())?;
        self.record_agent("agent.level", &p.name, Outcome::Success, Some(json!({ "level": level })));
        Ok(self.agent_access_state())
    }

    /// Called with everything that waits for an answer, each time that changes.
    pub fn set_agent_request_listener(&self, f: impl Fn(Vec<AgentRequest>) + Send + Sync + 'static) {
        *self.agent_access.listener.write().unwrap() = Some(Arc::new(f));
    }

    pub fn agent_requests(&self) -> Vec<AgentRequest> {
        let mut all: Vec<AgentRequest> = self.agent_access.waiting.lock().unwrap().values().map(|w| w.0.clone()).collect();
        all.sort_by_key(|r| r.expires_at);
        all
    }

    fn agent_requests_changed(&self) {
        let listener = self.agent_access.listener.read().unwrap().clone();
        if let Some(f) = listener {
            f(self.agent_requests());
        }
    }

    /// The user's answer. False if the request is no longer waiting.
    pub fn answer_agent_request(&self, id: &str, approve: bool) -> bool {
        let taken = self.agent_access.waiting.lock().unwrap().remove(id);
        let found = match taken {
            Some((_, answer)) => answer.send(approve).is_ok(),
            None => false,
        };
        self.agent_requests_changed();
        found
    }

    async fn ask_user(&self, mut req: AgentRequest) -> Result<()> {
        if aa::misleading(&req.reason)
            || aa::misleading(&req.target)
            || [&req.command, &req.old_text, &req.new_text]
                .into_iter()
                .flatten()
                .any(|t| aa::misleading(t))
        {
            return Err(Error::InvalidInput(
                "the request contains control or invisible characters, so it can't be shown to the user as it would run".into(),
            ));
        }
        req.id = uuid::Uuid::new_v4().to_string();
        req.expires_at = chrono::Utc::now().timestamp_millis() + ANSWER_WITHIN.as_millis() as i64;
        let (tx, rx) = oneshot::channel();
        {
            let mut waiting = self.agent_access.waiting.lock().unwrap();
            if waiting.len() >= MAX_WAITING {
                return Err(Error::InvalidInput(
                    "too many changes are already waiting for the user; wait for their answers first".into(),
                ));
            }
            waiting.insert(req.id.clone(), (req.clone(), tx));
        }
        let _guard = Waiting {
            engine: self,
            id: req.id.clone(),
        };
        self.agent_requests_changed();
        match tokio::time::timeout(ANSWER_WITHIN, rx).await {
            Ok(Ok(true)) => {
                self.record_agent(
                    "agent.approved",
                    &req.target,
                    Outcome::Success,
                    Some(json!({ "server": req.server, "kind": req.kind })),
                );
                Ok(())
            }
            Ok(_) => {
                self.record_agent(
                    "agent.refused",
                    &req.target,
                    Outcome::Denied,
                    Some(json!({ "server": req.server, "kind": req.kind })),
                );
                Err(Error::InvalidInput(
                    "The user refused this change in Orbital. Nothing was done.".into(),
                ))
            }
            Err(_) => {
                self.record_agent(
                    "agent.unanswered",
                    &req.target,
                    Outcome::Denied,
                    Some(json!({ "server": req.server, "kind": req.kind })),
                );
                Err(Error::InvalidInput("The user didn't answer within 2 minutes. Nothing was done. Tell them a change is waiting for their approval in Orbital before you try again.".into()))
            }
        }
    }

    /// The open session for a server the agent named, if its level allows `need`.
    async fn agent_session(&self, name: &str, need: Level) -> Result<SessionInfo> {
        if !self.agent_enabled() {
            return Err(Error::InvalidInput("AI agent access is turned off in Orbital".into()));
        }
        let levels = self.agent_levels();
        let profiles = self.list_profiles()?;
        let mut named = profiles
            .iter()
            .filter(|p| p.name == name && levels.get(&p.id).copied().unwrap_or_default() != Level::Off);
        let (p, more) = (named.next(), named.next());
        let Some(p) = p else {
            return Err(Error::InvalidInput(format!(
                "there is no server called {name} that the user opened up to agents; list_servers shows the ones there are"
            )));
        };
        if more.is_some() {
            return Err(Error::InvalidInput(format!(
                "more than one server is called {name}; ask the user to give them different names in Orbital"
            )));
        }
        if levels.get(&p.id).copied().unwrap_or_default() < need {
            return Err(Error::InvalidInput(format!(
                "on {name} the user only lets agents look. They can allow proposed changes in Orbital: Settings, AI agents"
            )));
        }
        let open: Vec<SessionInfo> = self.infos.read().await.values().filter(|i| i.profile_id == p.id).cloned().collect();
        for info in open {
            if self.session(&info.id).await.is_ok() {
                return Ok(info);
            }
        }
        Err(Error::InvalidInput(format!(
            "{name} isn't connected. Ask the user to open it in Orbital first"
        )))
    }

    async fn agent_servers(&self) -> Result<String> {
        let levels = self.agent_levels();
        let connected: Vec<String> = self.infos.read().await.values().map(|i| i.profile_id.clone()).collect();
        let list: Vec<Value> = self
            .list_profiles()?
            .into_iter()
            .filter_map(|p| {
                let level = levels.get(&p.id).copied().unwrap_or_default();
                (level != Level::Off).then(|| {
                    json!({
                        "server": p.name,
                        "connected": connected.contains(&p.id),
                        "access": if level == Level::Propose { "look, and propose changes" } else { "look only" },
                    })
                })
            })
            .collect();
        if list.is_empty() {
            return Ok("The user hasn't opened any server up to agents yet. They can do it in Orbital: Settings, AI agents.".into());
        }
        Ok(pretty(&list))
    }

    /// The file's real path on the server, checked again there: a link must not lead outside.
    async fn agent_config_path(&self, sid: &str, path: &str) -> Result<String> {
        aa::check_config_path(path)?;
        let (out, _) = self
            .session(sid)
            .await?
            .exec_inspect(&format!("readlink -f -- {}", quote(path)))
            .await?;
        let real = out.stdout.trim().to_string();
        if !out.ok() || real.is_empty() {
            return Err(Error::InvalidInput(format!("{path} doesn't exist on the server")));
        }
        aa::check_config_path(&real)?;
        Ok(real)
    }

    pub(crate) async fn agent_call(self: &Arc<Self>, agent: &'static str, tool: &str, args: &Value) -> Result<String> {
        let me = self.clone();
        let (tool, args) = (tool.to_string(), args.clone());
        audit::ACTOR
            .scope(
                format!("{agent} (AI agent)"),
                async move { me.agent_tool(agent, &tool, &args).await },
            )
            .await
    }

    async fn agent_tool(self: &Arc<Self>, agent: &'static str, tool: &str, args: &Value) -> Result<String> {
        if tool == "list_servers" {
            if !self.agent_enabled() {
                return Err(Error::InvalidInput("AI agent access is turned off in Orbital".into()));
            }
            return self.agent_servers().await;
        }
        let need = aa::needs(tool).ok_or_else(|| Error::InvalidInput(format!("there is no tool called {tool}")))?;
        let server = text_arg(args, "server")?.to_string();
        let info = self.agent_session(&server, need).await?;
        let sid = info.id.clone();
        if need == Level::Look {
            let r = self.agent_look(&sid, tool, args).await;
            let target = ["unit", "container", "path", "domain"]
                .iter()
                .find_map(|k| args.get(k).and_then(Value::as_str))
                .unwrap_or(&server);
            self.record_agent(
                &format!("agent.{tool}"),
                &crate::explain::clean(target).0,
                if r.is_ok() { Outcome::Success } else { Outcome::Failure },
                Some(json!({ "server": server })),
            );
            return r;
        }

        let reason = text_arg(args, "reason")?.to_string();
        let mut req = AgentRequest {
            id: String::new(),
            agent: agent.into(),
            server: server.clone(),
            kind: String::new(),
            target: String::new(),
            reason,
            command: None,
            sudo: false,
            old_text: None,
            new_text: None,
            copied: Vec::new(),
            not_copied: Vec::new(),
            expires_at: 0,
        };
        // Everything that can be refused without bothering the user is refused first.
        let mut edit = None;
        let mut update = None;
        match tool {
            "restart_service" => {
                req.target = crate::shell::validate_unit(text_arg(args, "unit")?)?.to_string();
                req.kind = match args.get("action").and_then(Value::as_str).unwrap_or("restart") {
                    "restart" => "restartService".into(),
                    "reload" => "reloadService".into(),
                    _ => return Err(Error::InvalidInput("action is restart or reload".into())),
                };
            }
            "restart_container" => {
                req.target = text_arg(args, "container")?.to_string();
                req.kind = "restartContainer".into();
            }
            "edit_config" => {
                let real = self.agent_config_path(&sid, text_arg(args, "path")?).await?;
                let file = self.read_file(&sid, &real).await?;
                let old = text_arg(args, "old_text")?.to_string();
                let new = args
                    .get("new_text")
                    .and_then(Value::as_str)
                    .ok_or_else(|| Error::InvalidInput("new_text is required".into()))?
                    .to_string();
                let after = aa::replace_once(&file.content, &old, &new)?;
                req.kind = "editConfig".into();
                req.target = real;
                req.old_text = Some(old);
                req.new_text = Some(new);
                edit = Some((file.content, after));
            }
            "update_app" => {
                let (project, service) = (text_arg(args, "project")?.to_string(), text_arg(args, "service")?.to_string());
                let look = self.safe_update_look(&sid, &project, &service).await?;
                if let Some(why) = &look.blocked {
                    return Err(Error::InvalidInput(format!("this app can't be updated here: {why}")));
                }
                let skip = left_out(&look);
                req.kind = "updateApp".into();
                req.target = format!("{project}/{service}");
                (req.not_copied, req.copied) = look
                    .data
                    .iter()
                    .map(|d| d.label.clone())
                    .zip(look.data.iter().map(|d| skip.contains(&d.path)))
                    .fold((vec![], vec![]), |(mut no, mut yes), (label, out)| {
                        if out {
                            no.push(label)
                        } else {
                            yes.push(label)
                        }
                        (no, yes)
                    });
                update = Some((project, service));
            }
            "run_command" => {
                req.kind = "runCommand".into();
                req.command = Some(text_arg(args, "command")?.to_string());
                req.sudo = args.get("sudo").and_then(Value::as_bool).unwrap_or(false);
                req.target = server.clone();
            }
            _ => unreachable!("every Propose tool is handled"),
        }

        self.ask_user(req.clone()).await?;
        // They may have changed their mind about the server while the window was up.
        let info = self.agent_session(&server, Level::Propose).await?;
        // Once approved it runs to the end, even if the agent hangs up: a save must not stop halfway.
        let me = self.clone();
        let actor = format!("{agent} (AI agent), approved by {}", audit::local_actor());
        let long = update.is_some();
        let mut run = tokio::spawn(audit::ACTOR.scope(actor, async move {
            match update {
                Some((project, service)) => me.agent_update_app(&info.id, &project, &service).await,
                None => me.agent_change(info, req, edit).await,
            }
        }));
        if long {
            // An agent gives up on a call after a few minutes, and an update can take longer.
            match tokio::time::timeout(ANSWER_UPDATE_WITHIN, &mut run).await {
                Ok(r) => r,
                Err(_) => {
                    return Ok(
                        "Approved. The update is still running and goes on by itself. Ask app_updates in a minute how it ended.".into(),
                    )
                }
            }
        } else {
            run.await
        }
        .map_err(|e| Error::InvalidInput(format!("the change stopped unexpectedly: {e}")))?
    }

    async fn agent_look(&self, sid: &str, tool: &str, args: &Value) -> Result<String> {
        match tool {
            "server_status" => {
                let (system, now) = tokio::join!(self.system_info(sid), self.metrics(sid));
                Ok(pretty(&json!({ "system": system.ok(), "now": now? })))
            }
            "list_services" => {
                let filter = args.get("filter").and_then(Value::as_str).unwrap_or_default().to_lowercase();
                let mut all = self.list_services(sid).await?;
                all.retain(|s| {
                    filter.is_empty() || s.unit.to_lowercase().contains(&filter) || s.description.to_lowercase().contains(&filter)
                });
                all.sort_by_key(|s| (s.active != "failed", s.active != "active"));
                let rows: Vec<String> = all
                    .iter()
                    .map(|s| format!("{}  {}/{}  {}", s.unit, s.active, s.sub, s.description))
                    .collect();
                Ok(for_agent(&rows.join("\n")))
            }
            "service_logs" => Ok(for_agent(
                &self.unit_logs(sid, text_arg(args, "unit")?, lines_arg(args), None, None).await?,
            )),
            "list_containers" => Ok(pretty(&self.list_containers(sid).await?)),
            "container_logs" => Ok(for_agent(
                &self
                    .container_logs(sid, text_arg(args, "container")?, lines_arg(args), None, None)
                    .await?,
            )),
            "disk_space" => Ok(pretty(&self.disk_report(sid).await?)),
            "diagnose_website" => Ok(pretty(&self.diagnose_site(sid, text_arg(args, "domain")?).await?)),
            "read_config" => {
                let real = self.agent_config_path(sid, text_arg(args, "path")?).await?;
                Ok(for_agent(&self.read_file(sid, &real).await?.content))
            }
            "search_logs" => {
                let source = match args.get("where").and_then(Value::as_str).unwrap_or("journal") {
                    "journal" => crate::logsearch::LogSource::Journal,
                    "files" => crate::logsearch::LogSource::Files,
                    _ => return Err(Error::InvalidInput("where is journal or files".into())),
                };
                let found = self
                    .search_logs(sid, text_arg(args, "text")?, hours_arg(args, 24 * 14), source)
                    .await?;
                let lines: Vec<String> = found
                    .hits
                    .iter()
                    .map(|h| format!("{}{}{}", h.file, if h.file.is_empty() { "" } else { ": " }, h.line))
                    .collect();
                Ok(for_agent(&format!(
                    "{} lines match; the newest {} are:\n{}",
                    found.total,
                    lines.len(),
                    lines.join("\n")
                )))
            }
            "recent_changes" => {
                let hours = hours_arg(args, crate::timeline::MAX_HOURS);
                let since = (chrono::Utc::now() - chrono::Duration::hours(hours.into())).to_rfc3339();
                let profile = self.session(sid).await?.profile.id.clone();
                let mine = self.audit_query(&crate::audit::AuditFilter {
                    profile_id: Some(profile),
                    since: Some(since),
                    limit: Some(100),
                    hide_routine: true,
                    ..Default::default()
                })?;
                // Never the commands themselves: they may hold more than they show.
                let mine: Vec<Value> = mine
                    .iter()
                    .map(|e| json!({ "at": e.ts, "by": e.actor, "action": e.action, "target": e.target, "outcome": e.outcome }))
                    .collect();
                let mut server = self.server_events(sid, hours).await?;
                server.events.truncate(150);
                Ok(pretty(
                    &json!({ "doneThroughOrbital": mine, "onTheServer": server.events, "serverRecordsIncomplete": server.partial }),
                ))
            }
            "top_processes" => {
                let mut r = self.process_usage(sid).await?;
                r.processes.truncate(25);
                r.by_program.truncate(15);
                r.by_service.truncate(15);
                Ok(pretty(&r))
            }
            "open_ports" => Ok(pretty(&self.listening_ports(sid).await?)),
            "list_certificates" => Ok(pretty(&self.certbot_status(sid).await?)),
            "list_cron_jobs" => Ok(pretty(&self.cron_report(sid).await?)),
            "pending_updates" => Ok(pretty(&self.updates(sid).await?)),
            "folder_sizes" => Ok(pretty(&self.folder_sizes(sid, text_arg(args, "path")?).await?)),
            "container_details" => Ok(pretty(&aa::container_facts(
                &self.inspect_container(sid, text_arg(args, "container")?).await?,
            ))),
            "read_compose" => {
                let project = text_arg(args, "project")?;
                let stack = self.stacks(sid).await?.into_iter().find(|s| s.name == project);
                let files = stack.map(|s| s.files).unwrap_or_default();
                if files.is_empty() {
                    return Err(Error::InvalidInput(format!(
                        "there is no Compose project called {project} with files on this server"
                    )));
                }
                let mut out = String::new();
                for f in files.iter().take(5) {
                    aa::check_compose_path(f)?;
                    let text = match self.read_file(sid, f).await {
                        Ok(c) => c.content,
                        Err(e) => format!("(couldn't be read: {e})"),
                    };
                    out.push_str(&format!("# {f}\n{text}\n"));
                }
                Ok(for_agent(&out))
            }
            "sign_ins" => Ok(pretty(&self.logins(sid).await?)),
            "image_updates" => Ok(pretty(&self.image_updates(sid).await?)),
            "app_updates" => Ok(pretty(&self.safe_updates(sid).await?)),
            "security_audit" => Ok(pretty(&self.security_audit(sid).await?)),
            _ => unreachable!("every Look tool is handled"),
        }
    }

    /// An approved update: download, copy, switch, watch, and back again if it doesn't work.
    async fn agent_update_app(&self, sid: &str, project: &str, service: &str) -> Result<String> {
        let look = self.safe_update_download(sid, project, service).await?;
        if look.next.is_none() {
            return Ok(format!(
                "Approved, but {project}/{service} already runs the newest image. Nothing was changed."
            ));
        }
        let u = self.safe_update(sid, project, service, &left_out(&look)).await?;
        let version = |v: &Option<String>| v.clone().unwrap_or_else(|| "an unnamed version".into());
        match u.stage {
            crate::safeupdate::UpdateStage::Done => Ok(format!(
                "Approved and updated from {} to {}. The new version is healthy.",
                version(&u.meta.from),
                version(&u.meta.to)
            )),
            _ => Err(Error::InvalidInput(for_agent(&format!(
                "Approved, but it didn't work: {}. app_updates says how things stand now.\n{}",
                u.events
                    .iter()
                    .rev()
                    .find(|e| !e.detail.is_empty())
                    .map_or("no reason was recorded", |e| &e.detail),
                u.log
            )))),
        }
    }

    async fn agent_change(&self, info: SessionInfo, req: AgentRequest, edit: Option<(String, String)>) -> Result<String> {
        let sid = &info.id;
        match req.kind.as_str() {
            "restartService" | "reloadService" => {
                let action = if req.kind == "reloadService" {
                    ServiceAction::Reload
                } else {
                    ServiceAction::Restart
                };
                let report = self.service_action(sid, &req.target, action).await?;
                if !report.output.ok() {
                    return Err(Error::InvalidInput(for_agent(&format!(
                        "Approved, but it failed:\n{}\n{}",
                        report.output.stdout, report.output.stderr
                    ))));
                }
                Ok(format!("Approved and done: {} {}", action.verb(), req.target))
            }
            "restartContainer" => {
                self.container_action(sid, &req.target, ContainerAction::Restart).await?;
                Ok(format!("Approved and done: restarted {}", req.target))
            }
            "editConfig" => {
                let (before, after) = edit.expect("an edit carries its file");
                let now = self.read_file(sid, &req.target).await?;
                if now.content != before {
                    return Err(Error::InvalidInput(
                        "the file changed while the user was looking at this, so nothing was written. Read it again".into(),
                    ));
                }
                let report = self.safe_write(sid, &req.target, &after, true, info.elevation, now.mtime).await?;
                Ok(match report.backup_path {
                    Some(b) => format!(
                        "Approved and saved {}. The previous version is at {b}. Reload the service for it to take effect.",
                        req.target
                    ),
                    None => format!("Approved and saved {}. Reload the service for it to take effect.", req.target),
                })
            }
            "runCommand" => {
                let out = self.run_command(sid, req.command.as_deref().unwrap_or_default(), req.sudo).await?;
                Ok(for_agent(&format!(
                    "Approved and run. Exit code {}.\n{}\n{}",
                    out.exit_code, out.stdout, out.stderr
                )))
            }
            _ => unreachable!("every kind is handled"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;

    #[derive(Default)]
    struct Memory(StdMutex<HashMap<String, String>>);
    impl SecretStore for Memory {
        fn set(&self, key: &str, secret: &str) -> Result<()> {
            self.0.lock().unwrap().insert(key.into(), secret.into());
            Ok(())
        }
        fn get(&self, key: &str) -> Result<Option<crate::secrets::Secret>> {
            Ok(self.0.lock().unwrap().get(key).cloned().map(Into::into))
        }
        fn delete(&self, key: &str) -> Result<()> {
            self.0.lock().unwrap().remove(key);
            Ok(())
        }
    }

    fn engine() -> (Arc<Engine>, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
        let e = Arc::new(Engine::new(db, Arc::new(Memory::default())));
        e.set_agent_access_port(0);
        (e, dir)
    }

    fn request() -> AgentRequest {
        AgentRequest {
            id: String::new(),
            agent: "Codex".into(),
            server: "web".into(),
            kind: "runCommand".into(),
            target: "web".into(),
            reason: "because".into(),
            command: Some("uptime".into()),
            sudo: false,
            old_text: None,
            new_text: None,
            copied: Vec::new(),
            not_copied: Vec::new(),
            expires_at: 0,
        }
    }

    async fn wait_for_one(e: &Engine) -> String {
        for _ in 0..200 {
            if let Some(r) = e.agent_requests().first() {
                return r.id.clone();
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("nothing waited")
    }

    #[tokio::test]
    async fn only_the_token_opens_the_door() {
        let (e, _dir) = engine();
        assert!(!e.agent_access_state().running);
        let state = e.set_agent_access(true).await.unwrap();
        assert!(state.running);
        let url = format!("http://127.0.0.1:{}/mcp/claude-code", state.port);
        let body = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
        let http = reqwest::Client::new();
        let token = state.token.unwrap();
        let send = |req: reqwest::RequestBuilder| async move { req.body(body).send().await.unwrap().status().as_u16() };
        assert_eq!(send(http.post(&url)).await, 401);
        assert_eq!(send(http.post(&url).bearer_auth("wrong")).await, 401);
        assert_eq!(
            send(http.post(&url).bearer_auth(&token).header("origin", "https://example.com")).await,
            403
        );
        assert_eq!(
            send(http.post(&url).bearer_auth(&token).header("host", "evil.example.com")).await,
            403
        );
        assert_eq!(send(http.post(&url).bearer_auth(&token)).await, 200);
        let off = e.set_agent_access(false).await.unwrap();
        assert!(!off.running && off.token.is_none());
        let again = e.set_agent_access(true).await.unwrap();
        assert_ne!(again.token.unwrap(), token);
    }

    /// By hand: `cargo test -p orbital-core serve_for_a_real_client -- --ignored --nocapture`,
    /// then point a real agent at the printed address.
    #[tokio::test]
    #[ignore]
    async fn serve_for_a_real_client() {
        let (e, _dir) = engine();
        e.set_agent_access_port(47399);
        let st = e.set_agent_access(true).await.unwrap();
        std::fs::write(
            std::env::var("ORBITAL_MCP_FILE").unwrap_or("/tmp/orbital-mcp.json".into()),
            serde_json::json!({ "mcpServers": { "orbital": { "type": "http", "url": format!("http://127.0.0.1:{}/mcp/claude-code", st.port),
                "headers": { "Authorization": format!("Bearer {}", st.token.unwrap()) } } } })
            .to_string(),
        )
        .unwrap();
        tokio::time::sleep(Duration::from_secs(150)).await;
    }

    #[tokio::test]
    async fn a_change_waits_for_yes() {
        let (e, _dir) = engine();
        let asking = tokio::spawn({
            let e = e.clone();
            async move { e.ask_user(request()).await }
        });
        let id = wait_for_one(&e).await;
        assert!(!asking.is_finished());
        assert!(e.answer_agent_request(&id, true));
        asking.await.unwrap().unwrap();
        assert!(e.agent_requests().is_empty());
        assert!(!e.answer_agent_request(&id, true));
    }

    #[tokio::test]
    async fn no_is_no() {
        let (e, _dir) = engine();
        let asking = tokio::spawn({
            let e = e.clone();
            async move { e.ask_user(request()).await }
        });
        let id = wait_for_one(&e).await;
        e.answer_agent_request(&id, false);
        assert!(asking.await.unwrap().unwrap_err().to_string().contains("refused"));
    }

    #[tokio::test]
    async fn an_agent_that_hangs_up_takes_its_request_with_it() {
        let (e, _dir) = engine();
        let asking = tokio::spawn({
            let e = e.clone();
            async move { e.ask_user(request()).await }
        });
        wait_for_one(&e).await;
        asking.abort();
        let _ = asking.await;
        assert!(e.agent_requests().is_empty());
    }

    #[tokio::test]
    async fn text_that_would_look_different_is_never_shown() {
        let (e, _dir) = engine();
        let req = AgentRequest {
            command: Some("echo ok\rrm -rf /".into()),
            ..request()
        };
        assert!(e.ask_user(req).await.unwrap_err().to_string().contains("invisible"));
    }

    #[tokio::test]
    async fn servers_are_closed_until_opened_up() {
        let (e, _dir) = engine();
        e.set_agent_access(true).await.unwrap();
        let out = e.agent_call("Cursor", "list_servers", &json!({})).await.unwrap();
        assert!(out.contains("hasn't opened any server"));
        let err = e
            .agent_call("Cursor", "server_status", &json!({ "server": "web" }))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("no server called web"));
        e.set_agent_access(false).await.unwrap();
        let err = e.agent_call("Cursor", "list_servers", &json!({})).await.unwrap_err();
        assert!(err.to_string().contains("turned off"));
    }
}
