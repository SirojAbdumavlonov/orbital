//! Keeping Orbital running when its window is closed: the icon in the menu bar
//! (macOS), notification area (Windows) or panel (Linux), and what "Quit" does.
//!
//! The main window's close handler in the UI asks `hide_to_tray` first; it says
//! yes only while there really is an icon to come back from. Quitting from the
//! icon (or ⌘Q) asks in the window first when terminals would be lost.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{TrayIcon, TrayIconBuilder};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow, Wry};

const MAIN: &str = "main";
const OPEN_ID: &str = "orbital-open";
pub const QUIT_ID: &str = "orbital-quit";

/// Open terminals on one server that closing would end, as a window reported them.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Losable {
    name: String,
    n: u32,
}

struct Icon {
    tray: TrayIcon,
    open: MenuItem<Wry>,
    quit: MenuItem<Wry>,
}

#[derive(Default)]
pub struct TrayState {
    enabled: Mutex<bool>,
    icon: Mutex<Option<Icon>>,
    /// By window label.
    terminals: Mutex<HashMap<String, Vec<Losable>>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// Whether the desktop will draw a tray icon. macOS and Windows always do; on
/// Linux it takes a StatusNotifierWatcher (GNOME has none without an extension).
/// When in doubt the answer is no, so closing quits instead of stranding the app.
fn desktop_has_tray() -> bool {
    #[cfg(target_os = "linux")]
    {
        let out = std::process::Command::new("gdbus")
            .args([
                "call",
                "--session",
                "--timeout=2",
                "--dest=org.freedesktop.DBus",
                "--object-path=/org/freedesktop/DBus",
                "--method=org.freedesktop.DBus.NameHasOwner",
                "org.kde.StatusNotifierWatcher",
            ])
            .output();
        out.is_ok_and(|o| o.status.success() && name_has_owner(&String::from_utf8_lossy(&o.stdout)))
    }
    #[cfg(not(target_os = "linux"))]
    true
}

/// gdbus prints a boolean reply as `(true,)`.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
fn name_has_owner(reply: &str) -> bool {
    reply.trim() == "(true,)"
}

fn build(app: &AppHandle, open: &str, quit: &str) -> tauri::Result<Icon> {
    let open = MenuItem::with_id(app, OPEN_ID, open, true, None::<&str>)?;
    let quit = MenuItem::with_id(app, QUIT_ID, quit, true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &quit])?;
    let mut b = TrayIconBuilder::with_id("orbital").tooltip("Orbital").menu(&menu);
    #[cfg(target_os = "macos")]
    {
        b = b
            .icon(tauri::image::Image::from_bytes(include_bytes!("../icons/tray-macos.png"))?)
            .icon_as_template(true);
    }
    #[cfg(not(target_os = "macos"))]
    if let Some(icon) = app.default_window_icon() {
        b = b.icon(icon.clone());
    }
    // Windows: a click opens Orbital, the menu is on the right button. (macOS
    // shows the menu on click, and Linux panels only know the menu.)
    #[cfg(target_os = "windows")]
    {
        use tauri::tray::{MouseButton, MouseButtonState, TrayIconEvent};
        b = b.show_menu_on_left_click(false).on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        });
    }
    Ok(Icon {
        tray: b.build(app)?,
        open,
        quit,
    })
}

/// Shows the main window, wherever it went: hidden, minimised, or closed while
/// other Orbital windows stayed open.
pub fn show_main(app: &AppHandle) {
    let app = app.clone();
    // Not on the caller's stack: creating a window inside an event handler deadlocks on Windows.
    tauri::async_runtime::spawn(async move {
        let window = match app.get_webview_window(MAIN) {
            Some(w) => w,
            None => {
                let Some(config) = app.config().app.windows.first().cloned() else {
                    return;
                };
                match tauri::WebviewWindowBuilder::from_config(&app, &config).and_then(|b| b.build()) {
                    Ok(w) => w,
                    Err(e) => return tracing::error!("couldn't open the main window: {e}"),
                }
            }
        };
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    });
}

/// A real quit, from the icon's menu or ⌘Q. Ends at once when nothing would be
/// lost; otherwise a window asks first and calls `quit_now`.
pub fn request_quit(app: &AppHandle) {
    let lost: Vec<Losable> = lock(&app.state::<TrayState>().terminals).values().flatten().cloned().collect();
    if lost.is_empty() {
        return app.exit(0);
    }
    let window = app.get_webview_window(MAIN).or_else(|| app.webview_windows().into_values().next());
    let Some(window) = window else { return app.exit(0) };
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
    if app.emit_to(window.label(), "quit-requested", lost).is_err() {
        app.exit(0);
    }
}

pub fn menu_event(app: &AppHandle, id: &str) {
    match id {
        OPEN_ID => show_main(app),
        QUIT_ID => request_quit(app),
        _ => {}
    }
}

pub fn window_gone(app: &AppHandle, label: &str) {
    lock(&app.state::<TrayState>().terminals).remove(label);
}

/// The default macOS menu's Quit ends the process without asking anyone, so it
/// is swapped for one that goes through `request_quit`.
#[cfg(target_os = "macos")]
pub fn app_menu(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let menu = Menu::default(app)?;
    if let Some(first) = menu.items()?.first().and_then(|i| i.as_submenu().cloned()) {
        let items = first.items()?;
        if let Some(last) = items.len().checked_sub(1) {
            if items[last].as_predefined_menuitem().is_some() {
                first.remove_at(last)?;
                first.append(&MenuItem::with_id(app, QUIT_ID, "Quit Orbital", true, Some("Cmd+Q"))?)?;
            }
        }
    }
    Ok(menu)
}

/// The setting and the menu's words (in the interface's language), from the UI.
#[tauri::command]
pub fn tray_sync(app: AppHandle, enabled: bool, open: String, quit: String) {
    let handle = app.clone();
    // Tray icons belong to the main thread.
    let _ = app.run_on_main_thread(move || {
        let state = handle.state::<TrayState>();
        *lock(&state.enabled) = enabled;
        let mut icon = lock(&state.icon);
        if let Some(i) = icon.as_ref() {
            let _ = i.open.set_text(&open);
            let _ = i.quit.set_text(&quit);
            let _ = i.tray.set_visible(enabled);
        } else if enabled && desktop_has_tray() {
            // On Linux the icon library is loaded at run time and panics when it isn't installed.
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| build(&handle, &open, &quit))) {
                Ok(Ok(i)) => *icon = Some(i),
                Ok(Err(e)) => tracing::warn!("no tray icon: {e}"),
                Err(_) => tracing::warn!("no tray icon: the system's tray library isn't available"),
            }
        }
        // Turned off from another window while the main one is hidden: bring it back.
        if !enabled {
            if let Some(w) = handle.get_webview_window(MAIN) {
                if !w.is_visible().unwrap_or(true) {
                    show_main(&handle);
                }
            }
        }
    });
}

/// Asked by the main window when it is being closed. True: it is hidden now and
/// must not close. False: close as usual.
#[tauri::command]
pub async fn hide_to_tray(window: WebviewWindow) -> bool {
    let app = window.app_handle();
    let state = app.state::<TrayState>();
    if window.label() != MAIN || !*lock(&state.enabled) || lock(&state.icon).is_none() || !desktop_has_tray() {
        return false;
    }
    // A full-screen window that is hidden leaves an empty black Space behind on macOS.
    #[cfg(target_os = "macos")]
    if window.is_fullscreen().unwrap_or(false) {
        let _ = window.set_fullscreen(false);
        tokio::time::sleep(std::time::Duration::from_millis(900)).await;
    }
    window.hide().is_ok()
}

/// Each window says which of its terminals a quit would end.
#[tauri::command]
pub fn report_terminals(window: WebviewWindow, sessions: Vec<Losable>) {
    let state = window.state::<TrayState>();
    let mut all = lock(&state.terminals);
    if sessions.is_empty() {
        all.remove(window.label());
    } else {
        all.insert(window.label().to_string(), sessions);
    }
}

#[tauri::command]
pub fn quit_now(app: AppHandle) {
    app.exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tray_counts_only_when_the_bus_says_so() {
        assert!(name_has_owner("(true,)\n"));
        assert!(!name_has_owner("(false,)\n"));
        assert!(!name_has_owner(""));
        assert!(!name_has_owner("Error: no session bus"));
    }
}
