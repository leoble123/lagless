//! Desktop app: one window for both ends. Lightweight immediate-mode UI (egui), no web engine.
//! iOS-style look (grouped lists, switches, a pushed settings page). Deliberately quiet: only
//! interactions animate, nothing moves while you listen.

use crate::control::{self, Control};
use crate::engine::{Phase, Shared, Status};
use crate::playout::Volume;
use crate::sender::{CodecChoice, Source};
use crate::update::{self, Updater};
use crate::{receiver, sender};
use cpal::traits::{DeviceTrait, HostTrait};
use eframe::egui::{self, pos2, vec2, Align, Color32, CornerRadius, FontFamily, FontId, Layout, Pos2, Rect, RichText, Sense, Stroke, Ui};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;


#[path = "gui_view.rs"]
mod view;
use view::{alert_overlay, style};
#[cfg(test)]
use view::needs_restart;

// ------------------------------------------------------------------ settings

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    Send,
    Receive,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SourceSel {
    /// What a playback device is playing (None = system default output).
    Loopback(Option<String>),
    Input(Option<String>),
    Tone,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub mode: Mode,
    // receive
    pub out_device: Option<String>,
    pub min_latency: f64,
    pub buffer: u32,
    pub rx_name: String,
    // send
    pub source: SourceSel,
    pub to: String,
    pub quality: CodecChoice,
    pub fec: usize,
    pub frame_ms: f64,
    // mic link (Mac mic -> PC)
    /// Mac side: stream this Mac's mic to the PC.
    pub mic_send: bool,
    pub mic_device: Option<String>,
    /// PC side: play the Mac's mic into a virtual cable.
    pub mic_receive: bool,
    /// None = auto-detect VB-Audio "CABLE Input".
    pub mic_out: Option<String>,
    /// Receiver: forget latency spikes after 4 s instead of 20 s.
    pub lowest_latency: bool,
    /// Send each packet over two links at once when two are available.
    pub multipath: bool,
    /// Windows: drive the audio engine at its minimum period (see boost.rs).
    pub engine_boost: bool,
    /// Bumped when defaults change in a way saved settings should pick up. Field-level default
    /// (0) so files written before it existed get migrated.
    #[serde(default)]
    pub tuning: u32,
    /// PC: receivers (by name) not to stream to. Everything else found gets the audio.
    pub excluded_devices: Vec<String>,
    /// PC: make every device play at the same delay (speakers in one room).
    pub sync_devices: bool,
    /// PC: the Windows volume dial/keys/mute also set the stream's level.
    pub follow_windows_volume: bool,
    /// Mac mic: noise suppression + voice leveling before sending.
    pub voice_focus: bool,
    /// Sound awareness (Mac): listen to the room and flag important sounds.
    pub aware: bool,
    pub aware_categories: Vec<crate::aware::Category>,
    /// 0..1, 0.5 = default thresholds.
    pub aware_sensitivity: f32,
    /// Duck the game and mix the room in for a few seconds after an alert.
    pub aware_hear: bool,
    /// Show the alert on the PC's screen (over the game).
    pub aware_pc: bool,
    /// Also post a macOS notification.
    pub aware_notify: bool,
    /// Volume slider position, 0..1 (see `Volume::slider_to_gain`).
    pub volume: f32,
    pub auto_update: bool,
    /// macOS: start in the menu bar when you log in.
    pub launch_at_login: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            mode: if cfg!(windows) && !cfg!(target_os = "android") { Mode::Send } else { Mode::Receive },
            out_device: None,
            min_latency: 2.0,
            buffer: 32,
            rx_name: String::new(),
            source: if cfg!(windows) { SourceSel::Loopback(None) } else { SourceSel::Input(None) },
            to: String::new(),
            quality: CodecChoice::Auto,
            fec: 1,
            frame_ms: 1.0,
            mic_send: false,
            mic_device: None,
            mic_receive: true,
            mic_out: None,
            lowest_latency: false,
            multipath: true,
            engine_boost: true,
            tuning: 1,
            excluded_devices: Vec::new(),
            sync_devices: false,
            follow_windows_volume: true,
            voice_focus: true,
            aware: false,
            aware_categories: crate::aware::Category::ALL.iter().copied().filter(|c| c.on_by_default()).collect(),
            aware_sensitivity: 0.5,
            aware_hear: true,
            aware_pc: true,
            aware_notify: true,
            volume: 1.0,
            auto_update: true,
            launch_at_login: true,
        }
    }
}

fn settings_path() -> Option<std::path::PathBuf> {
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA").map(std::path::PathBuf::from);
    #[cfg(target_os = "macos")]
    let base = std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join("Library/Application Support"));
    #[cfg(not(any(windows, target_os = "macos")))]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")));
    Some(base?.join("Lagless").join("settings.json"))
}

impl Settings {
    fn load() -> Self {
        settings_path().and_then(|p| std::fs::read_to_string(p).ok()).map(|j| Self::from_json(&j)).unwrap_or_default()
    }

    fn from_json(json: &str) -> Self {
        let mut s: Settings = serde_json::from_str(json).unwrap_or_default();
        // v0.4: the Mac device buffer default went 64 -> 32 frames; move people still on the old default.
        if s.tuning < 1 {
            if s.buffer == 64 {
                s.buffer = 32;
            }
            s.tuning = 1;
        }
        s
    }

    fn save(&self) {
        if let Some(p) = settings_path() {
            let _ = std::fs::create_dir_all(p.parent().unwrap());
            let _ = std::fs::write(p, serde_json::to_string_pretty(self).unwrap_or_default());
        }
    }
}

// ------------------------------------------------------------------ app

struct Engine {
    shared: Arc<Shared>,
    handle: Option<JoinHandle<()>>,
}

type Job = Box<dyn FnOnce(Arc<Shared>) -> anyhow::Result<()> + Send>;

impl Engine {
    fn spawn(name: &str, job: Job, gain: f32, ctx: egui::Context) -> Self {
        let shared = Shared::new();
        shared.volume.set(gain); // before the first sample, so a low setting never blasts
        let waker = ctx.clone();
        shared.set_waker(move || waker.request_repaint());
        let sh = shared.clone();
        let handle = std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                if let Err(e) = job(sh.clone()) {
                    sh.update(|st| st.phase = Phase::Error(format!("{e:#}")));
                }
                ctx.request_repaint();
            })
            .ok();
        Engine { shared, handle }
    }

    fn start(s: &Settings, ctx: egui::Context) -> Self {
        let s = s.clone();
        let vol = s.volume;
        let job: Job = match s.mode {
            Mode::Receive => Box::new(move |sh| {
                receiver::run(
                    receiver::Options {
                        port: crate::protocol::AUDIO_PORT,
                        device: s.out_device.clone(),
                        min_latency_ms: s.min_latency,
                        max_latency_ms: 120.0,
                        buffer_frames: s.buffer,
                        name: Some(s.rx_name.clone()).filter(|n| !n.trim().is_empty()),
                        null_output: std::env::var_os("LAGLESS_NULL_OUTPUT").is_some(),
                        spike_memory_secs: if s.lowest_latency { 4 } else { 20 },
                    },
                    sh,
                )
            }),
            Mode::Send => Box::new(move |sh| {
                let (source, device) = match &s.source {
                    SourceSel::Loopback(d) => (Source::Loopback, d.clone()),
                    SourceSel::Input(d) => (Source::Input, d.clone()),
                    SourceSel::Tone => (Source::Tone, None),
                };
                sender::run(
                    sender::Options {
                        to: Some(s.to.trim().to_string()).filter(|t| !t.is_empty()),
                        port: crate::protocol::AUDIO_PORT,
                        name: None,
                        codec: s.quality,
                        frame_ms: s.frame_ms,
                        redundancy: s.fec,
                        bitrate_kbps: 320,
                        source,
                        device,
                        sim_loss: 0.0,
                        tone_rate: 48000,
                        multipath: s.multipath,
                        engine_boost: s.engine_boost,
                        voice_focus: false,
                        exclude: s.excluded_devices.clone(),
                        sync: s.sync_devices,
                        follow_system_volume: s.follow_windows_volume,
                    },
                    sh,
                )
            }),
        };
        Engine::spawn("engine", job, Volume::slider_to_gain(vol), ctx)
    }

    /// The reverse link: on the Mac (receive mode) send the mic; on the PC (send mode) play it
    /// into a virtual cable that other apps use as their microphone.
    fn start_mic(s: &Settings, ctx: egui::Context) -> Result<Option<Self>, String> {
        let s = s.clone();
        let job: Job = match s.mode {
            Mode::Receive if s.mic_send => Box::new(move |sh| {
                sender::run(
                    sender::Options {
                        to: None,
                        port: crate::protocol::MIC_PORT,
                        name: None,
                        codec: CodecChoice::Auto,
                        frame_ms: 1.0,
                        redundancy: 1,
                        bitrate_kbps: 192,
                        source: if std::env::var_os("LAGLESS_TONE_MIC").is_some() { Source::Tone } else { Source::Input },
                        device: s.mic_device.clone(),
                        sim_loss: 0.0,
                        tone_rate: 48000,
                        multipath: s.multipath,
                        engine_boost: false,
                        voice_focus: s.voice_focus,
                        exclude: Vec::new(),
                        sync: false,
                        follow_system_volume: false,
                    },
                    sh,
                )
            }),
            Mode::Send if s.mic_receive => {
                let out = match s.mic_out.clone().or_else(find_virtual_cable) {
                    Some(o) => o,
                    None => return Err("no virtual cable".into()),
                };
                // Playing the mic into the device we capture would loop it straight back.
                if default_output_name().as_deref() == Some(out.as_str()) {
                    return Err(format!("\"{out}\" is this PC's default output — pick a different default speaker in Windows sound settings"));
                }
                Box::new(move |sh| {
                    receiver::run(
                        receiver::Options {
                            port: crate::protocol::MIC_PORT,
                            device: Some(out),
                            min_latency_ms: 2.0,
                            max_latency_ms: 80.0,
                            buffer_frames: 32,
                            name: Some(format!("{} (mic)", crate::net::hostname())),
                            null_output: std::env::var_os("LAGLESS_NULL_OUTPUT").is_some(),
                            spike_memory_secs: 4, // voice: snappy beats steady
                        },
                        sh,
                    )
                })
            }
            _ => return Ok(None),
        };
        Ok(Some(Engine::spawn("mic", job, 1.0, ctx)))
    }

    fn stop(&mut self) {
        self.shared.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop();
    }
}

/// VB-Audio Virtual Cable's playback side (what apps hear as "CABLE Output").
fn find_virtual_cable() -> Option<String> {
    let host = cpal::default_host();
    let names: Vec<String> = host.output_devices().ok()?.filter_map(|d| d.name().ok()).collect();
    names
        .iter()
        .find(|n| n.to_lowercase().contains("cable input"))
        .or_else(|| names.iter().find(|n| n.to_lowercase().contains("vb-audio")))
        .cloned()
}

fn default_output_name() -> Option<String> {
    cpal::default_host().default_output_device()?.name().ok()
}

const VB_CABLE_URL: &str = "https://vb-audio.com/Cable/";
const RELEASES_URL: &str = "https://github.com/leoble123/lagless/releases/latest";

struct Devices {
    outputs: Vec<String>,
    inputs: Vec<String>,
}

impl Devices {
    fn scan() -> Self {
        let host = cpal::default_host();
        let names = |it: Option<Vec<cpal::Device>>| -> Vec<String> {
            it.unwrap_or_default().iter().filter_map(|d| d.name().ok()).collect()
        };
        Devices {
            outputs: names(host.output_devices().ok().map(|d| d.collect())),
            inputs: names(host.input_devices().ok().map(|d| d.collect())),
        }
    }
}

pub struct App {
    settings: Settings,
    draft: Settings,
    engine: Engine,
    status: Status,
    mic: Option<Engine>,
    mic_status: Status,
    mic_problem: Option<String>,
    devices: Devices,
    updater: Updater,
    show_settings: bool,
    /// Latency shown in the big number; refreshed once a second so it doesn't flicker.
    shown_latency: (f32, f64),
    /// Volume to restore when unmuting via the speaker icon.
    unmute_to: f32,
    toast: Option<(String, f64)>,
    /// Local control API for other apps on this computer (see control.rs).
    control: Option<Arc<Control>>,
    /// Streaming stopped from another app; the window shows a Resume button.
    paused: bool,
    /// Sound awareness listener (Mac, receive mode).
    listener: Option<crate::aware::Listener>,
    /// Latest room alert: (text, shown until). On the Mac it's a banner in the window; on the
    /// PC it's an always-on-top overlay over whatever is fullscreen.
    alert: Option<(String, f64)>,
    fonts_warm: bool,
    details_open: bool,
    /// Last time the stream had audible sound in it (to point out a silent stream).
    last_sound: f64,
    /// Started at login: hide the window on the first frame (menu bar only).
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    start_hidden: bool,
    /// Quit chosen from the menu bar (closing the window otherwise just hides it on the Mac).
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    quitting: bool,
    #[cfg(target_os = "macos")]
    tray: Option<crate::tray::Tray>,
}

impl App {
    fn new(cc: &eframe::CreationContext, background: bool) -> Self {
        style(&cc.egui_ctx);
        let mut settings = Settings::load();
        if cfg!(target_os = "android") {
            settings.mode = Mode::Receive;
            settings.aware = false;
        }
        let engine = Engine::start(&settings, cc.egui_ctx.clone());
        let (mic, mic_problem) = match Engine::start_mic(&settings, cc.egui_ctx.clone()) {
            Ok(m) => (m, None),
            Err(e) => (None, Some(e)),
        };
        let wake = cc.egui_ctx.clone();
        let control = Control::start(settings_path().and_then(|p| p.parent().map(|d| d.to_path_buf())), move || wake.request_repaint());
        let listener = start_listener(&settings, &cc.egui_ctx);
        #[cfg(target_os = "macos")]
        let tray = {
            let wake = cc.egui_ctx.clone();
            crate::tray::Tray::new(move || wake.request_repaint())
        };
        #[cfg(target_os = "macos")]
        if settings.launch_at_login {
            let _ = crate::tray::set_launch_at_login(true); // keeps the login item pointing here
        }
        App {
            start_hidden: background,
            quitting: false,
            #[cfg(target_os = "macos")]
            tray,
            control,
            paused: false,
            listener,
            alert: None,
            fonts_warm: false,
            details_open: false,
            last_sound: 0.0,
            draft: settings.clone(),
            updater: Updater::start(settings.auto_update),
            unmute_to: if settings.volume > 0.0 { settings.volume } else { 0.5 },
            settings,
            engine,
            status: Status::default(),
            mic,
            mic_status: Status::default(),
            mic_problem,
            // Listed when settings open; at startup it would only slow the first frame (and on
            // Android it goes through Java).
            devices: Devices { outputs: Vec::new(), inputs: Vec::new() },
            show_settings: false,
            shown_latency: (0.0, -10.0),
            toast: None,
        }
    }

    fn restart(&mut self, ctx: &egui::Context) {
        self.settings.save();
        self.paused = false;
        self.engine.stop();
        self.engine = Engine::start(&self.settings, ctx.clone());
        self.restart_mic(ctx);
        self.restart_listener(ctx);
    }

    fn restart_listener(&mut self, ctx: &egui::Context) {
        self.settings.save();
        self.listener = None; // Drop stops it
        self.listener = start_listener(&self.settings, ctx);
    }

    /// Route room alerts: Mac (listener) -> banner, notification, PC; PC (network) -> overlay.
    fn pump_alerts(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let mut fresh: Vec<String> = Vec::new();
        if let Some(l) = &self.listener {
            for a in l.take_alerts() {
                if self.settings.aware_pc {
                    self.engine.shared.send_alert(a.text.clone());
                }
                if self.settings.aware_notify {
                    notify(&a.text);
                }
                fresh.push(a.text);
            }
        }
        fresh.extend(self.engine.shared.take_alerts());
        if let Some(text) = fresh.pop() {
            self.alert = Some((text, now + ALERT_SECS));
        }
        if let Some((text, until)) = self.alert.clone() {
            if now >= until {
                self.alert = None;
            } else {
                if self.settings.mode == Mode::Send {
                    alert_overlay(ctx, &text);
                }
                ctx.request_repaint_after(Duration::from_millis(200));
            }
        }
    }

    fn restart_mic(&mut self, ctx: &egui::Context) {
        self.settings.save();
        self.mic = None; // Drop stops it
        self.mic_status = Status::default();
        match Engine::start_mic(&self.settings, ctx.clone()) {
            Ok(m) => {
                self.mic = m;
                self.mic_problem = None;
            }
            Err(e) => self.mic_problem = Some(e),
        }
    }

    fn tick(&mut self, now: f64) {
        self.status = self.engine.shared.snapshot();
        let lv = self.engine.shared.take_levels();
        // Count anything above about -70 dB as sound; give a fresh stream a moment first.
        if lv[0].max(lv[1]) > 3e-4 || self.status.phase != Phase::Streaming {
            self.last_sound = now;
        }
        if let Some(e) = self.engine.shared.take_events().pop() {
            self.toast = Some((e, now));
        }
        if let Some(m) = &self.mic {
            self.mic_status = m.shared.snapshot();
            let _ = m.shared.take_levels();
            if let Some(e) = m.shared.take_events().pop() {
                self.toast = Some((format!("Mic: {e}"), now));
            }
        }
        if now - self.shown_latency.1 >= 1.0 {
            self.shown_latency = (self.status.latency_ms, now);
        }
    }

    /// Apply a command from another app, the same way the matching control in the window would.
    fn apply_command(&mut self, cmd: control::Command, ctx: &egui::Context) {
        match cmd {
            control::Command::Volume(v) => {
                self.settings.volume = v;
                self.apply_volume(true);
            }
            control::Command::Mute(mute) => {
                let muted = self.settings.volume <= 0.0;
                if mute && !muted {
                    self.unmute_to = self.settings.volume;
                    self.settings.volume = 0.0;
                } else if !mute && muted {
                    self.settings.volume = self.unmute_to;
                }
                self.apply_volume(true);
            }
            control::Command::Mic(on) => {
                match self.settings.mode {
                    Mode::Receive => self.settings.mic_send = on,
                    Mode::Send => self.settings.mic_receive = on,
                }
                self.draft.mic_send = self.settings.mic_send;
                self.draft.mic_receive = self.settings.mic_receive;
                self.restart_mic(ctx);
            }
            control::Command::Pause(pause) => self.set_paused(pause, ctx),
        }
    }

    fn set_paused(&mut self, pause: bool, ctx: &egui::Context) {
        if pause == self.paused {
            return;
        }
        self.paused = pause;
        if pause {
            self.engine.stop();
            self.status = Status::default();
        } else {
            self.engine = Engine::start(&self.settings, ctx.clone());
        }
    }

    /// Everything that must keep working with no window on screen.
    fn background_logic(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        self.tick(now);
        self.pump_alerts(ctx);
        if let Some(control) = self.control.clone() {
            for cmd in control.take_commands() {
                self.apply_command(cmd, ctx);
            }
            control.publish(self.control_state(), &self.engine.shared, self.mic.as_ref().map(|m| &m.shared));
        }
        #[cfg(target_os = "macos")]
        self.menu_bar(ctx);
    }

    /// macOS: the window comes and goes; lagless stays in the menu bar.
    #[cfg(target_os = "macos")]
    fn menu_bar(&mut self, ctx: &egui::Context) {
        use egui::ViewportCommand as V;
        if self.tray.is_none() {
            return; // no menu bar item: behave like a normal app
        }
        if std::mem::take(&mut self.start_hidden) {
            ctx.send_viewport_cmd(V::Visible(false));
            crate::tray::show_in_dock(false);
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting {
            ctx.send_viewport_cmd(V::CancelClose);
            ctx.send_viewport_cmd(V::Visible(false));
            crate::tray::show_in_dock(false);
        }
        let actions = self.tray.as_ref().map(|t| t.poll()).unwrap_or_default();
        for a in actions {
            match a {
                crate::tray::Action::Open => {
                    crate::tray::show_in_dock(true);
                    ctx.send_viewport_cmd(V::Visible(true));
                    ctx.send_viewport_cmd(V::Focus);
                }
                crate::tray::Action::ToggleMute => self.apply_command(control::Command::Mute(self.settings.volume > 0.0), ctx),
                crate::tray::Action::Quit => {
                    self.quitting = true;
                    ctx.send_viewport_cmd(V::Close);
                }
            }
        }
        let text = self.menu_status();
        let muted = self.settings.volume <= 0.0;
        if let Some(t) = self.tray.as_mut() {
            t.set_status(&text);
            t.set_muted(muted);
        }
        // Keep the menu's status line fresh while the window is closed.
        ctx.request_repaint_after(Duration::from_secs(1));
    }

    #[cfg(target_os = "macos")]
    fn menu_status(&self) -> String {
        let st = &self.status;
        match &st.phase {
            _ if self.paused => "Paused".into(),
            Phase::Error(_) => "Problem. Open lagless for details.".into(),
            Phase::Streaming if self.shown_latency.0 > 0.0 => format!("Live  ·  {:.0} ms  ·  {}", self.shown_latency.0, st.link.label()),
            Phase::Streaming | Phase::Idle if !st.peer_name.is_empty() => format!("Connected to {}", st.peer_name),
            _ if self.settings.mode == Mode::Send => "Looking for your Mac".into(),
            _ => "Waiting for your PC".into(),
        }
    }

    /// Mac: write or remove the login item to match the setting.
    fn apply_launch_at_login(&mut self, now: f64) {
        #[cfg(target_os = "macos")]
        if let Err(e) = crate::tray::set_launch_at_login(self.settings.launch_at_login) {
            self.toast = Some((format!("Open at login: {e}"), now));
        }
        let _ = now;
    }

    fn shutdown(&mut self) {
        if let Some(c) = &self.control {
            c.shutdown();
        }
        self.listener = None;
        self.mic = None;
        self.engine.stop();
        // Quitting with an update downloaded installs it, so the next launch is the new version.
        if matches!(self.updater.state(), update::State::Ready(_)) {
            let _ = self.updater.apply(false);
        }
    }

    fn control_state(&self) -> control::AppState {
        control::AppState {
            mode: match self.settings.mode {
                Mode::Send => "send",
                Mode::Receive => "receive",
            },
            paused: self.paused,
            volume: self.settings.volume,
            mic_enabled: match self.settings.mode {
                Mode::Send => self.settings.mic_receive,
                Mode::Receive => self.settings.mic_send,
            },
            mic_problem: self.mic_problem.clone(),
        }
    }
}

const ALERT_SECS: f64 = 6.0;

fn start_listener(s: &Settings, ctx: &egui::Context) -> Option<crate::aware::Listener> {
    if s.mode != Mode::Receive || !s.aware {
        return None;
    }
    let wake = ctx.clone();
    Some(crate::aware::Listener::start(
        crate::aware::ListenOptions {
            device: s.mic_device.clone(),
            categories: s.aware_categories.clone(),
            sensitivity: s.aware_sensitivity,
            hear: s.aware_hear,
        },
        move || wake.request_repaint(),
    ))
}

/// macOS notification for a room alert (in the background, never blocks the UI).
fn notify(text: &str) {
    #[cfg(target_os = "macos")]
    {
        let clean: String = text.chars().filter(|c| c.is_alphanumeric() || " -'".contains(*c)).collect();
        let script = format!("display notification \"{clean}\" with title \"lagless\" subtitle \"Heard in the room\"");
        let _ = std::process::Command::new("osascript").args(["-e", &script]).spawn();
    }
    let _ = text;
}

fn app_icon() -> egui::IconData {
    let img = image_from_png(include_bytes!("../assets/icon-256.png"));
    img.unwrap_or_default()
}

fn image_from_png(bytes: &[u8]) -> Option<egui::IconData> {
    eframe::icon_data::from_png_bytes(bytes).ok()
}

pub fn run(background: bool) -> eframe::Result<()> {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("lagless")
            .with_inner_size([380.0, 640.0])
            .with_min_inner_size([340.0, 460.0])
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false)
            .with_icon(Arc::new(app_icon())),
        ..Default::default()
    };
    eframe::run_native("lagless", opts, Box::new(move |cc| Ok(Box::new(App::new(cc, background)))))
}

#[cfg(test)]
mod tests {
    use super::{needs_restart, Settings};

    #[test]
    fn display_only_changes_dont_restart_audio() {
        let a = Settings::default();
        let mut b = a.clone();
        b.volume = 0.2;
        assert!(!needs_restart(&a, &b));
        b.min_latency = 9.0;
        assert!(needs_restart(&a, &b));
    }

    #[test]
    fn migrates_old_buffer_default_only() {
        // Written by v0.3: old default buffer, no `tuning` field.
        let s = Settings::from_json(r#"{"mode":"Receive","buffer":64,"volume":0.4}"#);
        assert_eq!((s.buffer, s.tuning, s.volume), (32, 1, 0.4));
        // A deliberate non-default choice is kept.
        assert_eq!(Settings::from_json(r#"{"buffer":256}"#).buffer, 256);
        // Already migrated: a later choice of 64 sticks.
        assert_eq!(Settings::from_json(r#"{"buffer":64,"tuning":1}"#).buffer, 64);
        // Fresh install.
        assert_eq!(Settings::from_json("").buffer, 32);
    }
}
