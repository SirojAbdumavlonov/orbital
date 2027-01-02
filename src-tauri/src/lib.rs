//! Tauri shell: a thin, typed bridge from the UI to `orbital_core::Engine`.
//! No business logic lives here — everything is in the core crate, tested headless.

mod clipboard;
mod commands;
mod lock;
mod tray;

use orbital_core::db::Database;
use orbital_core::engine::Engine;
use orbital_core::vault::VaultStore;
use std::path::Path;
use std::sync::Arc;
use tauri::Manager;

/// Orbital keeps its data in a hidden folder under Application Support
/// (Finder doesn't show it): the database and the encrypted credentials vault.
/// On Windows it is `%LOCALAPPDATA%\Orbital`: local, not the roaming profile,
/// because the vault's key is tied to this computer. On Linux it is
/// `$XDG_DATA_HOME/orbital` (usually `~/.local/share/orbital`), where the
/// folder is already out of sight and dot-folders are not the convention.
const DATA_DIR: &str = ".orbital";

/// Development builds (`npm run tauri dev`, debug) keep their data beside the
/// installed app's, in a folder of their own (`.orbital-dev`, `orbital-dev`,
/// `Orbital-dev`), so servers added while testing never show up in the real
/// app and the installed app's data is never touched by a test build.
const DEV_BUILD: bool = cfg!(debug_assertions);

/// The data folder for `os` (`std::env::consts::OS`), given the platform's
/// per-user data folder (`data`) and its machine-local one (`local`).
fn data_home(os: &str, data: &Path, local: &Path, dev: bool) -> std::path::PathBuf {
    let suffix = if dev { "-dev" } else { "" };
    match os {
        "windows" => local.join(format!("Orbital{suffix}")),
        "linux" | "freebsd" | "openbsd" | "netbsd" => data.join(format!("orbital{suffix}")),
        _ => data.join(format!("{DATA_DIR}{suffix}")),
    }
}

fn data_dir(app: &tauri::App) -> tauri::Result<std::path::PathBuf> {
    let path = app.path();
    Ok(data_home(
        std::env::consts::OS,
        &path.data_dir()?,
        &path.local_data_dir()?,
        DEV_BUILD,
    ))
}

/// WebKitGTK's DMA-BUF renderer draws a blank or flickering window on many
/// Linux setups (NVIDIA drivers, some Wayland compositors, VMs). Turn it off
/// unless the user chose otherwise; it costs nothing visible for this app.
/// Must run before any thread starts, so `main` calls it first.
pub fn prepare_platform() {
    #[cfg(target_os = "linux")]
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }
}

/// Earlier homes of the database, newest first: Orbital's first data folder,
/// and the folder from when the app was called Outpost.
const OLD_HOMES: &[(&str, &str)] = &[("app.orbital.desktop", "orbital.db"), ("app.outpost.desktop", "outpost.db")];

/// Move the database (servers, trusted host keys, activity log) from an
/// earlier folder into `dir` if `dir` has none yet. Nothing is left behind.
fn move_old_data(dir: &Path) -> std::io::Result<()> {
    let db = dir.join("orbital.db");
    let Some(base) = dir.parent() else { return Ok(()) };
    if db.exists() {
        return Ok(());
    }
    for (folder, name) in OLD_HOMES {
        let old = base.join(folder);
        if !old.join(name).exists() {
            continue;
        }
        std::fs::create_dir_all(dir)?;
        // SQLite in WAL mode keeps recent writes in -wal and -shm; they move with it.
        for suffix in ["", "-wal", "-shm"] {
            let from = old.join(format!("{name}{suffix}"));
            if from.exists() {
                let to = dir.join(format!("orbital.db{suffix}"));
                if std::fs::rename(&from, &to).is_err() {
                    std::fs::copy(&from, &to)?;
                    std::fs::remove_file(&from)?;
                }
            }
        }
        // Remove the old folder if nothing else is in it.
        let _ = std::fs::remove_dir(&old);
        tracing::info!("moved data from {}", old.display());
        return Ok(());
    }
    Ok(())
}

/// Run the uptime checks in the background while the app is open. Going down
/// and coming back show a macOS notification; the page also gets every event
/// (it shows the toast and refreshes).
fn start_uptime(app: tauri::AppHandle, engine: &Arc<Engine>) {
    use orbital_core::uptime::{Change, UptimeEvent};
    use tauri_plugin_notification::NotificationExt;
    engine.set_uptime_listener(move |ev| {
        let note = match &ev {
            UptimeEvent::Changed {
                name,
                change: Change::WentDown,
                error,
                ..
            } => Some((
                format!("{name} is down"),
                error.clone().unwrap_or_else(|| "The check failed.".into()),
            )),
            UptimeEvent::Changed {
                name,
                target,
                change: Change::Recovered,
                ..
            } => Some((format!("{name} is back up"), target.clone())),
            UptimeEvent::CertWarning { name, message, .. } => Some((format!("{name}: certificate expiring"), message.clone())),
            UptimeEvent::Result { .. } => None,
        };
        if let Some((title, body)) = note {
            if let Err(e) = app.notification().builder().title(title).body(body).show() {
                tracing::warn!("couldn't show a notification: {e}");
            }
        }
        let watch = app.state::<commands::UptimeWatch>();
        let ch = watch.0.lock().unwrap_or_else(|p| p.into_inner()).clone();
        if let Some(ch) = ch {
            let _ = ch.send(ev);
        }
    });
    tauri::async_runtime::spawn(engine.clone().run_uptime());
}

/// The door for AI agents, if the user left it on. A change an agent proposes brings
/// the window forward and sends a notification, since the agent waits for the answer.
fn start_agent_access(app: tauri::AppHandle, engine: &Arc<Engine>) {
    use tauri_plugin_notification::NotificationExt;
    let known = std::sync::Mutex::new(std::collections::HashSet::<String>::new());
    engine.set_agent_request_listener(move |list| {
        let fresh: Vec<_> = {
            let mut known = known.lock().unwrap_or_else(|p| p.into_inner());
            let fresh = list.iter().filter(|r| !known.contains(&r.id)).cloned().collect();
            *known = list.iter().map(|r| r.id.clone()).collect();
            fresh
        };
        if let Some(r) = fresh.first() {
            tray::show_main(&app);
            let _ = app
                .notification()
                .builder()
                .title(format!("{} wants to change {}", r.agent, r.server))
                .body(r.reason.clone())
                .show();
        }
        let watch = app.state::<commands::AgentWatch>();
        let ch = watch.0.lock().unwrap_or_else(|p| p.into_inner()).clone();
        if let Some(ch) = ch {
            let _ = ch.send(list);
        }
    });
    let engine = engine.clone();
    tauri::async_runtime::spawn(async move { engine.start_agent_access().await });
}

/// Outside an .app bundle (`npm run tauri dev`), macOS has no icon for the
/// process and shows a blank document in the Dock, ⌘Tab and Mission Control.
/// Give it Orbital's icon. A bundled app already has it from icon.icns.
#[cfg(target_os = "macos")]
fn set_app_icon() {
    use objc2::{AllocAnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::NSData;
    let bundled = std::env::current_exe().is_ok_and(|p| p.to_string_lossy().contains(".app/Contents/MacOS/"));
    let Some(mtm) = MainThreadMarker::new() else { return };
    if bundled {
        return;
    }
    let data = NSData::with_bytes(include_bytes!("../icons/icon.png"));
    if let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) {
        unsafe { NSApplication::sharedApplication(mtm).setApplicationIconImage(Some(&image)) };
    }
}

/// The mouse's back and forward buttons (buttons 3 and 4). WKWebView doesn't
/// pass them to the page reliably, so they are caught here and sent to the
/// UI as a "mouse-nav" event (-1 back, 1 forward); the page then doesn't see
/// them, so they never count twice. Windows and Linux web views deliver them
/// to the page, which handles them itself (lib/navigation.ts).
#[cfg(target_os = "macos")]
fn watch_mouse_buttons(app: tauri::AppHandle) {
    use block2::RcBlock;
    use objc2_app_kit::{NSEvent, NSEventMask};
    use std::ptr::NonNull;
    use tauri::Emitter;
    let block = RcBlock::new(move |ev: NonNull<NSEvent>| -> *mut NSEvent {
        let event = unsafe { ev.as_ref() };
        let dir = match event.buttonNumber() {
            3 => -1,
            4 => 1,
            _ => return ev.as_ptr(),
        };
        if let Some(window) = window_of(&app, event) {
            let _ = app.emit_to(window.as_str(), "mouse-nav", dir);
        }
        std::ptr::null_mut()
    });
    let monitor = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::OtherMouseDown, &block) };
    // The monitor lives as long as the app.
    std::mem::forget(monitor);
}

/// The label of the window an input event happened in.
#[cfg(target_os = "macos")]
fn window_of(app: &tauri::AppHandle, event: &objc2_app_kit::NSEvent) -> Option<String> {
    // Local event monitors run on the main thread.
    let window = event.window(objc2::MainThreadMarker::new()?)?;
    let pointer = objc2::rc::Retained::as_ptr(&window) as *const std::ffi::c_void;
    app.webview_windows()
        .into_iter()
        .find(|(_, w)| w.ns_window().is_ok_and(|p| std::ptr::eq(p as *const std::ffi::c_void, pointer)))
        .map(|(label, _)| label)
}

#[cfg(target_os = "macos")]
#[derive(Clone, serde::Serialize)]
struct Swipe {
    phase: &'static str,
    /// Signed like a web wheel event.
    dx: f64,
    dy: f64,
}

/// A trackpad's scrolling with its phase, for the Back/Forward swipe: the page can't tell the
/// fingers lifting from the coasting that follows. Coasting is left out, and every event goes on
/// to the page as it was.
#[cfg(target_os = "macos")]
fn watch_swipes(app: tauri::AppHandle) {
    use block2::RcBlock;
    use objc2_app_kit::{NSEvent, NSEventMask, NSEventPhase};
    use std::ptr::NonNull;
    use tauri::Emitter;
    let block = RcBlock::new(move |ev: NonNull<NSEvent>| -> *mut NSEvent {
        let event = unsafe { ev.as_ref() };
        if event.momentumPhase() != NSEventPhase::None {
            return ev.as_ptr();
        }
        let phase = event.phase();
        let name = if phase.contains(NSEventPhase::Began) {
            "began"
        } else if phase.contains(NSEventPhase::Changed) {
            "changed"
        } else if phase.contains(NSEventPhase::Ended) {
            "ended"
        } else if phase.contains(NSEventPhase::Cancelled) {
            "cancelled"
        } else if phase == NSEventPhase::None {
            "wheel"
        } else {
            return ev.as_ptr();
        };
        // A mouse wheel counts in lines.
        let scale = if event.hasPreciseScrollingDeltas() { 1.0 } else { 40.0 };
        let swipe = Swipe {
            phase: name,
            dx: -event.scrollingDeltaX() * scale,
            dy: -event.scrollingDeltaY() * scale,
        };
        if let Some(window) = window_of(&app, event) {
            let _ = app.emit_to(window.as_str(), "swipe", swipe);
        }
        ev.as_ptr()
    });
    let monitor = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::ScrollWheel, &block) };
    std::mem::forget(monitor);
}

pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    let mut builder = tauri::Builder::default();
    // First, so a second launch hands over before anything else starts. Development
    // builds share the installed app's identifier and must not hand over to it.
    if !DEV_BUILD || std::env::var_os("ORBITAL_SINGLE_INSTANCE").is_some() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| tray::show_main(app)));
    }
    #[cfg(target_os = "macos")]
    {
        builder = builder.menu(tray::app_menu);
    }
    builder
        .plugin(tauri_plugin_dialog::init())
        // Updates: signed with Orbital's updater key (public half in tauri.conf.json)
        // and fetched from the release's latest.json; the UI asks before installing.
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .manage(commands::UptimeWatch::default())
        .manage(commands::AgentWatch::default())
        .manage(tray::TrayState::default())
        .manage(lock::LockState::default())
        .on_menu_event(|app, event| tray::menu_event(app, event.id().as_ref()))
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::Destroyed = event {
                tray::window_gone(window.app_handle(), window.label());
            }
        })
        .setup(|app| {
            #[cfg(target_os = "macos")]
            set_app_icon();
            #[cfg(target_os = "macos")]
            watch_mouse_buttons(app.handle().clone());
            #[cfg(target_os = "macos")]
            watch_swipes(app.handle().clone());
            // "Touch your security key", shown by components/SecurityKeyTouch.tsx.
            let handle = app.handle().clone();
            orbital_core::securitykey::on_touch(move |what| {
                use tauri::Emitter;
                let _ = handle.emit("security-key", what);
            });
            let dir = data_dir(app)?;
            orbital_core::recording::set_dir(dir.join("recordings"));
            tracing::info!("data folder: {}", dir.display());
            // Only the installed app takes over data from earlier folders; a
            // development build starts with its own, empty one.
            if !DEV_BUILD {
                if let Err(e) = move_old_data(&dir) {
                    tracing::error!("couldn't move data from the old folder: {e}");
                }
            }
            // Saved credentials live in Orbital's own encrypted vault, not the
            // Keychain, so the app never asks for Keychain access.
            let secrets = Arc::new(VaultStore::open(&dir).map_err(|e| e.to_string())?);
            let db = Database::open(&dir.join("orbital.db")).map_err(|e| e.to_string())?;
            #[cfg(target_os = "macos")]
            let engine = Engine::with_presence(Arc::new(db), secrets, Arc::new(orbital_core::presence::LocalAuth));
            #[cfg(not(target_os = "macos"))]
            let engine = Engine::new(Arc::new(db), secrets);
            let engine = Arc::new(engine);
            if let Err(e) = engine.forget_teams() {
                tracing::warn!("couldn't clear the old team data: {e}");
            }
            if let Err(e) = engine.forget_dns_accounts() {
                tracing::warn!("couldn't clear the old DNS accounts: {e}");
            }
            start_uptime(app.handle().clone(), &engine);
            start_agent_access(app.handle().clone(), &engine);
            app.manage(engine);
            app.manage(commands::AiFolder(dir.join("ai")));
            lock::start_watch(app.handle().clone());
            #[cfg(target_os = "macos")]
            lock::watch_screen_lock(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            lock::lock_config,
            lock::lock_activity,
            lock::lock_status,
            lock::lock_now,
            lock::unlock_app,
            tray::tray_sync,
            tray::hide_to_tray,
            tray::report_terminals,
            tray::quit_now,
            commands::list_profiles,
            commands::profile_tags,
            commands::set_profile_tags,
            commands::profile_proxies,
            commands::set_profile_proxy,
            commands::agent_forwards,
            commands::set_agent_forward,
            commands::duplicate_profile,
            commands::credentials,
            commands::save_credential,
            commands::delete_credential,
            commands::credential_links,
            commands::use_credential,
            commands::ai_programs,
            commands::open_ai_program,
            commands::connect_ai_program,
            commands::agent_access_watch,
            commands::agent_access_state,
            commands::set_agent_access,
            commands::set_agent_level,
            commands::answer_agent_request,
            commands::create_profile,
            commands::update_profile,
            commands::delete_profile,
            commands::ssh_config_preview,
            commands::import_ssh_config,
            commands::set_secret,
            commands::has_secret,
            commands::known_hosts,
            commands::reveal_known_hosts,
            commands::forget_host,
            commands::presence_status,
            commands::set_presence_gate,
            commands::connect,
            commands::test_connection,
            commands::ai_settings,
            commands::ai_models,
            commands::save_ai_key,
            commands::local_ai_models,
            commands::save_local_ai,
            commands::set_ai_model,
            commands::remove_ai_key,
            commands::explain_preview,
            commands::explain,
            commands::disconnect,
            commands::list_dir,
            commands::read_file,
            commands::write_file,
            commands::safe_write,
            commands::validator_for,
            commands::list_backups,
            commands::mkdir,
            commands::create_file,
            commands::rename,
            commands::remove,
            commands::chmod,
            commands::upload,
            commands::download,
            commands::copy_between,
            commands::detect_tools,
            commands::nginx_config,
            commands::website_plan,
            commands::create_website,
            commands::listening_ports,
            commands::list_databases,
            commands::cron_report,
            commands::cron_change,
            commands::cron_run,
            commands::cron_record_failures,
            commands::cron_preview,
            commands::list_users,
            commands::create_user,
            commands::sftp_state,
            commands::create_sftp_user,
            commands::remove_sftp_user,
            commands::change_user,
            commands::apache_status,
            commands::apache_site,
            commands::haproxy_status,
            commands::haproxy_server_state,
            commands::backup_database,
            commands::redis_info,
            commands::redis_action,
            commands::redis_settings,
            commands::memcached_info,
            commands::memcached_flush,
            commands::system_info,
            commands::read_backup,
            commands::restore_backup,
            commands::snippets,
            commands::save_snippet,
            commands::delete_snippet,
            commands::add_example_snippets,
            commands::run_snippet,
            commands::local_ssh_keys,
            commands::generate_ssh_key,
            commands::generate_security_key,
            commands::authorized_keys,
            commands::add_authorized_key,
            commands::remove_authorized_key,
            commands::domains,
            commands::add_domain,
            commands::update_domain,
            commands::remove_domain,
            commands::refresh_domain,
            commands::open_domain_login,
            commands::metric_history,
            commands::import_metric_history,
            commands::metric_moment,
            commands::disk_history,
            commands::metric_events,
            commands::uptime_range,
            commands::notify_channels,
            commands::save_notify_channel,
            commands::delete_notify_channel,
            commands::test_notify_channel,
            commands::telegram_lookup,
            commands::send_alert,
            commands::open_cloudflare_tokens,
            commands::cloudflare_accounts,
            commands::add_cloudflare_account,
            commands::remove_cloudflare_account,
            commands::cloudflare_zones,
            commands::cloudflare_records,
            commands::create_dns_record,
            commands::update_dns_record,
            commands::delete_dns_record,
            commands::dns_check,
            commands::server_public_addresses,
            commands::dns_points_here,
            commands::disk_usage,
            commands::process_usage,
            commands::compose_action,
            commands::sshd_report,
            commands::ufw_status,
            commands::ufw_add,
            commands::ufw_update,
            commands::ufw_delete,
            commands::ufw_set_enabled,
            commands::firewalld_status,
            commands::firewalld_add,
            commands::firewalld_remove,
            commands::firewalld_set_enabled,
            commands::fail2ban_status,
            commands::fail2ban_unban,
            commands::fail2ban_ban,
            commands::blocked_addresses,
            commands::block_address,
            commands::unblock_address,
            commands::fail2ban_protection,
            commands::fail2ban_jail_options,
            commands::fail2ban_set_jails,
            commands::fail2ban_protect,
            commands::certbot_status,
            commands::certbot_issue,
            commands::certbot_issue_dns,
            commands::certbot_renew,
            commands::certbot_install,
            commands::certbot_fix_renewal,
            commands::certbot_delete,
            commands::metrics,
            commands::list_services,
            commands::service_detail,
            commands::service_action,
            commands::list_containers,
            commands::container_stats,
            commands::inspect_container,
            commands::container_logs,
            commands::unit_logs,
            commands::net_check,
            commands::move_preview,
            commands::install_options,
            commands::docker_plugins,
            commands::install_docker_plugins,
            commands::website_test,
            commands::remove_website,
            commands::docker_version,
            commands::install_software,
            commands::move_container,
            commands::save_text,
            commands::stats_state,
            commands::set_stats,
            commands::set_stats_details,
            commands::stats_ping,
            commands::send_feedback,
            commands::copy_within,
            commands::failed_units,
            commands::backup_jobs,
            commands::create_service,
            commands::add_swap,
            commands::stacks,
            commands::server_events,
            commands::logins,
            commands::host_log,
            commands::traffic,
            commands::enable_request_logging,
            commands::disable_request_logging,
            commands::capture_domains,
            commands::key_audit,
            commands::remove_user_key,
            commands::package_holds,
            commands::hold_package,
            commands::host_entries,
            commands::add_host_entry,
            commands::remove_host_entry,
            commands::boot_time,
            commands::sudo_rules,
            commands::set_sudo_rule,
            commands::remove_sudo_rule,
            commands::end_session,
            commands::docker_audit,
            commands::auto_updates,
            commands::set_auto_updates,
            commands::net_info,
            commands::connections,
            commands::vpn_tunnels,
            commands::block_port,
            commands::watch_set_limits,
            commands::update_plan,
            commands::search_logs,
            commands::create_stack,
            commands::app_options,
            commands::install_app,
            commands::stack_action,
            commands::remove_service,
            commands::save_backup_job,
            commands::delete_backup_job,
            commands::run_backup,
            commands::restore_scheduled_backup,
            commands::nginx_routes,
            commands::nginx_route_change,
            commands::disable_default_site,
            commands::nginx_broken_sites,
            commands::disable_site,
            commands::clipboard_text,
            commands::clipboard_write,
            commands::clipboard_read,
            commands::feedback_available,
            commands::container_action,
            commands::run_command,
            commands::open_terminal,
            commands::processes,
            commands::process_detail,
            commands::signal_process,
            commands::renice_process,
            commands::disk_report,
            commands::config_history,
            commands::auto_deploy,
            commands::auto_deploy_on,
            commands::auto_deploy_off,
            commands::status_page,
            commands::status_page_save,
            commands::status_page_remove,
            commands::backup_checks,
            commands::test_backup_restore,
            commands::set_backup_check_weekly,
            commands::diagnose_site,
            commands::compare_servers,
            commands::compare_folders,
            commands::installed_packages,
            commands::search_packages,
            commands::package_plan,
            commands::package_change,
            commands::tls_inspect,
            commands::check_schedule,
            commands::create_timer,
            commands::remove_timer,
            commands::kernel_report,
            commands::kernel_apply,
            commands::docker_storage,
            commands::image_action,
            commands::docker_prune,
            commands::remove_volume,
            commands::system_settings,
            commands::set_hostname,
            commands::set_timezone,
            commands::set_time_sync,
            commands::open_socks_proxy,
            commands::service_limits,
            commands::set_service_limits,
            commands::container_limits,
            commands::set_container_limits,
            commands::schedule_reboot,
            commands::cancel_reboot,
            commands::harden_state,
            commands::harden_ssh,
            commands::security_audit,
            commands::sql_query,
            commands::recordings,
            commands::read_recording,
            commands::delete_recording,
            commands::open_tunnel,
            commands::close_tunnel,
            commands::list_tunnels,
            commands::tunnel_check,
            commands::log_files,
            commands::follow_logs,
            commands::stop_logs,
            commands::list_apps,
            commands::save_app,
            commands::delete_app,
            commands::deploy_history,
            commands::deploy_log,
            commands::app_checkout,
            commands::run_deploy,
            commands::project_fetch,
            commands::project_read,
            commands::project_start,
            commands::terminal_write,
            commands::terminal_record,
            commands::set_hide_secrets,
            commands::notes_load,
            commands::notes_save,
            commands::export_data,
            commands::import_data,
            commands::terminal_resize,
            commands::terminal_close,
            commands::audit_query,
            commands::audit_verify,
            commands::audit_export,
            commands::uptime_watch,
            commands::notify,
            commands::session_info,
            commands::open_window,
            commands::cancel_job,
            commands::terminal_limit,
            commands::tmux_sessions,
            commands::open_desktop,
            commands::tailnet_servers,
            commands::proxmox_guests,
            commands::ai_setup,
            commands::ai_sessions,
            commands::start_ai_session,
            commands::stop_ai_session,
            commands::tmux_new_window,
            commands::adopt_terminals,
            commands::cleanup_scan,
            commands::agent_status,
            commands::watch_status,
            commands::watch_install,
            commands::watch_test,
            commands::watch_set_active,
            commands::watch_update,
            commands::watch_auto_update,
            commands::watch_update_missed,
            commands::watch_latest_version,
            commands::watch_remove,
            commands::watch_ignore,
            commands::watch_set_daily,
            commands::agent_check,
            commands::agent_install,
            commands::agent_pair_code,
            commands::agent_update,
            commands::agent_set_running,
            commands::agent_set_alerts,
            commands::agent_remove,
            commands::agent_models,
            commands::agent_set_model,
            commands::agent_test,
            commands::agent_set_daily,
            commands::find_files,
            commands::search_text,
            commands::folder_sizes,
            commands::peek_file,
            commands::move_within,
            commands::trash,
            commands::trash_list,
            commands::trash_restore,
            commands::trash_empty,
            commands::free_local_paths,
            commands::extract_archive,
            commands::compress,
            commands::chown,
            commands::image_updates,
            commands::safe_update_look,
            commands::safe_update_download,
            commands::update_notes,
            commands::safe_update,
            commands::safe_updates,
            commands::safe_update_back,
            commands::safe_update_forget,
            commands::download_folder,
            commands::cleanup_run,
            commands::stop_process,
            commands::updates,
            commands::refresh_updates,
            commands::install_updates,
            commands::reboot_server,
            commands::shell_history,
            commands::list_uptime,
            commands::save_uptime_check,
            commands::set_uptime_paused,
            commands::delete_uptime_check,
            commands::run_uptime_check,
        ])
        .build(tauri::generate_context!())
        .expect("error while running Orbital")
        .run(|_app, _event| {
            if let tauri::RunEvent::Exit = _event {
                if let Some(engine) = _app.try_state::<Arc<Engine>>() {
                    tauri::async_runtime::block_on(engine.end_independent_terminals());
                }
            }
            // A click on the Dock icon brings back a window that was closed to the menu bar.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = _event {
                let hidden = _app.get_webview_window("main").is_some_and(|w| !w.is_visible().unwrap_or(true));
                if hidden || _app.webview_windows().is_empty() {
                    tray::show_main(_app);
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_folder_per_platform() {
        let (data, local) = (Path::new("/data"), Path::new("/local"));
        assert_eq!(data_home("macos", data, local, false), Path::new("/data/.orbital"));
        assert_eq!(data_home("linux", data, local, false), Path::new("/data/orbital"));
        assert_eq!(data_home("windows", data, local, false), Path::new("/local/Orbital"));
        // The old Tauri folders sit beside it on every platform, so moving works there too.
        assert_eq!(data_home("linux", data, local, false).parent(), Some(data));
    }

    #[test]
    fn development_builds_have_their_own_data_folder() {
        let (data, local) = (Path::new("/data"), Path::new("/local"));
        assert_eq!(data_home("macos", data, local, true), Path::new("/data/.orbital-dev"));
        assert_eq!(data_home("linux", data, local, true), Path::new("/data/orbital-dev"));
        assert_eq!(data_home("windows", data, local, true), Path::new("/local/Orbital-dev"));
        for os in ["macos", "linux", "windows"] {
            assert_ne!(data_home(os, data, local, true), data_home(os, data, local, false));
        }
    }

    #[test]
    fn moves_the_newest_old_database_and_leaves_nothing_behind() {
        let root = std::env::temp_dir().join(format!("orbital-move-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let first = root.join("app.orbital.desktop");
        let outpost = root.join("app.outpost.desktop");
        std::fs::create_dir_all(&first).unwrap();
        std::fs::create_dir_all(&outpost).unwrap();
        std::fs::write(first.join("orbital.db"), "newer").unwrap();
        std::fs::write(first.join("orbital.db-wal"), "wal").unwrap();
        std::fs::write(outpost.join("outpost.db"), "older").unwrap();
        let new = root.join(DATA_DIR);

        move_old_data(&new).unwrap();
        assert_eq!(std::fs::read_to_string(new.join("orbital.db")).unwrap(), "newer");
        assert_eq!(std::fs::read_to_string(new.join("orbital.db-wal")).unwrap(), "wal");
        assert!(!first.exists(), "the old folder is gone");

        // Once there is a database, nothing is moved over it.
        move_old_data(&new).unwrap();
        assert_eq!(std::fs::read_to_string(new.join("orbital.db")).unwrap(), "newer");
        assert!(outpost.join("outpost.db").exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
