//! App lock: the window is covered until the owner proves who they are
//! (Touch ID or the login password), after a time without use, when the
//! computer sleeps or the screen locks, or on request. Connections and
//! terminals keep running behind it; this is a screen lock, not encryption.
//! The state lives here so every window locks and unlocks together.

use orbital_core::engine::Engine;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, State};

pub struct LockState {
    locked: AtomicBool,
    /// Minutes of no input before locking; 0 = never.
    idle_minutes: AtomicU32,
    on_sleep: AtomicBool,
    /// Only true when this computer can verify its owner, so a lock can always be undone.
    can_verify: AtomicBool,
    last_input: Mutex<Instant>,
}

impl Default for LockState {
    fn default() -> Self {
        Self {
            locked: AtomicBool::new(false),
            idle_minutes: AtomicU32::new(0),
            on_sleep: AtomicBool::new(false),
            can_verify: AtomicBool::new(false),
            last_input: Mutex::new(Instant::now()),
        }
    }
}

impl LockState {
    fn enabled(&self) -> bool {
        self.can_verify.load(Ordering::SeqCst) && (self.idle_minutes.load(Ordering::SeqCst) > 0 || self.on_sleep.load(Ordering::SeqCst))
    }
}

/// Lock now (if allowed), tell every window, and write it to the audit log.
pub fn lock(app: &AppHandle, why: &str) {
    let st = app.state::<LockState>();
    if !st.can_verify.load(Ordering::SeqCst) || st.locked.swap(true, Ordering::SeqCst) {
        return;
    }
    if let Some(engine) = app.try_state::<Arc<Engine>>() {
        engine.note_app_locked(why);
    }
    let _ = app.emit("app-lock", true);
}

/// Idle and sleep watching. A tick much later than planned means the computer slept.
pub fn start_watch(app: AppHandle) {
    std::thread::spawn(move || {
        const TICK: Duration = Duration::from_secs(5);
        let mut last = Instant::now();
        loop {
            std::thread::sleep(TICK);
            let now = Instant::now();
            let gap = now.duration_since(last);
            last = now;
            let st = app.state::<LockState>();
            if !st.enabled() {
                continue;
            }
            if gap > TICK * 4 && st.on_sleep.load(Ordering::SeqCst) {
                lock(&app, "sleep");
                continue;
            }
            let minutes = st.idle_minutes.load(Ordering::SeqCst);
            let idle = st.last_input.lock().map(|t| t.elapsed()).unwrap_or_default();
            if minutes > 0 && idle >= Duration::from_secs(u64::from(minutes) * 60) {
                lock(&app, "idle");
            }
        }
    });
}

/// macOS tells the system's other programs when the screen is locked or the
/// screen saver starts; lock with it (when "lock on sleep" is on).
#[cfg(target_os = "macos")]
pub fn watch_screen_lock(app: AppHandle) {
    use block2::RcBlock;
    use objc2_foundation::{NSDistributedNotificationCenter, NSNotification, NSString};
    use std::ptr::NonNull;
    let center = NSDistributedNotificationCenter::defaultCenter();
    for name in ["com.apple.screenIsLocked", "com.apple.screensaver.didstart"] {
        let handle = app.clone();
        let block = RcBlock::new(move |_n: NonNull<NSNotification>| {
            if handle.state::<LockState>().on_sleep.load(Ordering::SeqCst) {
                lock(&handle, "screen lock");
            }
        });
        let token = unsafe { center.addObserverForName_object_queue_usingBlock(Some(&NSString::from_str(name)), None, None, &block) };
        std::mem::forget(token);
    }
}

/// The settings: minutes idle (0 = off), lock on sleep and screen lock, and
/// whether this computer can verify its owner at all.
#[tauri::command]
pub fn lock_config(state: State<LockState>, idle_minutes: u32, on_sleep: bool, can_verify: bool) {
    state.idle_minutes.store(idle_minutes.min(24 * 60), Ordering::SeqCst);
    state.on_sleep.store(on_sleep, Ordering::SeqCst);
    state.can_verify.store(can_verify, Ordering::SeqCst);
    if let Ok(mut t) = state.last_input.lock() {
        *t = Instant::now();
    }
}

/// The user did something in a window (sent at most every few seconds).
#[tauri::command]
pub fn lock_activity(state: State<LockState>) {
    if !state.locked.load(Ordering::SeqCst) {
        if let Ok(mut t) = state.last_input.lock() {
            *t = Instant::now();
        }
    }
}

#[tauri::command]
pub fn lock_status(state: State<LockState>) -> bool {
    state.locked.load(Ordering::SeqCst)
}

#[tauri::command]
pub fn lock_now(app: AppHandle) {
    lock(&app, "by hand");
}

/// Ask the system to verify the owner; only success opens the windows again.
#[tauri::command]
pub async fn unlock_app(app: AppHandle, engine: State<'_, Arc<Engine>>, state: State<'_, LockState>) -> Result<(), orbital_core::Error> {
    engine.unlock_app().await?;
    state.locked.store(false, Ordering::SeqCst);
    if let Ok(mut t) = state.last_input.lock() {
        *t = Instant::now();
    }
    let _ = app.emit("app-lock", false);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locking_needs_a_way_to_unlock() {
        let st = LockState::default();
        st.idle_minutes.store(5, Ordering::SeqCst);
        assert!(!st.enabled(), "no way to verify the owner: never lock");
        st.can_verify.store(true, Ordering::SeqCst);
        assert!(st.enabled());
        st.idle_minutes.store(0, Ordering::SeqCst);
        assert!(!st.enabled());
        st.on_sleep.store(true, Ordering::SeqCst);
        assert!(st.enabled());
    }
}
