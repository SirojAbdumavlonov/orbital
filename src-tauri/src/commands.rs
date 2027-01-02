use base64::Engine as _;
use orbital_core::audit::{AuditEvent, AuditFilter, VerifyReport};
use orbital_core::certbot::{CertbotStatus, IssueRequest, RenewMode};
use orbital_core::cloudflare;
use orbital_core::config_edit::{SafeWriteReport, Validator};
use orbital_core::cron::{CronChange, CronPreview, CronReport};
use orbital_core::databases::{BackupFormat, DbKind, DbServer, RedisAction, RedisInfo};
use orbital_core::deploy::{App, AppInput, Checkout, DeployRecord};
use orbital_core::dns::{DnsCheck, RecordType};
use orbital_core::docker::{ComposeAction, ComposeTarget, Container, ContainerAction, ContainerStats};
use orbital_core::domains::{Domain, DomainInput};
use orbital_core::engine::{DeployEvent, Engine, ImportReport, PresenceStatus, SessionInfo};
use orbital_core::fail2ban::Fail2banStatus;
use orbital_core::firewall::{UfwRuleInput, UfwRuleRef, UfwStatus};
use orbital_core::known_hosts::KnownHost;
use orbital_core::logs::{LogFile, LogSource};
use orbital_core::metrics::Metrics;
use orbital_core::nginx::NginxConfig;
use orbital_core::ports::PortsReport;
use orbital_core::profiles::{Profile, ProfileInput};
use orbital_core::progress::{self, ProgressEvent};
use orbital_core::secrets::SecretKind;
use orbital_core::services::{ActionReport, Service, ServiceAction, ServiceDetail};
use orbital_core::sftp::{FileContent, FileEntry, TransferReport};
use orbital_core::snippets::{Snippet, SnippetInput, SnippetRun};
use orbital_core::ssh::{ConnectOptions, ExecOutput};
use orbital_core::ssh_config::Preview;
use orbital_core::sshd::SshdReport;
use orbital_core::sshkeys::{AuthorizedKeys, LocalKey};
use orbital_core::streams::StreamEvent;
use orbital_core::sysinfo::SystemInfo;
use orbital_core::terminal::TermEvent;
use orbital_core::tools::DetectedTool;
use orbital_core::tunnels::TunnelInfo;
use orbital_core::uptime::{Check, CheckInput, CheckStatus, UptimeEvent};
use orbital_core::usage::{DiskUsage, ProcessReport};
use orbital_core::users::{NewUser, UserChange, UsersReport};
use orbital_core::webservers::{ApacheStatus, HaServerState, HaproxyStatus};
use orbital_core::website::{WebsiteInput, WebsitePlan, WebsiteReport};
use orbital_core::Error;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::ipc::Channel;

/// A job's progress channel as the engine's sink (see `orbital_core::progress`).
/// The UI passes one for every long operation and shows it when it wants to.
fn sink(ch: Channel<ProgressEvent>) -> Option<progress::Sink> {
    Some(std::sync::Arc::new(move |ev| {
        let _ = ch.send(ev);
    }))
}
use tauri::State;

type Eng<'a> = State<'a, Arc<Engine>>;
type R<T> = Result<T, Error>;

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SecretKindArg {
    Password,
    KeyPassphrase,
    SudoPassword,
}

impl From<SecretKindArg> for SecretKind {
    fn from(k: SecretKindArg) -> Self {
        match k {
            SecretKindArg::Password => SecretKind::Password,
            SecretKindArg::KeyPassphrase => SecretKind::KeyPassphrase,
            SecretKindArg::SudoPassword => SecretKind::SudoPassword,
        }
    }
}

// ---------- profiles ----------

#[tauri::command]
pub fn profile_tags(engine: Eng) -> R<std::collections::BTreeMap<String, Vec<String>>> {
    engine.profile_tags()
}

#[tauri::command]
pub fn set_profile_tags(engine: Eng, id: String, tags: Vec<String>) -> R<Vec<String>> {
    engine.set_profile_tags(&id, tags)
}

#[tauri::command]
pub fn profile_proxies(engine: Eng) -> R<std::collections::BTreeMap<String, orbital_core::proxy::Proxy>> {
    engine.profile_proxies()
}

#[tauri::command]
pub fn set_profile_proxy(engine: Eng, id: String, proxy: Option<orbital_core::proxy::Proxy>) -> R<Option<orbital_core::proxy::Proxy>> {
    engine.set_profile_proxy(&id, proxy)
}

#[tauri::command]
pub fn agent_forwards(engine: Eng) -> R<Vec<String>> {
    engine.agent_forwards()
}

#[tauri::command]
pub fn set_agent_forward(engine: Eng, id: String, on: bool) -> R<()> {
    engine.set_agent_forward(&id, on)
}

#[tauri::command]
pub fn duplicate_profile(engine: Eng, id: String) -> R<orbital_core::profiles::Profile> {
    engine.duplicate_profile(&id)
}

#[tauri::command]
pub fn credentials(engine: Eng) -> R<Vec<orbital_core::credentials::Credential>> {
    engine.credentials()
}

#[tauri::command]
pub fn save_credential(engine: Eng, input: orbital_core::credentials::CredentialInput) -> R<orbital_core::credentials::Credential> {
    engine.save_credential(input)
}

#[tauri::command]
pub fn delete_credential(engine: Eng, id: String) -> R<()> {
    engine.delete_credential(&id)
}

#[tauri::command]
pub fn credential_links(engine: Eng) -> R<std::collections::BTreeMap<String, String>> {
    engine.credential_links()
}

#[tauri::command]
pub async fn use_credential(engine: Eng<'_>, profile_id: String, credential_id: Option<String>) -> R<()> {
    engine.use_credential(&profile_id, credential_id.as_deref()).await
}

#[tauri::command]
pub fn list_profiles(engine: Eng) -> R<Vec<Profile>> {
    engine.list_profiles()
}

#[tauri::command]
pub fn create_profile(engine: Eng, input: ProfileInput) -> R<Profile> {
    engine.create_profile(input)
}

#[tauri::command]
pub fn update_profile(engine: Eng, id: String, input: ProfileInput) -> R<Profile> {
    engine.update_profile(&id, input)
}

#[tauri::command]
pub fn delete_profile(engine: Eng, id: String) -> R<()> {
    engine.delete_profile(&id)
}

#[tauri::command]
pub fn ssh_config_preview(engine: Eng, path: Option<String>) -> R<Preview> {
    engine.ssh_config_preview(path.as_deref())
}

#[tauri::command]
pub fn import_ssh_config(engine: Eng, path: Option<String>, keys: Vec<String>) -> R<ImportReport> {
    engine.import_ssh_config(path.as_deref(), &keys)
}

#[tauri::command]
pub fn set_secret(engine: Eng, profile_id: String, kind: SecretKindArg, value: Option<String>) -> R<()> {
    engine.set_secret(&profile_id, kind.into(), value.as_deref())
}

#[tauri::command]
pub fn has_secret(engine: Eng, profile_id: String, kind: SecretKindArg) -> R<bool> {
    engine.has_secret(&profile_id, kind.into())
}

#[tauri::command]
pub fn known_hosts(engine: Eng) -> R<Vec<KnownHost>> {
    engine.known_hosts_hidden()
}

#[tauri::command]
pub async fn reveal_known_hosts(engine: Eng<'_>) -> R<Vec<KnownHost>> {
    engine.reveal_known_hosts().await
}

#[tauri::command]
pub fn forget_host(engine: Eng, host: String, port: u16) -> R<()> {
    engine.forget_host(&host, port)
}

#[tauri::command]
pub fn presence_status(engine: Eng) -> R<PresenceStatus> {
    Ok(engine.presence_status())
}

#[tauri::command]
pub async fn set_presence_gate(engine: Eng<'_>, enabled: bool) -> R<PresenceStatus> {
    engine.set_presence_gate(enabled).await
}

// ---------- sessions ----------

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ConnectArgs {
    accept_fingerprint: Option<String>,
    /// The endpoint the trust dialog showed that fingerprint for.
    accept_host: Option<String>,
    accept_port: Option<u16>,
    secret: Option<String>,
    /// Secrets typed for jump hosts, by profile id.
    hop_secrets: Option<HashMap<String, String>>,
    /// One-time codes typed for servers on the route, by profile id.
    codes: Option<HashMap<String, String>>,
    remember: Option<bool>,
}

#[tauri::command]
pub async fn connect(engine: Eng<'_>, profile_id: String, opts: Option<ConnectArgs>) -> R<SessionInfo> {
    let o = opts.unwrap_or_default();
    engine
        .connect(
            &profile_id,
            ConnectOptions {
                accept_fingerprint: o.accept_fingerprint,
                accept_host: o.accept_host.zip(o.accept_port),
                secret: o.secret,
                hop_secrets: o.hop_secrets.unwrap_or_default(),
                codes: o.codes.unwrap_or_default(),
                remember: o.remember.unwrap_or(false),
                timeout: None,
            },
        )
        .await
}

/// Try settings that aren't saved; `profile_id` is the server being edited, if any.
#[tauri::command]
pub async fn test_connection(
    engine: Eng<'_>,
    profile_id: Option<String>,
    input: ProfileInput,
    opts: Option<ConnectArgs>,
) -> R<orbital_core::engine::ConnectionTest> {
    let o = opts.unwrap_or_default();
    engine
        .test_connection(
            profile_id.as_deref(),
            input,
            ConnectOptions {
                accept_fingerprint: o.accept_fingerprint,
                accept_host: o.accept_host.zip(o.accept_port),
                secret: o.secret,
                codes: o.codes.unwrap_or_default(),
                ..Default::default()
            },
        )
        .await
}

#[tauri::command]
pub async fn disconnect(engine: Eng<'_>, session_id: String) -> R<()> {
    engine.disconnect(&session_id).await
}

// ---------- files ----------

#[tauri::command]
pub async fn list_dir(engine: Eng<'_>, session_id: String, path: String) -> R<Vec<FileEntry>> {
    engine.list_dir(&session_id, &path).await
}

#[tauri::command]
pub async fn read_file(engine: Eng<'_>, session_id: String, path: String) -> R<FileContent> {
    engine.read_file(&session_id, &path).await
}

#[tauri::command]
pub async fn write_file(engine: Eng<'_>, session_id: String, path: String, content: String, expected_mtime: Option<u32>) -> R<Option<u32>> {
    engine.write_file(&session_id, &path, &content, expected_mtime).await
}

#[tauri::command]
pub async fn safe_write(
    engine: Eng<'_>,
    session_id: String,
    path: String,
    content: String,
    validate: bool,
    privileged: bool,
    expected_mtime: Option<u32>,
) -> R<SafeWriteReport> {
    engine
        .safe_write(&session_id, &path, &content, validate, privileged, expected_mtime)
        .await
}

#[tauri::command]
pub fn validator_for(engine: Eng, path: String) -> Option<Validator> {
    engine.validator_for(&path)
}

#[tauri::command]
pub async fn read_backup(engine: Eng<'_>, session_id: String, path: String, backup: String, privileged: bool) -> R<String> {
    engine.read_backup(&session_id, &path, &backup, privileged).await
}

#[tauri::command]
pub async fn restore_backup(engine: Eng<'_>, session_id: String, path: String, backup: String, privileged: bool) -> R<SafeWriteReport> {
    engine.restore_backup(&session_id, &path, &backup, privileged).await
}

#[tauri::command]
pub async fn list_backups(engine: Eng<'_>, session_id: String, path: String, privileged: bool) -> R<Vec<String>> {
    engine.list_backups(&session_id, &path, privileged).await
}

#[tauri::command]
pub async fn mkdir(engine: Eng<'_>, session_id: String, path: String) -> R<()> {
    engine.mkdir(&session_id, &path).await
}

#[tauri::command]
pub async fn create_file(engine: Eng<'_>, session_id: String, path: String) -> R<()> {
    engine.create_file(&session_id, &path).await
}

#[tauri::command]
pub async fn rename(engine: Eng<'_>, session_id: String, from: String, to: String) -> R<()> {
    engine.rename(&session_id, &from, &to).await
}

#[tauri::command]
pub async fn nginx_routes(engine: Eng<'_>, session_id: String, file: String, line: usize) -> R<orbital_core::routes::RoutesView> {
    engine.nginx_routes(&session_id, &file, line).await
}

#[tauri::command]
pub async fn nginx_route_change(
    engine: Eng<'_>,
    session_id: String,
    file: String,
    line: usize,
    change: orbital_core::routes::RouteChange,
    apply: bool,
    progress: Channel<ProgressEvent>,
) -> R<orbital_core::routes::RouteChangeReport> {
    progress::run_job(
        progress.id(),
        sink(progress),
        engine.nginx_route_change(&session_id, &file, line, &change, apply),
    )
    .await
}

#[tauri::command]
pub async fn update_plan(engine: Eng<'_>, session_id: String, packages: Vec<String>) -> R<orbital_core::packages::PkgPlan> {
    engine.update_plan(&session_id, &packages).await
}

#[tauri::command]
pub async fn watch_set_limits(engine: Eng<'_>, session_id: String, limits: orbital_core::watch::WatchThresholds) -> R<()> {
    engine.watch_set_limits(&session_id, &limits).await
}

#[tauri::command]
pub async fn vpn_tunnels(engine: Eng<'_>, session_id: String) -> R<orbital_core::vpn::Tunnels> {
    engine.tunnels(&session_id).await
}

#[tauri::command]
pub async fn connections(engine: Eng<'_>, session_id: String) -> R<orbital_core::connections::Connections> {
    engine.connections(&session_id).await
}

#[tauri::command]
pub async fn block_port(engine: Eng<'_>, session_id: String, port: u16, protocol: String, block: bool) -> R<()> {
    engine.block_port(&session_id, port, &protocol, block).await
}

#[tauri::command]
pub async fn sudo_rules(engine: Eng<'_>, session_id: String) -> R<orbital_core::sudoers::SudoReport> {
    engine.sudo_rules(&session_id).await
}

#[tauri::command]
pub async fn set_sudo_rule(
    engine: Eng<'_>,
    session_id: String,
    rule: orbital_core::sudoers::SudoRule,
    force: bool,
) -> R<orbital_core::sudoers::SudoReport> {
    engine.set_sudo_rule(&session_id, &rule, force).await
}

#[tauri::command]
pub async fn remove_sudo_rule(engine: Eng<'_>, session_id: String, file: String, force: bool) -> R<orbital_core::sudoers::SudoReport> {
    engine.remove_sudo_rule(&session_id, &file, force).await
}

#[tauri::command]
pub async fn end_session(engine: Eng<'_>, session_id: String, pid: u32) -> R<()> {
    engine.end_session(&session_id, pid).await
}

#[tauri::command]
pub async fn docker_audit(engine: Eng<'_>, session_id: String) -> R<orbital_core::dockercheck::DockerAudit> {
    engine.docker_audit(&session_id).await
}

#[tauri::command]
pub async fn auto_updates(engine: Eng<'_>, session_id: String) -> R<orbital_core::autoupdate::AutoUpdates> {
    engine.auto_updates(&session_id).await
}

#[tauri::command]
pub async fn set_auto_updates(
    engine: Eng<'_>,
    session_id: String,
    settings: orbital_core::autoupdate::AutoSettings,
) -> R<orbital_core::autoupdate::AutoUpdates> {
    engine.set_auto_updates(&session_id, &settings).await
}

#[tauri::command]
pub async fn net_info(engine: Eng<'_>, session_id: String) -> R<orbital_core::netinfo::NetInfo> {
    engine.net_info(&session_id).await
}

#[tauri::command]
pub async fn enable_request_logging(engine: Eng<'_>, session_id: String) -> R<()> {
    engine.enable_request_logging(&session_id).await
}

#[tauri::command]
pub async fn disable_request_logging(engine: Eng<'_>, session_id: String) -> R<()> {
    engine.disable_request_logging(&session_id).await
}

#[tauri::command]
pub async fn capture_domains(
    engine: Eng<'_>,
    session_id: String,
    seconds: u32,
    progress: Channel<ProgressEvent>,
) -> R<orbital_core::traffic::CaptureReport> {
    progress::run_job(progress.id(), sink(progress), engine.capture_domains(&session_id, seconds)).await
}

#[tauri::command]
pub async fn traffic(engine: Eng<'_>, session_id: String) -> R<orbital_core::traffic::TrafficReport> {
    engine.traffic(&session_id).await
}

#[tauri::command]
pub async fn server_events(engine: Eng<'_>, session_id: String, hours: u32) -> R<orbital_core::timeline::ServerEvents> {
    engine.server_events(&session_id, hours).await
}

#[tauri::command]
pub async fn host_log(engine: Eng<'_>, session_id: String, hours: u32) -> R<orbital_core::hostlog::HostLog> {
    engine.host_log(&session_id, hours).await
}

#[tauri::command]
pub async fn logins(engine: Eng<'_>, session_id: String) -> R<orbital_core::logins::LoginsReport> {
    engine.logins(&session_id).await
}

#[tauri::command]
pub async fn search_logs(
    engine: Eng<'_>,
    session_id: String,
    term: String,
    hours: u32,
    source: orbital_core::logsearch::LogSource,
) -> R<orbital_core::logsearch::LogSearch> {
    engine.search_logs(&session_id, &term, hours, source).await
}

#[tauri::command]
pub async fn stacks(engine: Eng<'_>, session_id: String) -> R<Vec<orbital_core::stacks::Stack>> {
    engine.stacks(&session_id).await
}

#[tauri::command]
pub async fn create_stack(
    engine: Eng<'_>,
    session_id: String,
    name: String,
    content: String,
    deploy: bool,
    progress: Channel<ProgressEvent>,
) -> R<Option<ExecOutput>> {
    progress::run_job(
        progress.id(),
        sink(progress),
        engine.create_stack(&session_id, &name, &content, deploy),
    )
    .await
}

#[tauri::command]
pub fn app_options() -> Vec<orbital_core::apps::AppOption> {
    orbital_core::apps::options()
}

#[tauri::command]
pub async fn install_app(
    engine: Eng<'_>,
    session_id: String,
    app: String,
    name: String,
    port: u16,
    force: bool,
    progress: Channel<ProgressEvent>,
) -> R<orbital_core::apps::Installed> {
    progress::run_job(
        progress.id(),
        sink(progress),
        engine.install_app(&session_id, &app, &name, port, force),
    )
    .await
}

#[tauri::command]
pub async fn stack_action(
    engine: Eng<'_>,
    session_id: String,
    name: String,
    file: String,
    action: orbital_core::stacks::StackAction,
    progress: Channel<ProgressEvent>,
) -> R<ExecOutput> {
    progress::run_job(
        progress.id(),
        sink(progress),
        engine.stack_action(&session_id, &name, &file, action),
    )
    .await
}

#[tauri::command]
pub async fn add_swap(engine: Eng<'_>, session_id: String, mb: u32, progress: Channel<ProgressEvent>) -> R<u64> {
    progress::run_job(progress.id(), sink(progress), engine.add_swap(&session_id, mb)).await
}

#[tauri::command]
pub async fn create_service(
    engine: Eng<'_>,
    session_id: String,
    spec: orbital_core::units::ServiceSpec,
    progress: Channel<ProgressEvent>,
) -> R<(bool, String)> {
    progress::run_job(progress.id(), sink(progress), engine.create_service(&session_id, &spec)).await
}

#[tauri::command]
pub async fn remove_service(engine: Eng<'_>, session_id: String, name: String) -> R<()> {
    engine.remove_service(&session_id, &name).await
}

#[tauri::command]
pub async fn backup_jobs(engine: Eng<'_>, session_id: String) -> R<Vec<orbital_core::backups::BackupStatus>> {
    engine.backup_jobs(&session_id).await
}

#[tauri::command]
pub async fn save_backup_job(
    engine: Eng<'_>,
    session_id: String,
    job: orbital_core::backups::BackupJob,
    progress: Channel<ProgressEvent>,
) -> R<orbital_core::backups::BackupJob> {
    progress::run_job(progress.id(), sink(progress), engine.save_backup_job(&session_id, &job)).await
}

#[tauri::command]
pub async fn delete_backup_job(engine: Eng<'_>, session_id: String, id: String, files: bool) -> R<()> {
    engine.delete_backup_job(&session_id, &id, files).await
}

#[tauri::command]
pub async fn run_backup(engine: Eng<'_>, session_id: String, id: String, progress: Channel<ProgressEvent>) -> R<String> {
    progress::run_job(progress.id(), sink(progress), engine.run_backup(&session_id, &id)).await
}

#[tauri::command]
pub async fn test_backup_restore(engine: Eng<'_>, session_id: String, id: String, progress: Channel<ProgressEvent>) -> R<String> {
    progress::run_job(progress.id(), sink(progress), engine.test_backup_restore(&session_id, &id)).await
}

#[tauri::command]
pub async fn restore_scheduled_backup(
    engine: Eng<'_>,
    session_id: String,
    id: String,
    file: String,
    to: orbital_core::backups::RestoreTo,
    progress: Channel<ProgressEvent>,
) -> R<String> {
    progress::run_job(
        progress.id(),
        sink(progress),
        engine.restore_scheduled_backup(&session_id, &id, &file, to),
    )
    .await
}

#[tauri::command]
pub async fn failed_units(engine: Eng<'_>, session_id: String) -> R<Vec<String>> {
    engine.failed_units(&session_id).await
}

#[tauri::command]
pub async fn copy_within(engine: Eng<'_>, session_id: String, from: String, to: String, progress: Channel<ProgressEvent>) -> R<()> {
    progress::run_job(progress.id(), sink(progress), engine.copy_within(&session_id, &from, &to)).await
}

/// The clipboard's text, for pasting into a terminal.
#[tauri::command]
pub fn clipboard_text() -> Option<String> {
    crate::clipboard::text()
}

/// Copies text to the clipboard; false when the system refused (the page then tries the web view's own).
#[tauri::command]
pub fn clipboard_write(text: String) -> bool {
    crate::clipboard::set_text(&text)
}

/// What the system clipboard holds that Files can paste: copied files, text, or an image.
#[tauri::command]
pub fn clipboard_read() -> crate::clipboard::ClipboardContents {
    crate::clipboard::read()
}

#[tauri::command]
pub async fn remove(engine: Eng<'_>, session_id: String, path: String, recursive: bool) -> R<()> {
    engine.remove(&session_id, &path, recursive).await
}

#[tauri::command]
pub async fn chmod(engine: Eng<'_>, session_id: String, path: String, mode: u32) -> R<()> {
    engine.chmod(&session_id, &path, mode).await
}

#[tauri::command]
pub async fn upload(
    engine: Eng<'_>,
    session_id: String,
    local_path: String,
    remote_path: String,
    progress: Channel<ProgressEvent>,
) -> R<u64> {
    progress::run_job(
        progress.id(),
        sink(progress),
        engine.upload(&session_id, &PathBuf::from(local_path), &remote_path),
    )
    .await
}

#[tauri::command]
pub async fn download(
    engine: Eng<'_>,
    session_id: String,
    remote_path: String,
    local_path: String,
    progress: Channel<ProgressEvent>,
) -> R<u64> {
    progress::run_job(
        progress.id(),
        sink(progress),
        engine.download(&session_id, &remote_path, &PathBuf::from(local_path)),
    )
    .await
}

#[tauri::command]
pub async fn copy_between(
    engine: Eng<'_>,
    src_session_id: String,
    src_path: String,
    dst_session_id: String,
    dst_path: String,
    overwrite: bool,
    progress: Channel<ProgressEvent>,
) -> R<TransferReport> {
    progress::run_job(
        progress.id(),
        sink(progress),
        engine.copy_between(&src_session_id, &src_path, &dst_session_id, &dst_path, overwrite),
    )
    .await
}

// ---------- monitoring / services / docker ----------

#[tauri::command]
pub async fn detect_tools(engine: Eng<'_>, session_id: String) -> R<Vec<DetectedTool>> {
    engine.detect_tools(&session_id).await
}

#[tauri::command]
pub async fn nginx_config(engine: Eng<'_>, session_id: String) -> R<NginxConfig> {
    engine.nginx_config(&session_id).await
}

#[tauri::command]
pub async fn website_plan(engine: Eng<'_>, session_id: String, input: WebsiteInput) -> R<WebsitePlan> {
    engine.website_plan(&session_id, &input).await
}

#[tauri::command]
pub async fn create_website(
    engine: Eng<'_>,
    session_id: String,
    input: WebsiteInput,
    progress: Channel<ProgressEvent>,
) -> R<WebsiteReport> {
    progress::run_job(progress.id(), sink(progress), engine.create_website(&session_id, &input)).await
}

#[tauri::command]
pub async fn compose_action(
    engine: Eng<'_>,
    session_id: String,
    target: ComposeTarget,
    action: ComposeAction,
    progress: Channel<ProgressEvent>,
) -> R<ExecOutput> {
    progress::run_job(progress.id(), sink(progress), engine.compose_action(&session_id, target, action)).await
}

#[tauri::command]
pub async fn disk_usage(engine: Eng<'_>, session_id: String, path: String) -> R<DiskUsage> {
    engine.disk_usage(&session_id, &path).await
}

#[tauri::command]
pub async fn process_usage(engine: Eng<'_>, session_id: String) -> R<ProcessReport> {
    engine.process_usage(&session_id).await
}

#[tauri::command]
pub async fn system_info(engine: Eng<'_>, session_id: String) -> R<SystemInfo> {
    engine.system_info(&session_id).await
}

#[tauri::command]
pub async fn cron_report(engine: Eng<'_>, session_id: String) -> R<CronReport> {
    engine.cron_report(&session_id).await
}

#[tauri::command]
pub async fn cron_change(engine: Eng<'_>, session_id: String, user: String, change: CronChange) -> R<CronReport> {
    engine.cron_change(&session_id, &user, change).await
}

#[tauri::command]
pub async fn cron_record_failures(engine: Eng<'_>, session_id: String) -> R<CronReport> {
    engine.cron_record_failures(&session_id).await
}

#[tauri::command]
pub async fn cron_run(engine: Eng<'_>, session_id: String, user: String, command: String) -> R<ExecOutput> {
    engine.cron_run(&session_id, &user, &command).await
}

/// Describe a schedule and list its next runs, for the job form's live preview.
#[tauri::command]
pub fn cron_preview(schedule: String, server_now: String) -> R<CronPreview> {
    orbital_core::cron::preview(&schedule, &server_now)
}

#[tauri::command]
pub async fn list_users(engine: Eng<'_>, session_id: String) -> R<UsersReport> {
    engine.list_users(&session_id).await
}

#[tauri::command]
pub async fn sftp_state(engine: Eng<'_>, session_id: String) -> R<orbital_core::sftpuser::SftpState> {
    engine.sftp_state(&session_id).await
}

#[tauri::command]
pub async fn create_sftp_user(
    engine: Eng<'_>,
    session_id: String,
    name: String,
    password: Option<String>,
    key: Option<String>,
) -> R<orbital_core::sftpuser::SftpState> {
    engine.create_sftp_user(&session_id, &name, password, key).await
}

#[tauri::command]
pub async fn remove_sftp_user(
    engine: Eng<'_>,
    session_id: String,
    name: String,
    delete_files: bool,
) -> R<orbital_core::sftpuser::SftpState> {
    engine.remove_sftp_user(&session_id, &name, delete_files).await
}

#[tauri::command]
pub async fn create_user(engine: Eng<'_>, session_id: String, user: NewUser, password: Option<String>) -> R<UsersReport> {
    engine.create_user(&session_id, user, password).await
}

#[tauri::command]
pub async fn change_user(
    engine: Eng<'_>,
    session_id: String,
    name: String,
    change: UserChange,
    password: Option<String>,
    force: bool,
) -> R<UsersReport> {
    engine.change_user(&session_id, &name, change, password, force).await
}

#[tauri::command]
pub async fn apache_status(engine: Eng<'_>, session_id: String, container: Option<String>) -> R<ApacheStatus> {
    engine.apache_status(&session_id, container.as_deref()).await
}

#[tauri::command]
pub async fn apache_site(engine: Eng<'_>, session_id: String, name: String, enable: bool) -> R<ApacheStatus> {
    engine.apache_site(&session_id, &name, enable).await
}

#[tauri::command]
pub async fn haproxy_status(engine: Eng<'_>, session_id: String) -> R<HaproxyStatus> {
    engine.haproxy_status(&session_id).await
}

#[tauri::command]
pub async fn haproxy_server_state(
    engine: Eng<'_>,
    session_id: String,
    backend: String,
    server: String,
    state: HaServerState,
) -> R<HaproxyStatus> {
    engine.haproxy_server_state(&session_id, &backend, &server, state).await
}

#[tauri::command]
pub async fn list_databases(engine: Eng<'_>, session_id: String, kind: DbKind, container: Option<String>) -> R<DbServer> {
    engine.list_databases(&session_id, kind, container.as_deref()).await
}

#[tauri::command]
pub async fn backup_database(
    engine: Eng<'_>,
    session_id: String,
    kind: DbKind,
    name: String,
    format: BackupFormat,
    local_path: String,
    progress: Channel<ProgressEvent>,
) -> R<u64> {
    progress::run_job(
        progress.id(),
        sink(progress),
        engine.backup_database(&session_id, kind, &name, format, &PathBuf::from(local_path)),
    )
    .await
}

#[tauri::command]
pub async fn redis_info(engine: Eng<'_>, session_id: String, container: Option<String>) -> R<RedisInfo> {
    engine.redis_info(&session_id, container.as_deref()).await
}

#[tauri::command]
pub async fn redis_settings(engine: Eng<'_>, session_id: String, container: Option<String>) -> R<orbital_core::caches::RedisSettings> {
    engine.redis_settings(&session_id, container.as_deref()).await
}

#[tauri::command]
pub async fn memcached_info(engine: Eng<'_>, session_id: String, container: Option<String>) -> R<orbital_core::caches::MemcachedInfo> {
    engine.memcached_info(&session_id, container.as_deref()).await
}

#[tauri::command]
pub async fn memcached_flush(engine: Eng<'_>, session_id: String, container: Option<String>) -> R<orbital_core::caches::MemcachedInfo> {
    engine.memcached_flush(&session_id, container.as_deref()).await
}

#[tauri::command]
pub async fn redis_action(engine: Eng<'_>, session_id: String, action: RedisAction, container: Option<String>) -> R<RedisInfo> {
    engine.redis_action(&session_id, action, container.as_deref()).await
}

#[tauri::command]
pub async fn listening_ports(engine: Eng<'_>, session_id: String) -> R<PortsReport> {
    engine.listening_ports(&session_id).await
}

#[tauri::command]
pub async fn sshd_report(engine: Eng<'_>, session_id: String) -> R<SshdReport> {
    engine.sshd_report(&session_id).await
}

// ---------- firewall, fail2ban, certificates ----------

#[tauri::command]
pub async fn ufw_status(engine: Eng<'_>, session_id: String) -> R<UfwStatus> {
    engine.ufw_status(&session_id).await
}

#[tauri::command]
pub async fn ufw_add(engine: Eng<'_>, session_id: String, rule: UfwRuleInput, force: bool) -> R<UfwStatus> {
    engine.ufw_add(&session_id, rule, force).await
}

#[tauri::command]
pub async fn ufw_update(engine: Eng<'_>, session_id: String, old: Vec<UfwRuleRef>, rule: UfwRuleInput, force: bool) -> R<UfwStatus> {
    engine.ufw_update(&session_id, old, rule, force).await
}

#[tauri::command]
pub async fn ufw_delete(engine: Eng<'_>, session_id: String, rules: Vec<UfwRuleRef>, force: bool) -> R<UfwStatus> {
    engine.ufw_delete(&session_id, rules, force).await
}

#[tauri::command]
pub async fn ufw_set_enabled(engine: Eng<'_>, session_id: String, enabled: bool, force: bool) -> R<UfwStatus> {
    engine.ufw_set_enabled(&session_id, enabled, force).await
}

#[tauri::command]
pub async fn fail2ban_status(engine: Eng<'_>, session_id: String) -> R<Fail2banStatus> {
    engine.fail2ban_status(&session_id).await
}

#[tauri::command]
pub async fn fail2ban_unban(engine: Eng<'_>, session_id: String, jail: Option<String>, ip: String) -> R<Fail2banStatus> {
    engine.fail2ban_unban(&session_id, jail.as_deref(), &ip).await
}

#[tauri::command]
pub async fn fail2ban_jail_options(engine: Eng<'_>, session_id: String) -> R<Vec<orbital_core::fail2ban::JailOption>> {
    engine.fail2ban_jail_options(&session_id).await
}

#[tauri::command]
pub async fn fail2ban_set_jails(
    engine: Eng<'_>,
    session_id: String,
    settings: Vec<orbital_core::fail2ban::JailSetting>,
    progress: Channel<ProgressEvent>,
) -> R<Fail2banStatus> {
    progress::run_job(progress.id(), sink(progress), engine.fail2ban_set_jails(&session_id, &settings)).await
}

#[tauri::command]
pub async fn fail2ban_protection(engine: Eng<'_>, session_id: String) -> R<Option<orbital_core::fail2ban::SshProtection>> {
    engine.fail2ban_protection(&session_id).await
}

#[tauri::command]
pub async fn fail2ban_protect(
    engine: Eng<'_>,
    session_id: String,
    protection: orbital_core::fail2ban::SshProtection,
    force: bool,
    progress: Channel<ProgressEvent>,
) -> R<Fail2banStatus> {
    progress::run_job(
        progress.id(),
        sink(progress),
        engine.fail2ban_protect(&session_id, &protection, force),
    )
    .await
}

#[tauri::command]
pub async fn firewalld_status(engine: Eng<'_>, session_id: String) -> R<orbital_core::firewalld::FirewalldStatus> {
    engine.firewalld_status(&session_id).await
}

#[tauri::command]
pub async fn firewalld_add(
    engine: Eng<'_>,
    session_id: String,
    rule: orbital_core::firewalld::FirewalldRule,
    force: bool,
) -> R<orbital_core::firewalld::FirewalldStatus> {
    engine.firewalld_add(&session_id, rule, force).await
}

#[tauri::command]
pub async fn firewalld_remove(
    engine: Eng<'_>,
    session_id: String,
    zone: String,
    item: orbital_core::firewalld::Item,
    force: bool,
) -> R<orbital_core::firewalld::FirewalldStatus> {
    engine.firewalld_remove(&session_id, &zone, item, force).await
}

#[tauri::command]
pub async fn firewalld_set_enabled(
    engine: Eng<'_>,
    session_id: String,
    enabled: bool,
    force: bool,
) -> R<orbital_core::firewalld::FirewalldStatus> {
    engine.firewalld_set_enabled(&session_id, enabled, force).await
}

#[tauri::command]
pub async fn blocked_addresses(engine: Eng<'_>, session_id: String) -> R<orbital_core::firewall::BlockList> {
    engine.blocked_addresses(&session_id).await
}

#[tauri::command]
pub async fn block_address(engine: Eng<'_>, session_id: String, ip: String) -> R<orbital_core::firewall::BlockList> {
    engine.block_address(&session_id, &ip).await
}

#[tauri::command]
pub async fn unblock_address(engine: Eng<'_>, session_id: String, ip: String) -> R<orbital_core::firewall::BlockList> {
    engine.unblock_address(&session_id, &ip).await
}

#[tauri::command]
pub async fn fail2ban_ban(engine: Eng<'_>, session_id: String, jail: String, ip: String) -> R<Fail2banStatus> {
    engine.fail2ban_ban(&session_id, &jail, &ip).await
}

#[tauri::command]
pub async fn certbot_status(engine: Eng<'_>, session_id: String) -> R<CertbotStatus> {
    engine.certbot_status(&session_id).await
}

#[tauri::command]
pub async fn certbot_issue(engine: Eng<'_>, session_id: String, request: IssueRequest, progress: Channel<ProgressEvent>) -> R<ExecOutput> {
    progress::run_job(progress.id(), sink(progress), engine.certbot_issue(&session_id, request)).await
}

#[tauri::command]
pub async fn certbot_issue_dns(
    engine: Eng<'_>,
    session_id: String,
    request: orbital_core::certbot::DnsIssueRequest,
    token: Option<String>,
    progress: Channel<ProgressEvent>,
) -> R<ExecOutput> {
    let token = token.map(orbital_core::secrets::Secret::new);
    let token = token.as_deref().map(String::as_str);
    progress::run_job(progress.id(), sink(progress), engine.certbot_issue_dns(&session_id, request, token)).await
}

#[tauri::command]
pub async fn certbot_renew(
    engine: Eng<'_>,
    session_id: String,
    name: Option<String>,
    mode: RenewMode,
    progress: Channel<ProgressEvent>,
) -> R<ExecOutput> {
    progress::run_job(
        progress.id(),
        sink(progress),
        engine.certbot_renew(&session_id, name.as_deref(), mode),
    )
    .await
}

#[tauri::command]
pub async fn certbot_install(
    engine: Eng<'_>,
    session_id: String,
    name: String,
    redirect: bool,
    progress: Channel<ProgressEvent>,
) -> R<ExecOutput> {
    progress::run_job(progress.id(), sink(progress), engine.certbot_install(&session_id, &name, redirect)).await
}

#[tauri::command]
pub async fn certbot_fix_renewal(engine: Eng<'_>, session_id: String) -> R<ExecOutput> {
    engine.certbot_fix_renewal(&session_id).await
}

#[tauri::command]
pub async fn certbot_delete(
    engine: Eng<'_>,
    session_id: String,
    name: String,
    force: bool,
    progress: Channel<ProgressEvent>,
) -> R<ExecOutput> {
    progress::run_job(progress.id(), sink(progress), engine.certbot_delete(&session_id, &name, force)).await
}

#[tauri::command]
pub async fn metrics(engine: Eng<'_>, session_id: String) -> R<Metrics> {
    engine.metrics(&session_id).await
}

#[tauri::command]
pub async fn list_services(engine: Eng<'_>, session_id: String) -> R<Vec<Service>> {
    engine.list_services(&session_id).await
}

#[tauri::command]
pub async fn net_check(
    engine: Eng<'_>,
    session_id: String,
    check: orbital_core::netcheck::NetCheck,
    target: String,
    port: Option<u16>,
) -> R<orbital_core::netcheck::NetResult> {
    engine.net_check(&session_id, check, &target, port).await
}

#[tauri::command]
pub async fn unit_logs(
    engine: Eng<'_>,
    session_id: String,
    unit: String,
    tail: Option<u32>,
    since: Option<i64>,
    until: Option<i64>,
) -> R<String> {
    engine.unit_logs(&session_id, &unit, tail.unwrap_or(400), since, until).await
}

#[tauri::command]
pub async fn service_detail(engine: Eng<'_>, session_id: String, unit: String) -> R<ServiceDetail> {
    engine.service_detail(&session_id, &unit).await
}

#[tauri::command]
pub async fn service_action(
    engine: Eng<'_>,
    session_id: String,
    unit: String,
    action: ServiceAction,
    progress: Channel<ProgressEvent>,
) -> R<ActionReport> {
    progress::run_job(progress.id(), sink(progress), engine.service_action(&session_id, &unit, action)).await
}

#[tauri::command]
pub async fn list_containers(engine: Eng<'_>, session_id: String) -> R<Vec<Container>> {
    engine.list_containers(&session_id).await
}

#[tauri::command]
pub async fn container_stats(engine: Eng<'_>, session_id: String) -> R<Vec<ContainerStats>> {
    engine.container_stats(&session_id).await
}

#[tauri::command]
pub async fn inspect_container(engine: Eng<'_>, session_id: String, id: String) -> R<serde_json::Value> {
    engine.inspect_container(&session_id, &id).await
}

#[tauri::command]
pub async fn container_logs(
    engine: Eng<'_>,
    session_id: String,
    id: String,
    tail: Option<u32>,
    since: Option<String>,
    until: Option<String>,
) -> R<String> {
    engine
        .container_logs(&session_id, &id, tail.unwrap_or(500), since.as_deref(), until.as_deref())
        .await
}

#[tauri::command]
pub async fn container_action(
    engine: Eng<'_>,
    session_id: String,
    id: String,
    action: ContainerAction,
    progress: Channel<ProgressEvent>,
) -> R<ExecOutput> {
    progress::run_job(progress.id(), sink(progress), engine.container_action(&session_id, &id, action)).await
}

#[tauri::command]
pub async fn run_command(engine: Eng<'_>, session_id: String, command: String, privileged: bool) -> R<ExecOutput> {
    engine.run_command(&session_id, &command, privileged).await
}

// ---------- terminal ----------

// ---------- port forwarding ----------

#[tauri::command]
pub async fn open_tunnel(
    engine: Eng<'_>,
    session_id: String,
    remote_host: String,
    remote_port: u16,
    local_port: Option<u16>,
    label: Option<String>,
) -> R<TunnelInfo> {
    engine.open_tunnel(&session_id, &remote_host, remote_port, local_port, label).await
}

#[tauri::command]
pub async fn close_tunnel(engine: Eng<'_>, id: String) -> R<()> {
    engine.close_tunnel(&id).await
}

#[tauri::command]
pub async fn tunnel_check(engine: Eng<'_>, id: String) -> R<String> {
    engine.tunnel_check(&id).await
}

#[tauri::command]
pub async fn list_tunnels(engine: Eng<'_>) -> R<Vec<TunnelInfo>> {
    Ok(engine.list_tunnels().await)
}

// ---------- live logs ----------

#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum LogMessage {
    Data { text: String },
    End { code: Option<i32> },
}

#[tauri::command]
pub async fn log_files(engine: Eng<'_>, session_id: String) -> R<Vec<LogFile>> {
    engine.log_files(&session_id).await
}

#[tauri::command]
pub async fn follow_logs(engine: Eng<'_>, session_id: String, source: LogSource, lines: u32, on_event: Channel<LogMessage>) -> R<String> {
    engine
        .follow_logs(&session_id, source, lines, move |ev| {
            let _ = on_event.send(match ev {
                StreamEvent::Data(d) => LogMessage::Data {
                    text: String::from_utf8_lossy(&d).into_owned(),
                },
                StreamEvent::Exit(code) => LogMessage::End { code },
            });
        })
        .await
}

#[tauri::command]
pub async fn stop_logs(engine: Eng<'_>, id: String) -> R<()> {
    engine.stop_logs(&id).await
}

// ---------- deploys ----------

#[tauri::command]
pub fn list_apps(engine: Eng<'_>, profile_id: String) -> R<Vec<App>> {
    engine.list_apps(&profile_id)
}

#[tauri::command]
pub fn save_app(engine: Eng<'_>, profile_id: String, id: Option<String>, input: AppInput) -> R<App> {
    engine.save_app(&profile_id, id.as_deref(), input)
}

#[tauri::command]
pub fn delete_app(engine: Eng<'_>, id: String) -> R<()> {
    engine.delete_app(&id)
}

#[tauri::command]
pub fn deploy_history(engine: Eng<'_>, app_id: String) -> R<Vec<DeployRecord>> {
    engine.deploy_history(&app_id)
}

#[tauri::command]
pub fn deploy_log(engine: Eng<'_>, run_id: String) -> R<String> {
    engine.deploy_log(&run_id)
}

#[tauri::command]
pub async fn app_checkout(engine: Eng<'_>, session_id: String, app_id: String) -> R<Checkout> {
    engine.app_checkout(&session_id, &app_id).await
}

#[tauri::command]
pub async fn run_deploy(
    engine: Eng<'_>,
    session_id: String,
    app_id: String,
    rollback_to: Option<String>,
    on_event: Channel<DeployEvent>,
) -> R<DeployRecord> {
    engine
        .run_deploy(&session_id, &app_id, rollback_to, move |ev| {
            let _ = on_event.send(ev);
        })
        .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn project_fetch(
    engine: Eng<'_>,
    session_id: String,
    name: String,
    url: Option<String>,
    branch: Option<String>,
    with_key: bool,
    folder: Option<String>,
    progress: Channel<ProgressEvent>,
) -> R<orbital_core::project::Fetched> {
    progress::run_job(
        progress.id(),
        sink(progress),
        engine.project_fetch(&session_id, &name, url.as_deref(), branch.as_deref(), with_key, folder.as_deref()),
    )
    .await
}

#[tauri::command]
pub async fn project_read(
    engine: Eng<'_>,
    session_id: String,
    name: String,
    sub: String,
    folder: Option<String>,
) -> R<orbital_core::project::ProjectRead> {
    engine.project_read(&session_id, &name, &sub, folder.as_deref()).await
}

#[tauri::command]
pub async fn project_start(
    engine: Eng<'_>,
    session_id: String,
    spec: orbital_core::project::StartSpec,
    on_event: Channel<DeployEvent>,
) -> R<orbital_core::project::Started> {
    engine
        .project_start(&session_id, &spec, move |ev| {
            let _ = on_event.send(ev);
        })
        .await
}

#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum TermMessage {
    /// base64-encoded bytes
    Data {
        data: String,
    },
    Exit {
        code: Option<u32>,
    },
    /// Mosh: the server hasn't been heard for a while, or is back.
    Quiet {
        on: bool,
    },
}

/// What a terminal says, as messages for the window. Fast output (a build, `cat` of a
/// big file) reaches it as a few large messages, not thousands.
fn term_sink(on_event: Channel<TermMessage>) -> impl Fn(TermEvent) + Send + Sync + 'static {
    orbital_core::termbatch::batched(move |ev| {
        let msg = match ev {
            TermEvent::Data(d) => TermMessage::Data {
                data: base64::engine::general_purpose::STANDARD.encode(d),
            },
            TermEvent::Exit(code) => TermMessage::Exit { code },
            TermEvent::Quiet(on) => TermMessage::Quiet { on },
        };
        let _ = on_event.send(msg);
    })
}

/// Where AI programs run: a folder of their own, inside Orbital's data folder.
pub struct AiFolder(pub std::path::PathBuf);

#[tauri::command]
pub async fn ai_programs(engine: Eng<'_>) -> R<Vec<orbital_core::localai::Found>> {
    Ok(engine.ai_programs().await)
}

#[tauri::command]
pub async fn open_ai_program(
    engine: Eng<'_>,
    folder: State<'_, AiFolder>,
    id: String,
    question: String,
    cols: u32,
    rows: u32,
    on_event: Channel<TermMessage>,
) -> R<String> {
    engine
        .open_ai_program(&id, &question, &folder.0, (cols, rows), term_sink(on_event))
        .await
}

#[tauri::command]
pub async fn connect_ai_program(engine: Eng<'_>, id: String) -> R<()> {
    engine.connect_ai_program(&id).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn open_terminal(
    engine: Eng<'_>,
    session_id: String,
    cols: u32,
    rows: u32,
    cwd: Option<String>,
    as_root: bool,
    launch: Option<orbital_core::terminal::Launch>,
    record: Option<bool>,
    on_event: Channel<TermMessage>,
) -> R<String> {
    let sink = term_sink(on_event);
    let launch = launch.unwrap_or_default();
    if record.unwrap_or(false) {
        engine
            .open_recorded_terminal(&session_id, cols, rows, cwd, as_root, launch, sink)
            .await
    } else {
        engine.open_terminal(&session_id, cols, rows, cwd, as_root, launch, sink).await
    }
}

#[tauri::command]
pub fn notes_load(engine: Eng, profile_id: String) -> R<Option<String>> {
    engine.notes(&profile_id)
}

#[tauri::command]
pub fn notes_save(engine: Eng, profile_id: String, text: String) -> R<()> {
    engine.save_notes(&profile_id, &text)
}

#[tauri::command]
pub fn export_data(
    engine: Eng,
    choice: orbital_core::bundle::Choice,
    local: std::collections::BTreeMap<String, String>,
    password: Option<String>,
) -> R<String> {
    engine.export_data(&choice, local, password.as_deref())
}

#[tauri::command]
pub fn import_data(engine: Eng, text: String, password: Option<String>) -> R<orbital_core::bundle::Imported> {
    engine.import_data(&text, password.as_deref())
}

#[tauri::command]
pub async fn terminal_record(engine: Eng<'_>, terminal_id: String, on: bool) -> R<()> {
    engine.set_recording(&terminal_id, on).await
}

/// Settings → hide passwords and tokens from what recordings save (for every terminal, at once).
#[tauri::command]
pub fn set_hide_secrets(on: bool) {
    orbital_core::recording::set_hide_secrets(on);
}

#[tauri::command]
pub async fn terminal_write(engine: Eng<'_>, terminal_id: String, data: String) -> R<()> {
    engine.terminal_write(&terminal_id, data.as_bytes()).await
}

#[tauri::command]
pub async fn terminal_resize(engine: Eng<'_>, terminal_id: String, cols: u32, rows: u32) -> R<()> {
    engine.terminal_resize(&terminal_id, cols, rows).await
}

#[tauri::command]
pub async fn terminal_close(engine: Eng<'_>, terminal_id: String) -> R<()> {
    engine.terminal_close(&terminal_id).await
}

// ---------- audit ----------

#[tauri::command]
pub fn audit_query(engine: Eng, filter: Option<AuditFilter>) -> R<Vec<AuditEvent>> {
    engine.audit_query(&filter.unwrap_or_default())
}

#[tauri::command]
pub fn audit_verify(engine: Eng) -> R<VerifyReport> {
    engine.audit_verify()
}

#[tauri::command]
pub fn audit_export(engine: Eng, format: String, path: String) -> R<()> {
    std::fs::write(path, engine.audit_export(&format)?)?;
    Ok(())
}

#[tauri::command]
pub fn stats_state(engine: Eng) -> R<orbital_core::stats::StatsState> {
    engine.stats_state()
}

#[tauri::command]
pub fn set_stats(engine: Eng, enabled: bool) -> R<orbital_core::stats::StatsState> {
    engine.set_stats(enabled)
}

#[tauri::command]
pub fn set_stats_details(engine: Eng, on: bool, name: String) -> R<orbital_core::stats::StatsState> {
    engine.set_stats_details(on, &name)
}

#[tauri::command]
pub async fn send_feedback(engine: Eng<'_>, feedback: orbital_core::stats::Feedback) -> R<()> {
    engine.send_feedback(&feedback).await
}

#[tauri::command]
pub fn feedback_available(engine: Eng) -> bool {
    engine.feedback_available()
}

#[tauri::command]
pub async fn stats_ping(
    engine: Eng<'_>,
    event: orbital_core::stats::StatsEvent,
    minutes: Option<u32>,
    errors: Option<std::collections::BTreeMap<String, u32>>,
    usage: Option<orbital_core::stats::Usage>,
) -> R<bool> {
    Ok(engine
        .stats_ping(event, minutes.unwrap_or(0), errors.unwrap_or_default(), usage.unwrap_or_default())
        .await)
}

/// Save text the UI already shows (a log pane) to a file the user picked in the save dialog.
#[tauri::command]
pub fn save_text(path: String, text: String) -> R<()> {
    std::fs::write(path, text)?;
    Ok(())
}

// ---------- DNS ----------

// ---------- monitoring history over a date range ----------

#[tauri::command]
pub fn metric_history(engine: Eng, profile_id: String, from: i64, to: i64, max: u32) -> R<(i64, Vec<orbital_core::metric_store::Point>)> {
    engine.metric_history(&profile_id, from, to, max)
}

#[tauri::command]
pub fn metric_moment(engine: Eng, profile_id: String, t: i64, within: i64) -> R<Option<orbital_core::metric_store::Moment>> {
    engine.metric_moment(&profile_id, t, within)
}

#[tauri::command]
pub fn disk_history(engine: Eng, profile_id: String, from: i64, to: i64, max: u32) -> R<Vec<orbital_core::metric_store::DiskSeries>> {
    engine.disk_history(&profile_id, from, to, max)
}

#[tauri::command]
pub fn metric_events(engine: Eng, profile_id: String, from: i64, to: i64) -> R<Vec<orbital_core::metric_store::Event>> {
    engine.metric_events(&profile_id, from, to)
}

#[tauri::command]
pub fn import_metric_history(engine: Eng, profile_id: String, points: Vec<orbital_core::metric_store::Point>) -> R<usize> {
    engine.import_metric_history(&profile_id, &points)
}

#[tauri::command]
pub fn uptime_range(engine: Eng, from: i64, to: i64, max: u32) -> R<Vec<orbital_core::uptime::RangeSummary>> {
    engine.uptime_range(from, to, max)
}

// ---------- notifications elsewhere (Telegram, email, the AI agent) ----------

#[tauri::command]
pub fn notify_channels(engine: Eng) -> R<Vec<orbital_core::notify::Channel>> {
    engine.notify_channels()
}

#[tauri::command]
pub fn save_notify_channel(engine: Eng, id: Option<String>, input: orbital_core::notify::ChannelInput) -> R<orbital_core::notify::Channel> {
    engine.save_notify_channel(id.as_deref(), &input)
}

#[tauri::command]
pub fn delete_notify_channel(engine: Eng, id: String) -> R<()> {
    engine.delete_notify_channel(&id)
}

#[tauri::command]
pub async fn test_notify_channel(engine: Eng<'_>, id: String) -> R<()> {
    engine.test_notify_channel(&id).await
}

#[tauri::command]
pub async fn telegram_lookup(engine: Eng<'_>, token: String) -> R<orbital_core::notify::TelegramBot> {
    engine.telegram_lookup(&token).await
}

/// A health alert found by the UI, sent on to the channels that take it.
#[tauri::command]
pub async fn send_alert(
    engine: Eng<'_>,
    alert: orbital_core::notify::Alert,
    skip_channels: Option<Vec<String>>,
) -> R<Vec<orbital_core::notify::SendResult>> {
    Ok(engine.send_alert_skipping(&alert, &skip_channels.unwrap_or_default()).await)
}

#[tauri::command]
pub fn domains(engine: Eng) -> R<Vec<Domain>> {
    engine.domains()
}

#[tauri::command]
pub async fn add_domain(engine: Eng<'_>, input: DomainInput) -> R<Domain> {
    engine.add_domain(&input).await
}

#[tauri::command]
pub fn update_domain(engine: Eng, id: String, input: DomainInput) -> R<Domain> {
    engine.update_domain(&id, &input)
}

#[tauri::command]
pub fn remove_domain(engine: Eng, id: String) -> R<()> {
    engine.remove_domain(&id)
}

#[tauri::command]
pub async fn refresh_domain(engine: Eng<'_>, id: String) -> R<Domain> {
    engine.refresh_domain(&id).await
}

/// Open a saved domain's sign-in page. Only the stored address, never one the page sends.
#[tauri::command]
pub fn open_domain_login(app: tauri::AppHandle, engine: Eng, id: String) -> R<()> {
    use tauri_plugin_opener::OpenerExt;
    let url = engine.domain_login_url(&id)?;
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| orbital_core::Error::Other(e.to_string()))
}

/// Opens a forwarded desktop (VNC or RDP) in this computer's own viewer. Only ever 127.0.0.1.
#[tauri::command]
pub fn open_desktop(app: tauri::AppHandle, port: u16, rdp: bool) -> R<()> {
    use tauri_plugin_opener::OpenerExt;
    let failed = |e: String| orbital_core::Error::Other(format!("No program on this computer opens it: {e}"));
    #[cfg(windows)]
    if rdp {
        // Windows' own client takes no address of the rdp: kind.
        return std::process::Command::new("mstsc.exe")
            .arg(format!("/v:127.0.0.1:{port}"))
            .spawn()
            .map(drop)
            .map_err(|e| failed(e.to_string()));
    }
    let url = if rdp {
        format!("rdp://full%20address=s:127.0.0.1:{port}")
    } else {
        format!("vnc://127.0.0.1:{port}")
    };
    app.opener().open_url(url, None::<&str>).map_err(|e| failed(e.to_string()))
}

/// Cloudflare's own "create a token" page (a fixed address).
#[tauri::command]
pub fn open_cloudflare_tokens(app: tauri::AppHandle) -> R<()> {
    use tauri_plugin_opener::OpenerExt;
    app.opener()
        .open_url(cloudflare::TOKEN_PAGE, None::<&str>)
        .map_err(|e| orbital_core::Error::Other(e.to_string()))
}

#[tauri::command]
pub fn cloudflare_accounts(engine: Eng) -> R<Vec<cloudflare::Account>> {
    engine.cloudflare_accounts()
}

#[tauri::command]
pub async fn add_cloudflare_account(engine: Eng<'_>, name: String, token: String) -> R<cloudflare::Account> {
    let token = orbital_core::secrets::Secret::new(token);
    engine.add_cloudflare_account(&name, &token).await
}

#[tauri::command]
pub async fn remove_cloudflare_account(engine: Eng<'_>, id: String) -> R<()> {
    engine.remove_cloudflare_account(&id).await
}

#[tauri::command]
pub async fn cloudflare_zones(engine: Eng<'_>, account_id: String) -> R<Vec<cloudflare::DnsZone>> {
    engine.cloudflare_zones(&account_id).await
}

#[tauri::command]
pub async fn cloudflare_records(engine: Eng<'_>, account_id: String, zone_id: String) -> R<Vec<cloudflare::DnsRecord>> {
    engine.cloudflare_records(&account_id, &zone_id).await
}

#[tauri::command]
pub async fn create_dns_record(
    engine: Eng<'_>,
    account_id: String,
    zone_id: String,
    zone: String,
    input: cloudflare::RecordInput,
) -> R<cloudflare::DnsRecord> {
    engine.create_dns_record(&account_id, &zone_id, &zone, &input).await
}

#[tauri::command]
pub async fn update_dns_record(
    engine: Eng<'_>,
    account_id: String,
    zone_id: String,
    zone: String,
    record_id: String,
    input: cloudflare::RecordInput,
) -> R<cloudflare::DnsRecord> {
    engine.update_dns_record(&account_id, &zone_id, &zone, &record_id, &input).await
}

#[tauri::command]
pub async fn delete_dns_record(engine: Eng<'_>, account_id: String, zone_id: String, record_id: String, label: String) -> R<()> {
    engine.delete_dns_record(&account_id, &zone_id, &record_id, &label).await
}

#[tauri::command]
pub async fn dns_check(engine: Eng<'_>, name: String, rtype: RecordType, expected: Vec<String>) -> R<DnsCheck> {
    engine.dns_check(&name, rtype, &expected).await
}

#[tauri::command]
pub async fn server_public_addresses(engine: Eng<'_>, session_id: String) -> R<Vec<String>> {
    engine.server_public_addresses(&session_id).await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PointsHere {
    addresses: Vec<String>,
    checks: Vec<DnsCheck>,
}

#[tauri::command]
pub async fn dns_points_here(engine: Eng<'_>, session_id: String, names: Vec<String>) -> R<PointsHere> {
    let (addresses, checks) = engine.dns_points_here(&session_id, &names).await?;
    Ok(PointsHere { addresses, checks })
}

// ---------- uptime checks ----------

/// The page's channel for uptime events (results and alerts); replaced when the page reloads.
#[derive(Default)]
pub struct UptimeWatch(pub std::sync::Mutex<Option<Channel<UptimeEvent>>>);

#[tauri::command]
pub fn uptime_watch(watch: State<'_, UptimeWatch>, on_event: Channel<UptimeEvent>) {
    *watch.0.lock().unwrap_or_else(|p| p.into_inner()) = Some(on_event);
}

#[tauri::command]
pub fn list_uptime(engine: Eng<'_>) -> R<Vec<CheckStatus>> {
    engine.list_uptime()
}

#[tauri::command]
pub fn save_uptime_check(engine: Eng<'_>, id: Option<String>, input: CheckInput) -> R<Check> {
    engine.save_uptime_check(id.as_deref(), input)
}

#[tauri::command]
pub fn set_uptime_paused(engine: Eng<'_>, id: String, paused: bool) -> R<Check> {
    engine.set_uptime_paused(&id, paused)
}

#[tauri::command]
pub fn delete_uptime_check(engine: Eng<'_>, id: String) -> R<()> {
    engine.delete_uptime_check(&id)
}

#[tauri::command]
pub async fn run_uptime_check(engine: Eng<'_>, id: String) -> R<CheckStatus> {
    engine.run_uptime_check(&id).await
}

// ---------- AI agent access ----------

/// The page's channel for changes agents wait to make; replaced when the page reloads.
#[derive(Default)]
pub struct AgentWatch(pub std::sync::Mutex<Option<Channel<Vec<orbital_core::engine::AgentRequest>>>>);

#[tauri::command]
pub fn agent_access_watch(watch: State<'_, AgentWatch>, engine: Eng<'_>, on_event: Channel<Vec<orbital_core::engine::AgentRequest>>) {
    let _ = on_event.send(engine.agent_requests());
    *watch.0.lock().unwrap_or_else(|p| p.into_inner()) = Some(on_event);
}

#[tauri::command]
pub fn agent_access_state(engine: Eng<'_>) -> orbital_core::engine::AgentAccessState {
    engine.agent_access_state()
}

#[tauri::command]
pub async fn set_agent_access(engine: Eng<'_>, enabled: bool) -> R<orbital_core::engine::AgentAccessState> {
    engine.set_agent_access(enabled).await
}

#[tauri::command]
pub fn set_agent_level(
    engine: Eng<'_>,
    profile_id: String,
    level: orbital_core::agent_access::Level,
) -> R<orbital_core::engine::AgentAccessState> {
    engine.set_agent_level(&profile_id, level)
}

#[tauri::command]
pub fn answer_agent_request(engine: Eng<'_>, id: String, approve: bool) -> bool {
    engine.answer_agent_request(&id, approve)
}

// ---------- SSH keys ----------

#[tauri::command]
pub fn local_ssh_keys(engine: Eng) -> Vec<LocalKey> {
    engine.local_ssh_keys()
}

#[tauri::command]
pub async fn generate_security_key(engine: Eng<'_>, name: String, comment: String, pin: Option<String>, verify: bool) -> R<LocalKey> {
    engine.generate_security_key(&name, &comment, pin.as_deref(), verify).await
}

#[tauri::command]
pub fn generate_ssh_key(engine: Eng, name: String, comment: String, passphrase: Option<String>) -> R<LocalKey> {
    engine.generate_ssh_key(&name, &comment, passphrase.as_deref())
}

#[tauri::command]
pub async fn authorized_keys(engine: Eng<'_>, session_id: String) -> R<AuthorizedKeys> {
    engine.authorized_keys(&session_id).await
}

#[tauri::command]
pub async fn add_authorized_key(engine: Eng<'_>, session_id: String, line: String) -> R<AuthorizedKeys> {
    engine.add_authorized_key(&session_id, &line).await
}

#[tauri::command]
pub async fn remove_authorized_key(engine: Eng<'_>, session_id: String, line: String, force: bool) -> R<AuthorizedKeys> {
    engine.remove_authorized_key(&session_id, &line, force).await
}

// ---------- snippets ----------

#[tauri::command]
pub fn snippets(engine: Eng) -> R<Vec<Snippet>> {
    engine.snippets()
}

#[tauri::command]
pub fn save_snippet(engine: Eng, id: Option<String>, input: SnippetInput) -> R<Snippet> {
    engine.save_snippet(id.as_deref(), &input)
}

#[tauri::command]
pub fn delete_snippet(engine: Eng, id: String) -> R<()> {
    engine.delete_snippet(&id)
}

#[tauri::command]
pub fn add_example_snippets(engine: Eng) -> R<Vec<Snippet>> {
    engine.add_example_snippets()
}

#[tauri::command]
pub async fn run_snippet(
    engine: Eng<'_>,
    id: String,
    session_ids: Vec<String>,
    values: HashMap<String, String>,
    with_sudo: Option<bool>,
) -> R<Vec<SnippetRun>> {
    engine.run_snippet(&id, &session_ids, &values, with_sudo.unwrap_or(false)).await
}

/// A system notification for a job that finished while Orbital was in the
/// background. Text only: the UI never puts command output or secrets in it.
/// An open session's details, for a window that shows the same server.
#[tauri::command]
pub async fn session_info(engine: Eng<'_>, session_id: String) -> R<SessionInfo> {
    engine.session_info(&session_id).await
}

/// Which window a new one starts as: an open server (`attach`, a session id),
/// a saved server to connect to (`connect`, a profile id), and optionally on a tab.
fn window_query(attach: Option<&str>, connect: Option<&str>, tab: Option<&str>, page: Option<&str>) -> Result<String, Error> {
    let id_ok = |v: &str| !v.is_empty() && v.len() <= 64 && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    let tab_ok = |v: &str| !v.is_empty() && v.len() <= 64 && v.chars().all(|c| c.is_ascii_alphanumeric() || "-_:".contains(c));
    let mut q = Vec::new();
    for (k, v, ok) in [
        ("attach", attach, id_ok as fn(&str) -> bool),
        ("connect", connect, id_ok),
        ("tab", tab, tab_ok),
        ("page", page, tab_ok),
    ] {
        if let Some(v) = v {
            if !ok(v) {
                return Err(Error::InvalidInput(format!("bad {k} for a new window")));
            }
            q.push(format!("{k}={v}"));
        }
    }
    Ok(q.join("&"))
}

/// Where to put a window dropped at `x, y` (screen points): its title bar
/// under the pointer. Nothing for missing or unreasonable values.
fn window_position(x: Option<f64>, y: Option<f64>) -> Option<(f64, f64)> {
    let (x, y) = (x?, y?);
    let ok = |v: f64| v.is_finite() && (-20_000.0..=20_000.0).contains(&v);
    (ok(x) && ok(y)).then(|| ((x - 160.0).max(0.0), (y - 20.0).max(0.0)))
}

/// Opens another Orbital window, on a server (and tab) or empty. Windows share
/// the engine: an attached window uses the same connection.
// The arguments are the UI's call: one for each thing a window can open with.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub fn open_window(
    app: tauri::AppHandle,
    attach: Option<String>,
    connect: Option<String>,
    tab: Option<String>,
    page: Option<String>,
    title: Option<String>,
    x: Option<f64>,
    y: Option<f64>,
) -> R<()> {
    let mut q = window_query(attach.as_deref(), connect.as_deref(), tab.as_deref(), page.as_deref())?;
    // A window with nothing to show yet is a new, empty Orbital window.
    if q.is_empty() {
        q = "window=1".into();
    }
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
    let label = format!("win-{}", NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
    let url = if q.is_empty() {
        "index.html".to_string()
    } else {
        format!("index.html?{q}")
    };
    let title: String = title
        .unwrap_or_else(|| "Orbital".into())
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect();
    #[allow(unused_mut)]
    let mut b = tauri::WebviewWindowBuilder::new(&app, label, tauri::WebviewUrl::App(url.into()))
        .title(title)
        .inner_size(1240.0, 820.0)
        .min_inner_size(980.0, 620.0);
    // A tab dragged out of a window opens where it was dropped.
    if let Some((x, y)) = window_position(x, y) {
        b = b.position(x, y);
    }
    #[cfg(target_os = "macos")]
    {
        b = b
            .title_bar_style(tauri::TitleBarStyle::Overlay)
            .hidden_title(true)
            .traffic_light_position(tauri::LogicalPosition::new(18.0, 22.0));
    }
    b.build().map_err(|e| Error::Other(format!("couldn't open a window: {e}")))?;
    Ok(())
}

#[cfg(test)]
mod window_tests {
    #[test]
    fn downloads_never_get_a_taken_name() {
        let dir = std::env::temp_dir().join(format!("orbital-names-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "mine").unwrap();
        let names = ["a.txt", "a.txt", ".env", "../x", ".."].map(String::from).to_vec();
        let got = super::free_local_paths(dir.to_string_lossy().into_owned(), names);
        let _ = std::fs::remove_dir_all(&dir);
        let want = ["a 2.txt", "a 3.txt", ".env", ".._x", "file"].map(|n| dir.join(n).to_string_lossy().into_owned());
        assert_eq!(got, want);
    }
    #[test]
    fn window_query_takes_only_ids_and_tab_names() {
        assert_eq!(
            super::window_query(Some("a1b2-c3"), None, Some("tool:docker"), None).unwrap(),
            "attach=a1b2-c3&tab=tool:docker"
        );
        assert_eq!(super::window_query(None, None, None, None).unwrap(), "");
        assert!(super::window_query(Some("x&connect=y"), None, None, None).is_err());
        assert!(super::window_query(None, None, Some("files#<script>"), None).is_err());
        assert_eq!(super::window_query(None, None, None, Some("settings")).unwrap(), "page=settings");
        assert!(super::window_query(None, None, None, Some("a&b")).is_err());
    }

    #[test]
    fn dropped_windows_open_under_the_pointer() {
        assert_eq!(super::window_position(Some(500.0), Some(300.0)), Some((340.0, 280.0)));
        assert_eq!(super::window_position(Some(10.0), Some(5.0)), Some((0.0, 0.0)));
        assert_eq!(super::window_position(None, Some(5.0)), None);
        assert_eq!(super::window_position(Some(f64::NAN), Some(5.0)), None);
        assert_eq!(super::window_position(Some(1e9), Some(5.0)), None);
    }
}

#[tauri::command]
pub fn notify(app: tauri::AppHandle, title: String, body: String) {
    use tauri_plugin_notification::NotificationExt;
    if let Err(e) = app.notification().builder().title(title).body(body).show() {
        tracing::warn!("couldn't show a notification: {e}");
    }
}

#[tauri::command]
pub async fn shell_history(engine: Eng<'_>, session_id: String, root: bool) -> R<Vec<String>> {
    engine.shell_history(&session_id, root).await
}

/// Stop a running job (its id is its progress channel's). False if it already finished.
#[tauri::command]
pub fn cancel_job(id: u32) -> bool {
    progress::cancel(id)
}

#[tauri::command]
pub async fn updates(engine: Eng<'_>, session_id: String) -> R<orbital_core::updates::UpdatesReport> {
    engine.updates(&session_id).await
}

#[tauri::command]
pub async fn refresh_updates(
    engine: Eng<'_>,
    session_id: String,
    progress: Channel<ProgressEvent>,
) -> R<orbital_core::updates::UpdatesReport> {
    progress::run_job(progress.id(), sink(progress), engine.refresh_updates(&session_id)).await
}

#[tauri::command]
pub async fn install_updates(
    engine: Eng<'_>,
    session_id: String,
    packages: Option<Vec<String>>,
    progress: Channel<ProgressEvent>,
) -> R<ExecOutput> {
    progress::run_job(
        progress.id(),
        sink(progress),
        engine.install_some_updates(&session_id, packages.as_deref()),
    )
    .await
}

#[tauri::command]
pub async fn reboot_server(engine: Eng<'_>, session_id: String) -> R<()> {
    engine.reboot(&session_id).await
}

#[tauri::command]
pub async fn terminal_limit(engine: Eng<'_>, session_id: String) -> R<usize> {
    engine.terminal_limit(&session_id).await
}

#[tauri::command]
pub async fn tmux_sessions(engine: Eng<'_>, session_id: String, root: bool) -> R<Vec<orbital_core::terminal::TmuxSession>> {
    engine.tmux_sessions(&session_id, root).await
}

#[tauri::command]
pub async fn tailnet_servers(engine: Eng<'_>) -> R<orbital_core::findservers::Tailnet> {
    engine.tailnet_servers().await
}

#[tauri::command]
pub async fn proxmox_guests(engine: Eng<'_>, session_id: String) -> R<Option<Vec<orbital_core::findservers::FoundServer>>> {
    engine.proxmox_guests(&session_id).await
}

#[tauri::command]
pub async fn ai_setup(engine: Eng<'_>, session_id: String) -> R<orbital_core::aisessions::AiSetup> {
    engine.ai_setup(&session_id).await
}

#[tauri::command]
pub async fn ai_sessions(engine: Eng<'_>, session_id: String) -> R<Vec<orbital_core::aisessions::AiSession>> {
    engine.ai_sessions(&session_id).await
}

#[tauri::command]
pub async fn start_ai_session(
    engine: Eng<'_>,
    session_id: String,
    program: String,
    folder: String,
    task: String,
) -> R<orbital_core::aisessions::AiSession> {
    engine.start_ai_session(&session_id, &program, &folder, &task).await
}

#[tauri::command]
pub async fn stop_ai_session(
    engine: Eng<'_>,
    session_id: String,
    pane: String,
    session: String,
) -> R<Vec<orbital_core::aisessions::AiSession>> {
    engine.stop_ai_session(&session_id, &pane, &session).await
}

#[tauri::command]
pub async fn adopt_terminals(engine: Eng<'_>, old: String, new: String) -> R<Vec<String>> {
    engine.adopt_terminals(&old, &new).await
}

#[tauri::command]
pub async fn tmux_new_window(engine: Eng<'_>, session_id: String, session: String, root: bool) -> R<orbital_core::terminal::TmuxWindow> {
    engine.tmux_new_window(&session_id, &session, root).await
}

#[tauri::command]
pub async fn cleanup_scan(engine: Eng<'_>, session_id: String) -> R<Vec<orbital_core::cleanup::CleanupItem>> {
    engine.cleanup_scan(&session_id).await
}

#[tauri::command]
pub async fn cleanup_run(
    engine: Eng<'_>,
    session_id: String,
    id: String,
    progress: Channel<ProgressEvent>,
) -> R<Vec<orbital_core::cleanup::CleanupItem>> {
    progress::run_job(progress.id(), sink(progress), engine.cleanup_run(&session_id, &id)).await
}

#[tauri::command]
pub async fn stop_process(engine: Eng<'_>, session_id: String, pid: u32, force: bool) -> R<()> {
    engine.stop_process(&session_id, pid, force).await
}

#[tauri::command]
pub async fn agent_status(engine: Eng<'_>, session_id: String) -> R<orbital_core::agent::AgentStatus> {
    engine.agent_status(&session_id).await
}

#[tauri::command]
pub async fn agent_check(engine: Eng<'_>, setup: orbital_core::agent::AgentSetup) -> R<orbital_core::agent::AgentCheck> {
    engine.agent_check(&setup).await
}

#[tauri::command]
pub async fn agent_install(
    engine: Eng<'_>,
    session_id: String,
    setup: orbital_core::agent::AgentSetup,
    progress: Channel<ProgressEvent>,
) -> R<orbital_core::agent::PairCode> {
    progress::run_job(progress.id(), sink(progress), engine.agent_install(&session_id, &setup)).await
}

#[tauri::command]
pub async fn agent_pair_code(engine: Eng<'_>, session_id: String) -> R<orbital_core::agent::PairCode> {
    engine.agent_pair_code(&session_id).await
}

#[tauri::command]
pub async fn agent_update(engine: Eng<'_>, session_id: String, progress: Channel<ProgressEvent>) -> R<()> {
    progress::run_job(progress.id(), sink(progress), engine.agent_update(&session_id)).await
}

#[tauri::command]
pub async fn agent_set_running(engine: Eng<'_>, session_id: String, on: bool) -> R<()> {
    engine.agent_set_running(&session_id, on).await
}

#[tauri::command]
pub async fn agent_set_alerts(engine: Eng<'_>, session_id: String, on: bool) -> R<()> {
    engine.agent_set_alerts(&session_id, on).await
}

#[tauri::command]
pub async fn agent_remove(engine: Eng<'_>, session_id: String) -> R<()> {
    engine.agent_remove(&session_id).await
}

#[tauri::command]
pub async fn agent_models(engine: Eng<'_>, session_id: String) -> R<Vec<orbital_core::agent::AiModel>> {
    engine.agent_models(&session_id).await
}

#[tauri::command]
pub async fn agent_set_model(engine: Eng<'_>, session_id: String, model: String) -> R<()> {
    engine.agent_set_model(&session_id, &model).await
}

#[tauri::command]
pub async fn agent_test(engine: Eng<'_>, session_id: String) -> R<Option<String>> {
    engine.agent_test(&session_id).await
}

#[tauri::command]
pub async fn agent_set_daily(engine: Eng<'_>, session_id: String, time: Option<String>) -> R<()> {
    engine.agent_set_daily(&session_id, time.as_deref()).await
}

// ---------- Server alerts (the watcher on the server) ----------

#[tauri::command]
pub async fn watch_status(engine: Eng<'_>, session_id: String) -> R<orbital_core::watch::WatchStatus> {
    engine.watch_status(&session_id).await
}

#[tauri::command]
pub async fn watch_install(
    engine: Eng<'_>,
    session_id: String,
    setup: orbital_core::watch::WatchSetup,
    progress: Channel<ProgressEvent>,
) -> R<orbital_core::engine::WatchInstalled> {
    progress::run_job(progress.id(), sink(progress), engine.watch_install(&session_id, &setup)).await
}

#[tauri::command]
pub async fn watch_test(engine: Eng<'_>, session_id: String) -> R<bool> {
    engine.watch_test(&session_id).await
}

#[tauri::command]
pub async fn watch_set_active(engine: Eng<'_>, session_id: String, on: bool) -> R<orbital_core::watch::WatchStatus> {
    engine.watch_set_active(&session_id, on).await
}

#[tauri::command]
pub async fn watch_update(engine: Eng<'_>, session_id: String, progress: Channel<ProgressEvent>) -> R<orbital_core::watch::WatchStatus> {
    progress::run_job(progress.id(), sink(progress), engine.watch_update(&session_id)).await
}

/// After an Orbital update: bring this server's watcher up to date if it's older (logged in Activity).
#[tauri::command]
pub async fn watch_auto_update(
    engine: Eng<'_>,
    session_id: String,
    opened: bool,
    progress: Channel<ProgressEvent>,
) -> R<orbital_core::watch::AutoUpdate> {
    progress::run_job(progress.id(), sink(progress), engine.watch_auto_update(&session_id, opened)).await
}

/// The watcher version this Orbital installs (servers running another one get updated).
#[tauri::command]
pub fn watch_latest_version() -> &'static str {
    orbital_core::watch::VERSION
}

/// No connection could be opened to update a server's watcher: logged in Activity.
#[tauri::command]
pub fn watch_update_missed(engine: Eng, profile_id: String, reason: String) -> R<String> {
    engine.watch_update_missed(&profile_id, &reason)
}

#[tauri::command]
pub async fn watch_ignore(engine: Eng<'_>, session_id: String, key: String, ignore: bool) -> R<orbital_core::watch::WatchStatus> {
    engine.watch_ignore(&session_id, &key, ignore).await
}

#[tauri::command]
pub async fn watch_set_daily(engine: Eng<'_>, session_id: String, time: Option<String>) -> R<orbital_core::watch::WatchStatus> {
    engine.watch_set_daily(&session_id, time.as_deref()).await
}

#[tauri::command]
pub async fn watch_remove(engine: Eng<'_>, session_id: String) -> R<()> {
    engine.watch_remove(&session_id).await
}

#[tauri::command]
pub async fn find_files(engine: Eng<'_>, session_id: String, dir: String, query: String) -> R<orbital_core::filetools::FindReport> {
    engine.find_files(&session_id, &dir, &query).await
}

#[tauri::command]
pub async fn search_text(
    engine: Eng<'_>,
    session_id: String,
    dir: String,
    text: String,
    match_case: bool,
) -> R<orbital_core::fileops::TextReport> {
    engine.search_text(&session_id, &dir, &text, match_case).await
}

#[tauri::command]
pub async fn folder_sizes(engine: Eng<'_>, session_id: String, dir: String) -> R<orbital_core::fileops::SizeReport> {
    engine.folder_sizes(&session_id, &dir).await
}

#[tauri::command]
pub async fn peek_file(engine: Eng<'_>, session_id: String, path: String) -> R<orbital_core::fileops::Peek> {
    engine.peek_file(&session_id, &path).await
}

/// Where to save files of these names in a folder on this computer without replacing any.
#[tauri::command]
pub fn free_local_paths(dir: String, names: Vec<String>) -> Vec<String> {
    let dir = std::path::Path::new(&dir);
    let mut taken = std::collections::HashSet::new();
    names
        .iter()
        .map(|name| {
            // A server's file name can hold what has another meaning here.
            let name: String = name
                .chars()
                .map(|c| {
                    if matches!(c, '/' | '\\') || c.is_control() || (cfg!(windows) && "<>:\"|?*".contains(c)) {
                        '_'
                    } else {
                        c
                    }
                })
                .collect();
            let name = if matches!(name.as_str(), "" | "." | "..") {
                "file".to_string()
            } else {
                name
            };
            let (base, ext) = match name.rfind('.') {
                Some(i) if i > 0 => name.split_at(i),
                _ => (name.as_str(), ""),
            };
            (1..)
                .map(|n| dir.join(if n == 1 { name.clone() } else { format!("{base} {n}{ext}") }))
                // Names that differ only in case are one file on most Macs and on Windows.
                .find(|p| p.symlink_metadata().is_err() && taken.insert(p.to_string_lossy().to_lowercase()))
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default()
        })
        .collect()
}

#[tauri::command]
pub async fn move_within(engine: Eng<'_>, session_id: String, from: String, to: String, progress: Channel<ProgressEvent>) -> R<()> {
    progress::run_job(progress.id(), sink(progress), engine.move_within(&session_id, &from, &to)).await
}

#[tauri::command]
pub async fn trash(engine: Eng<'_>, session_id: String, path: String) -> R<orbital_core::trash::TrashRef> {
    engine.trash(&session_id, &path).await
}

#[tauri::command]
pub async fn trash_list(engine: Eng<'_>, session_id: String) -> R<Vec<orbital_core::trash::TrashItem>> {
    engine.trash_list(&session_id).await
}

#[tauri::command]
pub async fn trash_restore(engine: Eng<'_>, session_id: String, item: orbital_core::trash::TrashRef, path: String) -> R<()> {
    engine.trash_restore(&session_id, &item, &path).await
}

#[tauri::command]
pub async fn trash_empty(engine: Eng<'_>, session_id: String, items: Vec<orbital_core::trash::TrashRef>) -> R<()> {
    engine.trash_empty(&session_id, &items).await
}

#[tauri::command]
pub async fn extract_archive(
    engine: Eng<'_>,
    session_id: String,
    archive: String,
    dest: String,
    progress: Channel<ProgressEvent>,
) -> R<()> {
    progress::run_job(progress.id(), sink(progress), engine.extract_archive(&session_id, &archive, &dest)).await
}

#[tauri::command]
pub async fn compress(
    engine: Eng<'_>,
    session_id: String,
    dir: String,
    names: Vec<String>,
    archive: String,
    progress: Channel<ProgressEvent>,
) -> R<()> {
    progress::run_job(progress.id(), sink(progress), engine.compress(&session_id, &dir, &names, &archive)).await
}

#[tauri::command]
pub async fn chown(
    engine: Eng<'_>,
    session_id: String,
    path: String,
    owner: Option<String>,
    group: Option<String>,
    recursive: bool,
    force: bool,
) -> R<()> {
    engine
        .chown(&session_id, &path, owner.as_deref(), group.as_deref(), recursive, force)
        .await
}

#[tauri::command]
pub async fn image_updates(engine: Eng<'_>, session_id: String) -> R<Vec<orbital_core::imageupdates::ImageUpdate>> {
    engine.image_updates(&session_id).await
}

#[tauri::command]
pub async fn docker_version(engine: Eng<'_>, session_id: String) -> R<Option<String>> {
    engine.docker_version(&session_id).await
}

#[tauri::command]
pub async fn website_test(engine: Eng<'_>, session_id: String, domain: String, https: bool) -> R<orbital_core::website::SiteTest> {
    engine.website_test(&session_id, &domain, https).await
}

#[tauri::command]
pub async fn nginx_broken_sites(engine: Eng<'_>, session_id: String) -> R<Vec<orbital_core::website::BrokenSite>> {
    engine.nginx_broken_sites(&session_id).await
}

#[tauri::command]
pub async fn disable_site(engine: Eng<'_>, session_id: String, link: String, progress: Channel<ProgressEvent>) -> R<String> {
    progress::run_job(progress.id(), sink(progress), engine.disable_site(&session_id, &link)).await
}

#[tauri::command]
pub async fn disable_default_site(engine: Eng<'_>, session_id: String, progress: Channel<ProgressEvent>) -> R<String> {
    progress::run_job(progress.id(), sink(progress), engine.disable_default_site(&session_id)).await
}

#[tauri::command]
pub async fn remove_website(
    engine: Eng<'_>,
    session_id: String,
    file: String,
    certificate: Option<String>,
    root: Option<String>,
    progress: Channel<ProgressEvent>,
) -> R<String> {
    progress::run_job(
        progress.id(),
        sink(progress),
        engine.remove_website(&session_id, &file, certificate.as_deref(), root.as_deref()),
    )
    .await
}

#[tauri::command]
pub fn install_options(engine: Eng) -> Vec<orbital_core::install::InstallOption> {
    engine.install_options()
}

#[tauri::command]
pub async fn docker_plugins(engine: Eng<'_>, session_id: String) -> R<orbital_core::install::DockerPlugins> {
    engine.docker_plugins(&session_id).await
}

#[tauri::command]
pub async fn install_docker_plugins(
    engine: Eng<'_>,
    session_id: String,
    progress: Channel<ProgressEvent>,
) -> R<orbital_core::install::DockerPlugins> {
    progress::run_job(progress.id(), sink(progress), engine.install_docker_plugins(&session_id)).await
}

#[tauri::command]
pub async fn install_software(
    engine: Eng<'_>,
    session_id: String,
    id: String,
    force: bool,
    progress: Channel<ProgressEvent>,
) -> R<ExecOutput> {
    progress::run_job(progress.id(), sink(progress), engine.install_software(&session_id, &id, force)).await
}

#[tauri::command]
pub async fn move_preview(
    engine: Eng<'_>,
    session_id: String,
    id: String,
    to: String,
    options: Option<orbital_core::migrate::MoveOptions>,
) -> R<orbital_core::migrate::MovePreview> {
    engine.move_preview(&session_id, &id, &to, &options.unwrap_or_default()).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn move_container(
    engine: Eng<'_>,
    session_id: String,
    id: String,
    to: String,
    mode: orbital_core::migrate::MoveMode,
    force: bool,
    options: Option<orbital_core::migrate::MoveOptions>,
    progress: Channel<ProgressEvent>,
) -> R<orbital_core::migrate::MovePlan> {
    let options = options.unwrap_or_default();
    progress::run_job(
        progress.id(),
        sink(progress),
        engine.move_container(&session_id, &id, &to, mode, force, &options),
    )
    .await
}

#[tauri::command]
pub async fn download_folder(
    engine: Eng<'_>,
    session_id: String,
    remote_path: String,
    local_path: String,
    progress: Channel<ProgressEvent>,
) -> R<u64> {
    progress::run_job(
        progress.id(),
        sink(progress),
        engine.download_folder(&session_id, &remote_path, &PathBuf::from(local_path)),
    )
    .await
}

// ---------- kernel tuning, SSH hardening, security audit, SQL console, recordings ----------

#[tauri::command]
pub async fn kernel_report(engine: Eng<'_>, session_id: String) -> R<orbital_core::kernel::KernelReport> {
    engine.kernel_report(&session_id).await
}

#[tauri::command]
pub async fn kernel_apply(
    engine: Eng<'_>,
    session_id: String,
    values: std::collections::BTreeMap<String, String>,
    progress: Channel<ProgressEvent>,
) -> R<orbital_core::kernel::KernelReport> {
    progress::run_job(progress.id(), sink(progress), engine.kernel_apply(&session_id, &values)).await
}

#[tauri::command]
pub async fn harden_state(engine: Eng<'_>, session_id: String) -> R<orbital_core::harden::HardenState> {
    engine.harden_state(&session_id).await
}

#[tauri::command]
pub async fn harden_ssh(
    engine: Eng<'_>,
    session_id: String,
    choices: std::collections::BTreeMap<String, String>,
    force: bool,
) -> R<orbital_core::harden::HardenResult> {
    engine.harden_ssh(&session_id, &choices, force).await
}

#[tauri::command]
pub async fn security_audit(
    engine: Eng<'_>,
    session_id: String,
    progress: Channel<ProgressEvent>,
) -> R<orbital_core::secaudit::AuditReport> {
    progress::run_job(progress.id(), sink(progress), engine.security_audit(&session_id)).await
}

#[tauri::command]
pub async fn sql_query(
    engine: Eng<'_>,
    session_id: String,
    kind: DbKind,
    container: Option<String>,
    db: String,
    query: String,
    read_only: bool,
) -> R<orbital_core::sqlconsole::SqlResult> {
    engine
        .sql_query(&session_id, kind, container.as_deref(), &db, &query, read_only)
        .await
}

#[tauri::command]
pub fn recordings(engine: Eng) -> R<Vec<orbital_core::recording::RecordingInfo>> {
    engine.recordings()
}

#[tauri::command]
pub fn read_recording(engine: Eng, name: String) -> R<String> {
    engine.read_recording(&name)
}

#[tauri::command]
pub fn delete_recording(engine: Eng, name: String) -> R<()> {
    engine.delete_recording(&name)
}

// ---------- processes, disks, packages, TLS inspector, timers ----------

#[tauri::command]
pub async fn processes(engine: Eng<'_>, session_id: String) -> R<Vec<orbital_core::procs::Proc>> {
    engine.processes(&session_id).await
}

#[tauri::command]
pub async fn process_detail(engine: Eng<'_>, session_id: String, pid: u32) -> R<orbital_core::procs::ProcDetail> {
    engine.process_detail(&session_id, pid).await
}

#[tauri::command]
pub async fn signal_process(engine: Eng<'_>, session_id: String, pid: u32, signal: orbital_core::procs::Signal) -> R<()> {
    engine.signal_process(&session_id, pid, signal).await
}

#[tauri::command]
pub async fn renice_process(engine: Eng<'_>, session_id: String, pid: u32, nice: i32) -> R<()> {
    engine.renice_process(&session_id, pid, nice).await
}

#[tauri::command]
pub async fn compare_folders(
    engine: Eng<'_>,
    a_session_id: String,
    a_dir: String,
    b_session_id: String,
    b_dir: String,
) -> R<orbital_core::foldercompare::FolderDiff> {
    engine.compare_folders(&a_session_id, &a_dir, &b_session_id, &b_dir).await
}

#[tauri::command]
pub async fn compare_servers(engine: Eng<'_>, left: String, right: String) -> R<Vec<orbital_core::compare::Section>> {
    engine.compare_servers(&left, &right).await
}

#[tauri::command]
pub async fn backup_checks(engine: Eng<'_>, session_id: String) -> R<Vec<orbital_core::backupcheck::BackupCheck>> {
    engine.backup_checks(&session_id).await
}

#[tauri::command]
pub async fn set_backup_check_weekly(engine: Eng<'_>, session_id: String, id: String, weekly: bool) -> R<()> {
    engine.set_backup_check_weekly(&session_id, &id, weekly).await
}

#[tauri::command]
pub async fn status_page(engine: Eng<'_>, session_id: String) -> R<orbital_core::statuspage::StatusPage> {
    engine.status_page(&session_id).await
}

#[tauri::command]
pub async fn status_page_save(
    engine: Eng<'_>,
    session_id: String,
    spec: orbital_core::statuspage::StatusSpec,
) -> R<orbital_core::statuspage::StatusPage> {
    engine.status_page_save(&session_id, spec).await
}

#[tauri::command]
pub async fn status_page_remove(engine: Eng<'_>, session_id: String) -> R<()> {
    engine.status_page_remove(&session_id).await
}

#[tauri::command]
pub async fn diagnose_site(engine: Eng<'_>, session_id: String, address: String) -> R<orbital_core::diagnose::Diagnosis> {
    engine.diagnose_site(&session_id, &address).await
}

#[tauri::command]
pub async fn auto_deploy(engine: Eng<'_>, session_id: String, app_id: String) -> R<orbital_core::autodeploy::AutoDeploy> {
    engine.auto_deploy(&session_id, &app_id).await
}

#[tauri::command]
pub async fn auto_deploy_on(
    engine: Eng<'_>,
    session_id: String,
    app_id: String,
    input: orbital_core::autodeploy::AutoDeployInput,
) -> R<orbital_core::autodeploy::AutoDeploy> {
    engine.auto_deploy_on(&session_id, &app_id, input).await
}

#[tauri::command]
pub async fn auto_deploy_off(engine: Eng<'_>, session_id: String, app_id: String) -> R<()> {
    engine.auto_deploy_off(&session_id, &app_id).await
}

#[tauri::command]
pub async fn config_history(engine: Eng<'_>, session_id: String) -> R<orbital_core::confighistory::ConfigHistory> {
    engine.config_history(&session_id).await
}

#[tauri::command]
pub async fn disk_report(engine: Eng<'_>, session_id: String) -> R<orbital_core::disks::DiskReport> {
    engine.disk_report(&session_id).await
}

#[tauri::command]
pub async fn installed_packages(engine: Eng<'_>, session_id: String) -> R<Vec<orbital_core::packages::Package>> {
    engine.installed_packages(&session_id).await
}

#[tauri::command]
pub async fn search_packages(engine: Eng<'_>, session_id: String, term: String) -> R<Vec<orbital_core::packages::Found>> {
    engine.search_packages(&session_id, &term).await
}

#[tauri::command]
pub async fn package_plan(
    engine: Eng<'_>,
    session_id: String,
    name: String,
    action: orbital_core::packages::PkgAction,
) -> R<orbital_core::packages::PkgPlan> {
    engine.package_plan(&session_id, &name, action).await
}

#[tauri::command]
pub async fn package_change(
    engine: Eng<'_>,
    session_id: String,
    name: String,
    action: orbital_core::packages::PkgAction,
    force: bool,
    progress: Channel<ProgressEvent>,
) -> R<ExecOutput> {
    progress::run_job(
        progress.id(),
        sink(progress),
        engine.package_change(&session_id, &name, action, force),
    )
    .await
}

#[tauri::command]
pub async fn tls_inspect(engine: Eng<'_>, host: String, port: u16) -> R<orbital_core::tlsinspect::TlsReport> {
    engine.tls_inspect(&host, port).await
}

#[tauri::command]
pub async fn check_schedule(engine: Eng<'_>, session_id: String, schedule: String) -> R<orbital_core::timers::ScheduleCheck> {
    engine.check_schedule(&session_id, &schedule).await
}

#[tauri::command]
pub async fn create_timer(
    engine: Eng<'_>,
    session_id: String,
    spec: orbital_core::timers::TimerSpec,
    progress: Channel<ProgressEvent>,
) -> R<String> {
    progress::run_job(progress.id(), sink(progress), engine.create_timer(&session_id, &spec)).await
}

#[tauri::command]
pub async fn remove_timer(engine: Eng<'_>, session_id: String, name: String) -> R<()> {
    engine.remove_timer(&session_id, &name).await
}

// ---------- Docker images and volumes ----------

#[tauri::command]
pub async fn docker_storage(engine: Eng<'_>, session_id: String) -> R<orbital_core::images::Storage> {
    engine.docker_storage(&session_id).await
}

#[tauri::command]
pub async fn image_action(
    engine: Eng<'_>,
    session_id: String,
    action: orbital_core::images::ImageAction,
    progress: Channel<ProgressEvent>,
) -> R<orbital_core::engine::ImageResult> {
    progress::run_job(progress.id(), sink(progress), engine.image_action(&session_id, &action)).await
}

#[tauri::command]
pub async fn safe_update_look(engine: Eng<'_>, session_id: String, project: String, service: String) -> R<orbital_core::safeupdate::Look> {
    engine.safe_update_look(&session_id, &project, &service).await
}

#[tauri::command]
pub async fn safe_update_download(
    engine: Eng<'_>,
    session_id: String,
    project: String,
    service: String,
    progress: Channel<ProgressEvent>,
) -> R<orbital_core::safeupdate::Look> {
    progress::run_job(
        progress.id(),
        sink(progress),
        engine.safe_update_download(&session_id, &project, &service),
    )
    .await
}

#[tauri::command]
pub async fn update_notes(
    engine: Eng<'_>,
    image: String,
    from: orbital_core::safeupdate::ImageFacts,
    to: orbital_core::safeupdate::ImageFacts,
) -> R<orbital_core::releasenotes::Notes> {
    Ok(engine.update_notes(&image, &from, &to).await)
}

#[tauri::command]
pub async fn safe_update(
    engine: Eng<'_>,
    session_id: String,
    project: String,
    service: String,
    skip: Vec<String>,
    progress: Channel<ProgressEvent>,
) -> R<orbital_core::safeupdate::SafeUpdate> {
    progress::run_job(
        progress.id(),
        sink(progress),
        engine.safe_update(&session_id, &project, &service, &skip),
    )
    .await
}

#[tauri::command]
pub async fn safe_updates(engine: Eng<'_>, session_id: String) -> R<Vec<orbital_core::safeupdate::SafeUpdate>> {
    engine.safe_updates(&session_id).await
}

#[tauri::command]
pub async fn safe_update_back(
    engine: Eng<'_>,
    session_id: String,
    id: String,
    progress: Channel<ProgressEvent>,
) -> R<orbital_core::safeupdate::SafeUpdate> {
    progress::run_job(progress.id(), sink(progress), engine.safe_update_back(&session_id, &id)).await
}

#[tauri::command]
pub async fn safe_update_forget(engine: Eng<'_>, session_id: String, id: String) -> R<()> {
    engine.safe_update_forget(&session_id, &id).await
}

#[tauri::command]
pub async fn docker_prune(
    engine: Eng<'_>,
    session_id: String,
    choice: orbital_core::images::PruneChoice,
    progress: Channel<ProgressEvent>,
) -> R<orbital_core::engine::PruneResult> {
    progress::run_job(progress.id(), sink(progress), engine.docker_prune(&session_id, &choice)).await
}

#[tauri::command]
pub async fn remove_volume(engine: Eng<'_>, session_id: String, name: String) -> R<orbital_core::images::Storage> {
    engine.remove_volume(&session_id, &name).await
}

// ---------- System: name, time zone, time sync ----------

#[tauri::command]
pub async fn system_settings(engine: Eng<'_>, session_id: String) -> R<orbital_core::system::SystemSettings> {
    engine.system_settings(&session_id).await
}

#[tauri::command]
pub async fn set_hostname(engine: Eng<'_>, session_id: String, name: String) -> R<orbital_core::system::SystemSettings> {
    engine.set_hostname(&session_id, &name).await
}

#[tauri::command]
pub async fn set_timezone(engine: Eng<'_>, session_id: String, timezone: String) -> R<orbital_core::system::SystemSettings> {
    engine.set_timezone(&session_id, &timezone).await
}

#[tauri::command]
pub async fn set_time_sync(engine: Eng<'_>, session_id: String, on: bool) -> R<orbital_core::system::SystemSettings> {
    engine.set_time_sync(&session_id, on).await
}

// ---------- SOCKS proxy ----------

#[tauri::command]
pub async fn open_socks_proxy(engine: Eng<'_>, session_id: String, local_port: Option<u16>, label: Option<String>) -> R<TunnelInfo> {
    engine.open_socks_proxy(&session_id, local_port, label).await
}

// ---------- service limits ----------

#[tauri::command]
pub async fn service_limits(engine: Eng<'_>, session_id: String, unit: String) -> R<orbital_core::limits::LimitsState> {
    engine.service_limits(&session_id, &unit).await
}

#[tauri::command]
pub async fn set_service_limits(
    engine: Eng<'_>,
    session_id: String,
    unit: String,
    limits: orbital_core::limits::Limits,
    restart: bool,
    force: bool,
    progress: Channel<ProgressEvent>,
) -> R<orbital_core::limits::LimitsState> {
    progress::run_job(
        progress.id(),
        sink(progress),
        engine.set_service_limits(&session_id, &unit, &limits, restart, force),
    )
    .await
}

// ---------- container limits, scheduled restart ----------

#[tauri::command]
pub async fn container_limits(engine: Eng<'_>, session_id: String, id: String) -> R<orbital_core::containerlimits::ContainerLimitsState> {
    engine.container_limits(&session_id, &id).await
}

#[tauri::command]
pub async fn set_container_limits(
    engine: Eng<'_>,
    session_id: String,
    id: String,
    limits: orbital_core::containerlimits::ContainerLimits,
) -> R<orbital_core::containerlimits::ContainerLimitsState> {
    engine.set_container_limits(&session_id, &id, &limits).await
}

#[tauri::command]
pub async fn schedule_reboot(
    engine: Eng<'_>,
    session_id: String,
    when: orbital_core::system::RebootWhen,
    message: String,
) -> R<orbital_core::system::SystemSettings> {
    engine.schedule_reboot(&session_id, &when, &message).await
}

#[tauri::command]
pub async fn cancel_reboot(engine: Eng<'_>, session_id: String) -> R<orbital_core::system::SystemSettings> {
    engine.cancel_reboot(&session_id).await
}

// ---------- Explain this ----------

#[tauri::command]
pub async fn ai_settings(engine: Eng<'_>) -> R<Option<orbital_core::explain::AiSettings>> {
    engine.ai_settings()
}

#[tauri::command]
pub async fn ai_models(engine: Eng<'_>) -> R<Vec<orbital_core::agent::AiModel>> {
    engine.ai_models().await
}

#[tauri::command]
pub async fn save_ai_key(
    engine: Eng<'_>,
    provider: orbital_core::agent::Provider,
    key: String,
    model: Option<String>,
) -> R<orbital_core::explain::AiSettings> {
    engine.save_ai_key(provider, &key, model.as_deref()).await
}

#[tauri::command]
pub async fn local_ai_models(engine: Eng<'_>, address: String) -> R<Vec<orbital_core::agent::AiModel>> {
    engine.local_ai_models(&address).await
}

#[tauri::command]
pub async fn save_local_ai(engine: Eng<'_>, address: String, model: Option<String>) -> R<orbital_core::explain::AiSettings> {
    engine.save_local_ai(&address, model.as_deref()).await
}

#[tauri::command]
pub async fn set_ai_model(engine: Eng<'_>, model: String) -> R<orbital_core::explain::AiSettings> {
    engine.set_ai_model(&model)
}

#[tauri::command]
pub async fn remove_ai_key(engine: Eng<'_>) -> R<()> {
    engine.remove_ai_key()
}

/// The text to review before anything is sent.
#[tauri::command]
pub async fn explain_preview(engine: Eng<'_>, subject: orbital_core::explain::Subject) -> R<orbital_core::explain::Prepared> {
    engine.explain_preview(&subject)
}

/// Send the reviewed text; a job, so it can be stopped.
#[tauri::command]
pub async fn explain(engine: Eng<'_>, text: String, progress: Channel<ProgressEvent>) -> R<orbital_core::explain::Explanation> {
    progress::run_job(progress.id(), sink(progress), engine.explain(&text)).await
}

#[tauri::command]
pub async fn key_audit(engine: Eng<'_>, session_id: String) -> R<orbital_core::keyaudit::KeyAudit> {
    engine.key_audit(&session_id).await
}

#[tauri::command]
pub async fn remove_user_key(
    engine: Eng<'_>,
    session_id: String,
    user: String,
    line: String,
    force: bool,
) -> R<orbital_core::keyaudit::KeyAudit> {
    engine.remove_user_key(&session_id, &user, &line, force).await
}

#[tauri::command]
pub async fn package_holds(engine: Eng<'_>, session_id: String) -> R<orbital_core::packages::Holds> {
    engine.package_holds(&session_id).await
}

#[tauri::command]
pub async fn hold_package(engine: Eng<'_>, session_id: String, name: String, hold: bool) -> R<orbital_core::packages::Holds> {
    engine.hold_package(&session_id, &name, hold).await
}

#[tauri::command]
pub async fn host_entries(engine: Eng<'_>, session_id: String) -> R<Vec<orbital_core::system::HostEntry>> {
    engine.host_entries(&session_id).await
}

#[tauri::command]
pub async fn add_host_entry(
    engine: Eng<'_>,
    session_id: String,
    address: String,
    names: String,
) -> R<Vec<orbital_core::system::HostEntry>> {
    engine.add_host_entry(&session_id, &address, &names).await
}

#[tauri::command]
pub async fn remove_host_entry(engine: Eng<'_>, session_id: String, line: String) -> R<Vec<orbital_core::system::HostEntry>> {
    engine.remove_host_entry(&session_id, &line).await
}

#[tauri::command]
pub async fn boot_time(engine: Eng<'_>, session_id: String) -> R<orbital_core::system::BootTime> {
    engine.boot_time(&session_id).await
}
