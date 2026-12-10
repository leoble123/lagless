//! macOS menu bar: a small icon with the link status, Open, Mute and Quit; hiding the Dock icon
//! while the window is closed; and starting at login (a LaunchAgent).

use std::sync::mpsc;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

pub enum Action {
    Open,
    ToggleMute,
    Quit,
}

pub struct Tray {
    _icon: TrayIcon,
    status: MenuItem,
    mute: CheckMenuItem,
    open_id: MenuId,
    mute_id: MenuId,
    quit_id: MenuId,
    rx: mpsc::Receiver<MenuEvent>,
    shown_status: String,
}

impl Tray {
    /// Must run on the main thread once the app is up. `wake` is called (from any thread) when
    /// the menu is used, so the app can react even with no window on screen.
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Option<Self> {
        let status = MenuItem::new("Starting…", false, None);
        let open = MenuItem::new("Open lagless", true, None);
        let mute = CheckMenuItem::new("Mute", true, false, None);
        let quit = MenuItem::new("Quit lagless", true, None);
        let menu = Menu::new();
        menu.append_items(&[&status, &PredefinedMenuItem::separator(), &open, &mute, &PredefinedMenuItem::separator(), &quit]).ok()?;
        let (size, rgba) = icon_pixels();
        let icon = Icon::from_rgba(rgba, size, size).ok()?;
        let tray = TrayIconBuilder::new().with_menu(Box::new(menu)).with_icon_templated(icon).with_tooltip("lagless").build().ok()?;
        let (tx, rx) = mpsc::channel();
        let tx = std::sync::Mutex::new(tx);
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
            let _ = tx.lock().map(|t| t.send(e));
            wake();
        })));
        Some(Tray { _icon: tray, open_id: open.id().clone(), mute_id: mute.id().clone(), quit_id: quit.id().clone(), status, mute, rx, shown_status: String::new() })
    }

    pub fn poll(&self) -> Vec<Action> {
        let mut out = Vec::new();
        while let Ok(e) = self.rx.try_recv() {
            if e.id == self.open_id {
                out.push(Action::Open);
            } else if e.id == self.mute_id {
                out.push(Action::ToggleMute);
            } else if e.id == self.quit_id {
                out.push(Action::Quit);
            }
        }
        out
    }

    pub fn set_status(&mut self, text: &str) {
        if self.shown_status != text {
            self.status.set_text(text);
            self.shown_status = text.to_string();
        }
    }

    pub fn set_muted(&self, muted: bool) {
        self.mute.set_checked(muted);
    }
}

/// A template image (black + alpha; macOS tints it for light/dark menu bars): four rounded
/// bars, like a quiet level meter. 36 px for a sharp 18 pt icon on Retina.
fn icon_pixels() -> (u32, Vec<u8>) {
    const N: u32 = 36;
    let bars: [(f32, f32); 4] = [(8.0, 0.42), (14.0, 0.78), (20.0, 0.58), (26.0, 0.30)];
    let half_w = 1.9f32;
    let mut px = vec![0u8; (N * N * 4) as usize];
    for y in 0..N {
        for x in 0..N {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let mut a = 0f32;
            for (cx, h) in bars {
                let half_h = h * N as f32 / 2.0;
                // Signed distance to a vertical capsule centred at (cx, N/2).
                let dy = ((fy - N as f32 / 2.0).abs() - (half_h - half_w)).max(0.0);
                let d = ((fx - cx).powi(2) + dy * dy).sqrt() - half_w;
                a = a.max((0.5 - d).clamp(0.0, 1.0));
            }
            let i = ((y * N + x) * 4) as usize;
            px[i + 3] = (a * 255.0) as u8;
        }
    }
    (N, px)
}

/// Show or hide the Dock icon (and app switcher entry). Hidden while only the menu bar item is
/// up, like other menu bar apps. Main thread only.
pub fn show_in_dock(show: bool) {
    use std::ffi::{c_char, c_void};
    type Id = *mut c_void;
    #[link(name = "AppKit", kind = "framework")]
    extern "C" {}
    #[link(name = "objc")]
    extern "C" {
        fn objc_getClass(name: *const c_char) -> Id;
        fn sel_registerName(name: *const c_char) -> Id;
        fn objc_msgSend();
    }
    unsafe {
        let msg = objc_msgSend as *const ();
        let send0: extern "C" fn(Id, Id) -> Id = std::mem::transmute(msg);
        let send_isize: extern "C" fn(Id, Id, isize) -> bool = std::mem::transmute(msg);
        let send_bool: extern "C" fn(Id, Id, bool) = std::mem::transmute(msg);
        let app = send0(objc_getClass(c"NSApplication".as_ptr()), sel_registerName(c"sharedApplication".as_ptr()));
        if app.is_null() {
            return;
        }
        // NSApplicationActivationPolicyRegular = 0, Accessory = 1.
        send_isize(app, sel_registerName(c"setActivationPolicy:".as_ptr()), if show { 0 } else { 1 });
        if show {
            send_bool(app, sel_registerName(c"activateIgnoringOtherApps:".as_ptr()), true);
        }
    }
}

const AGENT_LABEL: &str = "app.lagless.Lagless";

fn agent_path() -> Option<std::path::PathBuf> {
    Some(std::path::PathBuf::from(std::env::var_os("HOME")?).join("Library/LaunchAgents").join(format!("{AGENT_LABEL}.plist")))
}

/// The installed app's executable, if we're running from an installed copy (not the disk
/// image or a quarantined Downloads copy, whose path changes every launch).
fn installed_exe() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let s = exe.to_string_lossy();
    let installed = s.contains(".app/Contents/MacOS/") && !s.contains("/AppTranslocation/") && !s.starts_with("/Volumes/");
    installed.then_some(exe)
}

/// Start (quietly, in the menu bar) when you log in, or stop doing so. A per-user LaunchAgent:
/// no admin password, and it follows the app through updates (same path).
pub fn set_launch_at_login(on: bool) -> Result<(), String> {
    let path = agent_path().ok_or("no home folder")?;
    if !on {
        let _ = std::fs::remove_file(&path);
        return Ok(());
    }
    let exe = installed_exe().ok_or("Move lagless into Applications first")?;
    let exe = exe.to_string_lossy().replace('&', "&amp;").replace('<', "&lt;");
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key><string>{AGENT_LABEL}</string>
    <key>ProgramArguments</key>
    <array><string>{exe}</string><string>--background</string></array>
    <key>RunAtLoad</key><true/>
    <key>ProcessType</key><string>Interactive</string>
</dict>
</plist>
"#
    );
    if std::fs::read_to_string(&path).ok().as_deref() == Some(plist.as_str()) {
        return Ok(());
    }
    std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&path, plist).map_err(|e| e.to_string())
}
