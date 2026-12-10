//! The window. Light and quiet: off-white page, white cards with hairline edges, near-black
//! text, one small status dot for color. No gradients, no glow; only interactions animate.

use super::*;

// ------------------------------------------------------------------ palette

pub(super) const BG: Color32 = Color32::from_rgb(244, 244, 242);
const CARD: Color32 = Color32::WHITE;
const LINE: Color32 = Color32::from_rgb(230, 230, 227);
const TRACK: Color32 = Color32::from_rgb(228, 228, 225);
const TEXT: Color32 = Color32::from_rgb(26, 26, 26);
const DIM: Color32 = Color32::from_rgb(118, 118, 122);
const FAINT: Color32 = Color32::from_rgb(166, 166, 169);
/// Primary controls (switch on, slider fill, buttons): ink, not a brand color.
const INK: Color32 = Color32::from_rgb(26, 26, 26);
const LIVE: Color32 = Color32::from_rgb(47, 158, 91);
const WARN: Color32 = Color32::from_rgb(176, 116, 22);
const BAD: Color32 = Color32::from_rgb(194, 65, 58);

/// macOS draws the traffic lights over our content (transparent title bar).
const TOP_INSET: f32 = if cfg!(target_os = "macos") { 26.0 } else { 0.0 };
const PAD: i8 = 18;

impl eframe::App for App {
    /// Runs before every frame and also while the window is hidden or minimized (when something
    /// wakes it), so other apps' commands and the menu bar work with no window on screen.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.background_logic(ctx);
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if !self.fonts_warm {
            warm_fonts(&ctx);
            self.fonts_warm = true;
        }
        let now = ctx.input(|i| i.time);

        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG)).show(ui, |ui| {
            let full = ui.max_rect();
            // Settings slides in from the right; the main page eases out underneath.
            let t = ctx.animate_bool_with_time_and_easing(egui::Id::unique("settings-page"), self.show_settings, 0.28, egui::emath::easing::cubic_out);
            if t < 1.0 {
                let r = full.translate(vec2(-full.width() * 0.15 * t, 0.0));
                let mut page = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt("main-page"));
                page.set_clip_rect(full);
                page.multiply_opacity(1.0 - t);
                self.main_page(&mut page, &ctx);
            }
            if t > 0.0 {
                let r = full.translate(vec2(full.width() * 0.15 * (1.0 - t), 0.0));
                let mut page = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt("settings-page"));
                page.set_clip_rect(full);
                page.multiply_opacity(t);
                self.settings_page(&mut page, &ctx);
            }
            if TOP_INSET > 0.0 {
                let bar = ui.interact(Rect::from_min_size(full.min, vec2(full.width(), TOP_INSET)), egui::Id::unique("titlebar-drag"), Sense::drag());
                if bar.drag_started() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
            }
        });
        self.toast(&ctx, now);
        ctx.request_repaint_after(Duration::from_millis(250));
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.shutdown();
    }

    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        BG.to_normalized_gamma_f32()
    }
}

// ------------------------------------------------------------------ main page

impl App {
    fn main_page(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        egui::ScrollArea::vertical().id_salt("main-scroll").auto_shrink([false, false]).show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin { left: PAD, right: PAD, top: 12 + TOP_INSET as i8, bottom: 20 }).show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
                self.header(ui);
                ui.add_space(18.0);
                if let Some((text, _)) = &self.alert {
                    alert_banner(ui, text);
                    ui.add_space(14.0);
                }
                self.status_block(ui, ctx);
                ui.add_space(18.0);
                self.volume_card(ui);
                ui.add_space(14.0);
                card(ui, "", "", |ui| {
                    self.mic_rows(ui, ctx);
                    if self.settings.mode == Mode::Receive {
                        self.aware_rows(ui, ctx);
                    }
                });
                if self.settings.mode == Mode::Send {
                    self.devices_card(ui);
                }
                self.details_card(ui);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(format!("lagless {}", update::VERSION)).font(reg(11.5)).color(FAINT));
                });
            });
        });
    }

    fn header(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("lagless").font(semi(18.0)).color(TEXT));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_button(ui, Glyph::Gear).on_hover_text("Settings").clicked() {
                    self.open_settings();
                }
                ui.add_space(2.0);
                match self.updater.state() {
                    update::State::Ready(v) => {
                        if pill(ui, "Update", true).on_hover_text(format!("Restart into {v} (or just quit; it installs on exit)")).clicked() {
                            self.engine.stop();
                            match self.updater.apply(true) {
                                Ok(()) => std::process::exit(0),
                                Err(e) => self.toast = Some((format!("Update failed: {e:#}"), ui.input(|i| i.time))),
                            }
                        }
                    }
                    update::State::Available(v) => {
                        if pill(ui, &format!("Get {v}"), true).clicked() {
                            if let Some(url) = self.updater.download_url() {
                                ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                            }
                        }
                    }
                    update::State::Downloading(v) => {
                        ui.label(RichText::new(format!("Getting {v}…")).font(reg(12.0)).color(DIM));
                    }
                    update::State::Failed(e) => {
                        if pill(ui, "Update failed", false).on_hover_text(format!("{e}\n\nClick to download it manually")).clicked() {
                            ui.ctx().open_url(egui::OpenUrl::new_tab(RELEASES_URL));
                        }
                    }
                    _ => {}
                }
            });
        });
    }

    pub(super) fn open_settings(&mut self) {
        self.show_settings = true;
        self.draft = self.settings.clone();
        self.devices = Devices::scan();
    }

    /// State, the latency, and who it's linked to. Fixed height, so nothing jumps around.
    fn status_block(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let st = self.status.clone();
        let sending = self.settings.mode == Mode::Send;
        let w = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(vec2(w, 128.0), Sense::hover());
        let p = ui.painter().clone();
        let x = rect.min.x + 2.0;
        let lat = self.shown_latency.0;
        let peer = (!st.peer_name.is_empty()).then_some(st.peer_name.as_str());
        let now = ctx.input(|i| i.time);

        let (label, dot) = match &st.phase {
            _ if self.paused => ("Paused", FAINT),
            Phase::Error(_) => ("Problem", BAD),
            Phase::Streaming => ("Live", LIVE),
            Phase::Idle => ("Connected", DIM),
            _ => ("Searching", FAINT),
        };
        let link = if peer.is_some() && !self.paused { format!("{label}  ·  {}", st.link.label()) } else { label.to_string() };
        p.circle_filled(pos2(x + 4.0, rect.min.y + 9.0), 3.5, dot);
        let lg = one_line(&p, &link, reg(13.0), DIM, w - 20.0);
        p.galley(pos2(x + 14.0, rect.min.y + 9.0 - lg.size().y / 2.0), lg, DIM);

        match &st.phase {
            Phase::Streaming if !self.paused && lat > 0.0 => {
                let num = one_line(&p, &format!("{lat:.0}"), light(60.0), TEXT, w);
                let ns = num.size();
                let top = rect.min.y + 22.0;
                p.galley(pos2(x - 2.0, top), num, TEXT);
                let unit = one_line(&p, "ms", reg(17.0), DIM, 60.0);
                let us = unit.size();
                p.galley(pos2(x + ns.x + 4.0, top + ns.y - us.y - 12.0), unit, DIM);

                let fmt = match st.codec.as_str() {
                    "pcm24" => format!("24-bit / {} kHz", fmt_khz(st.sample_rate)),
                    "pcm16" => format!("16-bit / {} kHz", fmt_khz(st.sample_rate)),
                    _ => "Opus".into(),
                };
                let who = peer.unwrap_or(if sending { "your Mac" } else { "your PC" });
                // Live but nothing audible: say which end it is, so "no sound" is easy to place.
                let (line, col) = if now - self.last_sound > 2.0 {
                    (if sending { "Sending silence. Check the Windows volume." } else { "The PC is sending silence. Check its volume." }.to_string(), WARN)
                } else if self.settings.volume <= 0.0 {
                    ("Muted here".to_string(), WARN)
                } else {
                    (format!("{} {who}  ·  {fmt}", if sending { "To" } else { "From" }), DIM)
                };
                let l1 = one_line(&p, &line, reg(13.5), col, w);
                p.galley(pos2(x, rect.max.y - 38.0), l1, col);
                if !sending && !st.device_name.is_empty() {
                    let l2 = one_line(&p, &format!("Playing on {}", st.device_name), reg(13.0), FAINT, w);
                    p.galley(pos2(x, rect.max.y - 18.0), l2, FAINT);
                }
            }
            phase => {
                let (head, sub) = match (phase, peer) {
                    _ if self.paused => ("Paused".to_string(), "Stopped from another app".to_string()),
                    (Phase::Error(_), _) => ("Something went wrong".to_string(), String::new()),
                    (Phase::Idle, Some(n)) | (Phase::Streaming, Some(n)) => (n.to_string(), if sending { "Connected. Play something.".into() } else { "Connected. Nothing playing yet.".into() }),
                    _ if sending => ("Looking for your Mac".to_string(), "Open lagless on the Mac, phone or tablet".to_string()),
                    _ => ("Waiting for your PC".to_string(), "Open lagless on the PC".to_string()),
                };
                let err = if let Phase::Error(e) = phase { Some(e.clone()) } else { None };
                let hg = one_line(&p, &head, semi(24.0), TEXT, w);
                let hy = rect.min.y + 30.0;
                let hs = hg.size();
                p.galley(pos2(x, hy), hg, TEXT);
                let (sub, col) = match &err {
                    Some(e) => (e.clone(), BAD),
                    None => (sub, DIM),
                };
                let sg = p.layout(sub, reg(13.5), col, w - 4.0);
                let sy = hy + hs.y + 6.0;
                let ss = sg.size();
                p.galley(pos2(x, sy), sg, col);
                if self.paused || err.is_some() {
                    let label = if self.paused { "Resume" } else { "Try again" };
                    let tg = one_line(&p, label, semi(13.0), Color32::WHITE, 200.0);
                    let r = Rect::from_min_size(pos2(x, (sy + ss.y + 12.0).min(rect.max.y - 30.0)), vec2(tg.size().x + 30.0, 30.0));
                    let resp = ui.interact(r, ui.scope_id().with("status-button"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    p.rect_filled(r, 15.0, if resp.hovered() { INK.gamma_multiply(0.85) } else { INK });
                    p.galley(r.center() - tg.size() / 2.0, tg, Color32::WHITE);
                    if resp.clicked() {
                        if self.paused {
                            self.set_paused(false, ctx);
                        } else {
                            self.restart(ctx);
                        }
                    }
                }
            }
        }
    }

    /// One slim slider in a card. Tap the speaker to mute.
    fn volume_card(&mut self, ui: &mut Ui) {
        let w = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(vec2(w, 52.0), Sense::click_and_drag());
        let p = ui.painter().clone();
        paint_card(&p, rect);
        let icon_zone = rect.min.x + 44.0;
        let (x0, x1) = (rect.min.x + 50.0, rect.max.x - 68.0);
        let mut mute_click = false;
        if let Some(pos) = resp.interact_pointer_pos() {
            if resp.clicked() && pos.x < icon_zone {
                mute_click = true;
            } else if resp.dragged() || resp.clicked() {
                self.settings.volume = ((pos.x - x0) / (x1 - x0)).clamp(0.0, 1.0);
                self.apply_volume(resp.clicked());
            }
        }
        if mute_click {
            if self.settings.volume <= 0.0 {
                self.settings.volume = self.unmute_to;
            } else {
                self.unmute_to = self.settings.volume;
                self.settings.volume = 0.0;
            }
            self.apply_volume(true);
        }
        if resp.drag_stopped() {
            self.settings.save();
        }
        let hover_icon = resp.hovered() && resp.hover_pos().is_some_and(|p| p.x < icon_zone);
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        let v = self.settings.volume;
        let shown = if resp.dragged() { v } else { ui.ctx().animate_value_with_time(resp.id, v, 0.12) };
        let muted = v <= 0.0;
        let cy = rect.center().y;
        glyph(&p, pos2(rect.min.x + 24.0, cy), if muted { Glyph::Muted } else { Glyph::Speaker }, if hover_icon { TEXT } else { DIM }, 0.9);
        paint_slider(&p, x0, x1, cy, shown);
        let g = one_line(&p, &format!("{:.0}%", v * 100.0), reg(13.5), DIM, 60.0);
        p.galley(pos2(rect.max.x - 16.0 - g.size().x, cy - g.size().y / 2.0), g, DIM);
        let _ = resp.on_hover_text(if muted { "Tap the speaker to unmute" } else { "Drag to set the volume. Tap the speaker to mute." });

        let sys = self.status.system_volume.filter(|g| *g < 0.999 && self.settings.mode == Mode::Send);
        if let Some(g) = sys {
            ui.add_space(8.0);
            let txt = if g <= 0.0 { "Windows is muted, so the devices are too".to_string() } else { format!("Also following the Windows volume ({:.0} dB)", 20.0 * g.log10()) };
            caption(ui, &txt);
        }
    }

    /// Push the slider to the running engine immediately; optionally persist.
    pub(super) fn apply_volume(&mut self, save: bool) {
        self.engine.shared.volume.set(Volume::slider_to_gain(self.settings.volume));
        self.draft.volume = self.settings.volume;
        if self.settings.volume > 0.0 {
            self.unmute_to = self.settings.volume;
        }
        if save {
            self.settings.save();
        }
    }

    fn mic_rows(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let mode = self.settings.mode;
        let ms = self.mic_status.clone();
        let needs_cable = mode == Mode::Send && self.settings.mic_receive && self.mic_problem.as_deref() == Some("no virtual cable");
        let running = self.mic.is_some();
        let (title, off_text) = match mode {
            Mode::Receive => ("Send mic to PC", "Use this Mac's mic on the PC"),
            Mode::Send => ("Use Mac mic", "The Mac's mic, as a microphone here"),
        };
        let (text, col, tip): (String, Color32, &str) = match (&ms.phase, running) {
            _ if needs_cable => ("Needs VB-Cable, a free virtual mic".into(), WARN, ""),
            (_, false) => match &self.mic_problem {
                Some(p) => (p.clone(), BAD, ""),
                None => (off_text.into(), DIM, ""),
            },
            (Phase::Error(e), _) => (e.clone(), BAD, ""),
            (Phase::Streaming, _) if mode == Mode::Send => ("On. Pick “CABLE Output” as the mic in Discord, OBS…".into(), DIM, "Choose \"CABLE Output\" as the microphone in Discord, Zoom, OBS…"),
            (Phase::Streaming, _) => (format!("On  ·  {:.0} ms", ms.latency_ms), DIM, "Use headphones on the Mac (or your call app's echo cancellation) to avoid echo."),
            (Phase::Idle, _) if mode == Mode::Receive && ms.capturing => ("Sending, but the PC isn't playing it".into(), WARN, "The Mac mic is working and sending. On the PC: open lagless, check \"Use Mac mic\" is on and VB-Cable is installed; over a direct cable, use Settings → Allow lagless on all networks."),
            (Phase::Idle, _) => ("No mic input".into(), WARN, ""),
            _ => ("Connecting…".into(), DIM, ""),
        };
        let on = match mode {
            Mode::Receive => &mut self.settings.mic_send,
            Mode::Send => &mut self.settings.mic_receive,
        };
        let mut r = row(ui, title, Some((text.as_str(), col)), Trail::Switch(on));
        if !tip.is_empty() {
            r = r.on_hover_text(tip);
        }
        let mut toggled = r.clicked();
        let mic_error = matches!(&ms.phase, Phase::Error(_)) && running;
        if mic_error && cfg!(target_os = "macos") && link_row(ui, "Open Microphone settings").clicked() {
            crate::mic_access::open_settings();
        }
        if needs_cable {
            if link_row(ui, "Get VB-Cable (free)").clicked() {
                ctx.open_url(egui::OpenUrl::new_tab(VB_CABLE_URL));
            }
            if link_row(ui, "Try again").clicked() {
                toggled = true;
            }
        }
        if toggled {
            self.draft.mic_send = self.settings.mic_send;
            self.draft.mic_receive = self.settings.mic_receive;
            self.restart_mic(ctx);
        }
    }

    fn aware_rows(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let problem = self.listener.as_ref().and_then(|l| l.problem());
        let (text, col) = match (&problem, self.settings.aware) {
            (_, false) => ("Doorbells, knocks, alarms while your IEMs are in".to_string(), DIM),
            (Some(p), _) => (p.to_string(), BAD),
            _ if crate::aware::HEAR.active() => ("Letting the room in…".to_string(), DIM),
            _ => ("Listening to the room".to_string(), DIM),
        };
        let r = row(ui, "Sound alerts", Some((text.as_str(), col)), Trail::Switch(&mut self.settings.aware))
            .on_hover_text("Listens to the room through this Mac's mic and tells you about doorbells, knocks, alarms and more while your IEMs are in. Everything stays on this Mac.");
        if problem.is_some() && cfg!(target_os = "macos") && link_row(ui, "Open Microphone settings").clicked() {
            crate::mic_access::open_settings();
        }
        if r.clicked() {
            self.draft.aware = self.settings.aware;
            self.restart_listener(ctx);
        }
    }

    /// Sender: every device getting the audio. Tap one to stop/start streaming to it.
    fn devices_card(&mut self, ui: &mut Ui) {
        let peers = self.status.peers.clone();
        let mut changed = false;
        card(ui, "Devices", "", |ui| {
            if peers.is_empty() && self.settings.excluded_devices.is_empty() {
                row(ui, "Looking for devices…", Some(("Every Mac, phone or tablet running lagless shows up here", DIM)), Trail::None);
            }
            for p in &peers {
                let lat = if p.latency_ms > 0.0 { format!("{:.0} ms", p.latency_ms) } else { "…".into() };
                let q = if p.lossless { "Lossless" } else { "Opus" };
                let (sub, col) = if p.playing { (format!("{}  ·  {q}  ·  {lat}", p.link.label()), DIM) } else { (format!("{}  ·  connecting…", p.link.label()), WARN) };
                let tip = format!(
                    "{} via {}\n{} · round trip {:.2} ms · {:.1}% lost{}\nClick to stop streaming to it",
                    p.addr,
                    p.link_name,
                    p.codec,
                    p.rtt_ms,
                    p.loss_pct,
                    if p.sync_ms > 0.5 { format!("\nwaiting +{:.0} ms to stay in sync", p.sync_ms) } else { String::new() }
                );
                if row(ui, &p.name, Some((sub.as_str(), col)), Trail::Check(true)).on_hover_text(tip).clicked() {
                    self.settings.excluded_devices.push(p.name.clone());
                    changed = true;
                }
            }
            for name in self.settings.excluded_devices.clone() {
                if row(ui, &name, Some(("Not streaming. Click to add.", FAINT)), Trail::Check(false)).clicked() {
                    self.settings.excluded_devices.retain(|n| n != &name);
                    changed = true;
                }
            }
            if peers.len() + self.settings.excluded_devices.len() >= 2 && row(ui, "Play in sync", Some(("Speakers in one room won't echo; faster devices wait a little", DIM)), Trail::Switch(&mut self.settings.sync_devices)).clicked() {
                changed = true;
            }
        });
        if changed {
            *self.engine.shared.exclude.lock().unwrap() = self.settings.excluded_devices.clone();
            self.engine.shared.sync.store(self.settings.sync_devices, std::sync::atomic::Ordering::Relaxed);
            self.draft.excluded_devices = self.settings.excluded_devices.clone();
            self.draft.sync_devices = self.settings.sync_devices;
            self.settings.save();
        }
    }

    fn details_card(&mut self, ui: &mut Ui) {
        let st = self.status.clone();
        let send = self.settings.mode == Mode::Send;
        card(ui, "", "", |ui| {
            if row(ui, "Details", None, Trail::Disclose(self.details_open)).clicked() {
                self.details_open = !self.details_open;
            }
            if !self.details_open {
                return;
            }
            let kv = |ui: &mut Ui, k: &str, v: String| {
                row(ui, k, None, Trail::Value(v));
            };
            let dash = |s: &str| if s.is_empty() { "–".to_string() } else { s.to_string() };
            kv(ui, if send { "Sending to" } else { "From" }, if st.peer_addr.is_empty() { "–".into() } else { format!("{} ({})", st.peer_name, st.peer_addr) });
            kv(ui, "Link", if st.link_name.is_empty() { "–".into() } else { format!("{} · {}", st.link.label(), st.link_name) });
            kv(ui, if send { "Capturing" } else { "Playing on" }, dash(&st.device_name));
            if st.sample_rate > 0 && !st.codec.is_empty() {
                kv(ui, "Format", format!("{} · {} kHz{}", st.codec, fmt_khz(st.sample_rate), if st.lossless { " · lossless" } else { "" }));
            }
            if st.rtt_ms > 0.0 {
                kv(ui, "Round trip", format!("{:.2} ms", st.rtt_ms));
            }
            if st.engine_ms > 0.0 {
                kv(ui, "Windows engine", format!("{:.1} ms (from {:.1})", st.engine_ms, st.engine_default_ms));
            }
            if st.target_ms > 0.0 {
                kv(ui, "Buffer", format!("{:.1} ms (target {:.1})", st.buffer_ms, st.target_ms));
            }
            if st.jitter_ms > 0.0 {
                kv(ui, "Arrival jitter", format!("{:.1} ms", st.jitter_ms));
            }
            kv(ui, "Repaired", st.fixed.to_string());
            kv(ui, "Lost", st.lost.to_string());
            kv(ui, "Rebuffers", st.underruns.to_string());
        });
    }

    /// Fresh events rise from the bottom as a dark capsule, then fade.
    fn toast(&mut self, ctx: &egui::Context, now: f64) {
        let Some((msg, t)) = self.toast.clone().filter(|(_, t)| now - t < 5.0) else { return };
        let a = (1.0 - ((now - t - 4.0).max(0.0) / 1.0)) as f32;
        let rise = egui::emath::easing::cubic_out(((now - t) / 0.25).min(1.0) as f32);
        egui::Area::new(egui::Id::unique("toast"))
            .anchor(egui::Align2::CENTER_BOTTOM, vec2(0.0, -20.0 + 10.0 * (1.0 - rise)))
            .interactable(false)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(INK.gamma_multiply(0.94 * a))
                    .corner_radius(CornerRadius::same(16))
                    .inner_margin(egui::Margin::symmetric(14, 8))
                    .show(ui, |ui| {
                        ui.set_max_width(320.0);
                        ui.label(RichText::new(msg).font(reg(13.0)).color(Color32::WHITE.gamma_multiply(a)));
                    });
            });
        ctx.request_repaint_after(Duration::from_millis(if now - t < 0.25 || now - t > 4.0 { 16 } else { 250 }));
    }
}

// ------------------------------------------------------------------ settings page

impl App {
    fn settings_page(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 8, top: 6 + TOP_INSET as i8, bottom: 4 }).show(ui, |ui| {
            let w = ui.available_width();
            let (rect, _) = ui.allocate_exact_size(vec2(w, 40.0), Sense::hover());
            let p = ui.painter().clone();
            let tg = one_line(&p, "Settings", semi(15.0), TEXT, 200.0);
            p.galley(rect.center() - tg.size() / 2.0, tg, TEXT);
            let link = |id: &str, text: &str, font: FontId, col: Color32, left: bool| -> bool {
                let g = one_line(&p, text, font, col, 120.0);
                let size = g.size() + vec2(20.0, 14.0);
                let r = if left { Rect::from_min_size(pos2(rect.min.x, rect.center().y - size.y / 2.0), size) } else { Rect::from_min_size(pos2(rect.max.x - size.x, rect.center().y - size.y / 2.0), size) };
                let resp = ui.interact(r, ui.scope_id().with(id), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                if resp.hovered() {
                    p.rect_filled(r, 8.0, black(0.05));
                }
                p.galley(r.center() - g.size() / 2.0, g, col);
                resp.clicked()
            };
            if link("cancel", "Cancel", reg(14.5), DIM, true) {
                self.show_settings = false;
            }
            if link("done", "Done", semi(14.5), TEXT, false) {
                let before = self.settings.clone();
                // The main page's live controls (volume, mic, devices) may have moved meanwhile.
                self.draft.volume = self.settings.volume;
                self.settings = self.draft.clone();
                self.show_settings = false;
                self.apply_launch_at_login(ctx.input(|i| i.time));
                if needs_restart(&before, &self.settings) {
                    self.restart(ctx);
                } else {
                    self.settings.save();
                }
            }
        });
        egui::ScrollArea::vertical().id_salt("settings-scroll").auto_shrink([false, false]).show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin { left: PAD, right: PAD, top: 8, bottom: 24 }).show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
                self.settings_groups(ui, ctx);
            });
        });
    }

    fn settings_groups(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let _ = ctx;
        let d = &mut self.draft;
        let devices = &self.devices;
        if !cfg!(target_os = "android") {
            card(ui, "This computer", "", |ui| {
                seg_row(ui, "mode", &mut d.mode, &[(Mode::Send, "Send audio"), (Mode::Receive, "Receive audio")]);
            });
        }
        #[cfg(target_os = "macos")]
        card(ui, "Menu bar", "lagless lives in the menu bar. Closing the window keeps the audio running; Quit is in the menu.", |ui| {
            row(ui, "Open at login", Some(("Starts quietly in the menu bar, ready for the PC", DIM)), Trail::Switch(&mut d.launch_at_login));
        });
        match d.mode {
            Mode::Receive => {
                card(ui, "Output", "", |ui| {
                    let label = d.out_device.clone().unwrap_or_else(|| "System default".into());
                    combo_row(ui, "Play on", "out", label, |ui| {
                        ui.selectable_value(&mut d.out_device, None, "System default");
                        for n in &devices.outputs {
                            ui.selectable_value(&mut d.out_device, Some(n.clone()), n);
                        }
                    });
                });
                card(ui, "Latency", "Lower means less delay. Raise these if you hear crackles.", |ui| {
                    slider_row(ui, "Minimum buffer", &format!("{:.1} ms", d.min_latency), &mut d.min_latency, 0.0..=40.0, 0.5);
                    seg_row_titled(ui, "Device buffer (frames)", "buf", &mut d.buffer, &[(16, "16"), (32, "32"), (64, "64"), (128, "128"), (256, "256")]);
                    row(ui, "Lowest latency", Some(("Forgets network hiccups after about 4 s instead of 20 s. May glitch more.", DIM)), Trail::Switch(&mut d.lowest_latency));
                });
                card(ui, "Microphone", "Voice focus keeps voices, removes keyboard, fan and room noise, and evens out your level. Adds about 20 ms to the mic only.", |ui| {
                    let label = d.mic_device.clone().unwrap_or_else(|| "System default".into());
                    combo_row(ui, "Mic", "mic", label, |ui| {
                        ui.selectable_value(&mut d.mic_device, None, "System default");
                        for n in &devices.inputs {
                            ui.selectable_value(&mut d.mic_device, Some(n.clone()), n);
                        }
                    });
                    row(ui, "Voice focus", None, Trail::Switch(&mut d.voice_focus));
                });
                card(ui, "Sound alerts", "Runs a small sound model on this Mac (about 2% of one core). Audio never leaves the Mac; only the alert text goes to the PC.", |ui| {
                    row(ui, "Listen for important sounds", None, Trail::Switch(&mut d.aware));
                    egui::Frame::new().inner_margin(egui::Margin { left: 14, right: 14, top: 2, bottom: 12 }).show(ui, |ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        ui.horizontal_wrapped(|ui| {
                            for cat in crate::aware::Category::ALL {
                                let on = d.aware_categories.contains(&cat);
                                if chip(ui, cat.label(), on).clicked() {
                                    d.aware_categories.retain(|c| *c != cat);
                                    if !on {
                                        d.aware_categories.push(cat);
                                    }
                                }
                            }
                        });
                    });
                    let sens = match d.aware_sensitivity {
                        s if s < 0.34 => "Fewer alerts",
                        s if s > 0.66 => "More alerts",
                        _ => "Balanced",
                    };
                    let mut s = d.aware_sensitivity as f64;
                    if slider_row(ui, "Sensitivity", sens, &mut s, 0.0..=1.0, 0.0).changed() {
                        d.aware_sensitivity = s as f32;
                    }
                    row(ui, "Let me hear it", Some(("Lowers the game and lets the room in for a few seconds", DIM)), Trail::Switch(&mut d.aware_hear));
                    row(ui, "Show it on the PC screen", None, Trail::Switch(&mut d.aware_pc));
                    row(ui, "Mac notification", None, Trail::Switch(&mut d.aware_notify));
                });
                card(ui, "Network", "", |ui| {
                    text_row(ui, "Name", &mut d.rx_name, &crate::net::hostname());
                    row(ui, "Use two links at once", Some(("With a cable and Wi-Fi both connected, every packet goes both ways and the first to arrive wins.", DIM)), Trail::Switch(&mut d.multipath));
                    #[cfg(target_os = "macos")]
                    if link_row_sub(ui, "Stop AirDrop Wi-Fi hopping", "AirDrop makes the Wi-Fi radio hop channels about once a second, causing latency spikes. Lasts until restart.").clicked() {
                        let msg = match crate::net::disable_awdl() {
                            Ok(()) => "AirDrop radio off until restart. Fewer Wi-Fi spikes.".to_string(),
                            Err(e) => format!("Not changed: {e:#}"),
                        };
                        self.toast = Some((msg, ctx.input(|i| i.time)));
                    }
                });
            }
            Mode::Send => {
                card(ui, "Capture", "", |ui| {
                    let label = match &d.source {
                        SourceSel::Loopback(None) => "Everything this PC plays".to_string(),
                        SourceSel::Loopback(Some(n)) => format!("Playback: {n}"),
                        SourceSel::Input(None) => "Default input".into(),
                        SourceSel::Input(Some(n)) => format!("Input: {n}"),
                        SourceSel::Tone => "Test tone".into(),
                    };
                    combo_row(ui, "Source", "src", label, |ui| {
                        if cfg!(windows) {
                            ui.selectable_value(&mut d.source, SourceSel::Loopback(None), "Everything this PC plays");
                            for n in &devices.outputs {
                                ui.selectable_value(&mut d.source, SourceSel::Loopback(Some(n.clone())), format!("Playback: {n}"));
                            }
                        }
                        for n in &devices.inputs {
                            ui.selectable_value(&mut d.source, SourceSel::Input(Some(n.clone())), format!("Input: {n}"));
                        }
                        ui.selectable_value(&mut d.source, SourceSel::Tone, "Test tone");
                    });
                });
                card(ui, "Quality", "Auto sends 24-bit lossless, and drops to Opus only for a device whose link loses audio.", |ui| {
                    seg_row_titled(ui, "Format", "quality", &mut d.quality, &[(CodecChoice::Auto, "Auto"), (CodecChoice::Pcm24, "24-bit"), (CodecChoice::Pcm16, "16-bit"), (CodecChoice::Opus, "Opus")]);
                    let mut fec = d.fec as f64;
                    let fec_text = if d.fec == 0 { "Off".to_string() } else { format!("{}×", d.fec) };
                    if slider_row(ui, "Loss protection", &fec_text, &mut fec, 0.0..=4.0, 1.0).changed() {
                        d.fec = fec as usize;
                    }
                    slider_row(ui, "Packet size", &format!("{:.1} ms", d.frame_ms), &mut d.frame_ms, 0.5..=5.0, 0.5);
                });
                card(ui, "Mac mic", "Where the Mac's mic plays on this PC. Apps then use the matching “CABLE Output” as their microphone.", |ui| {
                    let label = d.mic_out.clone().unwrap_or_else(|| "Auto (VB-Cable)".into());
                    combo_row(ui, "Plays into", "micout", label, |ui| {
                        ui.selectable_value(&mut d.mic_out, None, "Auto (VB-Audio CABLE Input)");
                        for n in &devices.outputs {
                            ui.selectable_value(&mut d.mic_out, Some(n.clone()), n);
                        }
                    });
                });
                card(ui, "Network", "", |ui| {
                    text_row(ui, "Receiver", &mut d.to, "Automatic");
                    row(ui, "Use two links at once", Some(("With a cable and Wi-Fi both connected, every packet goes both ways and the first to arrive wins.", DIM)), Trail::Switch(&mut d.multipath));
                    #[cfg(windows)]
                    if link_row_sub(ui, "Allow lagless on all networks", "Windows treats a direct cable as a Public network. Fixes that in one admin prompt; needed for the mic over a cable.").clicked() {
                        let msg = match crate::net::open_firewall() {
                            Ok(()) => "Firewall updated. lagless works over a direct cable now.".to_string(),
                            Err(e) => format!("Firewall not changed: {e:#}"),
                        };
                        self.toast = Some((msg, ctx.input(|i| i.time)));
                    }
                });
                if cfg!(windows) {
                    card(ui, "Windows", "", |ui| {
                        row(ui, "Follow the Windows volume", Some(("The volume dial, keys and mute also set the level on every device. Turn off if you mute the PC to silence its own speakers.", DIM)), Trail::Switch(&mut d.follow_windows_volume));
                        let st = &self.status;
                        let sub = if st.engine_ms > 0.0 { format!("Active: {:.1} ms instead of {:.1} ms per chunk", st.engine_ms, st.engine_default_ms) } else { "Asks Windows for its smallest audio period (often 2.7 ms instead of 10). Not every driver allows it.".into() };
                        row(ui, "Speed up the audio engine", Some((sub.as_str(), DIM)), Trail::Switch(&mut d.engine_boost));
                    });
                }
            }
        }
        card(ui, "Updates", "", |ui| {
            row(ui, "Update automatically", None, Trail::Switch(&mut d.auto_update));
            let st = self.updater.state();
            let state = match &st {
                update::State::Checking => "Checking…".to_string(),
                update::State::Downloading(v) => format!("Getting {v}…"),
                update::State::Ready(v) => format!("{v} ready, restart"),
                update::State::Available(v) => format!("{v} available"),
                update::State::Failed(_) => "Couldn't update".to_string(),
                _ => format!("You have {}", update::VERSION),
            };
            let failed = match &st {
                update::State::Failed(e) => Some(e.clone()),
                _ => None,
            };
            if row(ui, "Check now", failed.as_deref().map(|e| (e, BAD)), Trail::Action(state)).clicked() {
                self.updater.check_now();
            }
            if failed.is_some() && link_row(ui, "Download it manually").clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(RELEASES_URL));
            }
        });
    }
}

// ------------------------------------------------------------------ widgets

fn black(a: f32) -> Color32 {
    Color32::from_rgba_premultiplied(0, 0, 0, (a.clamp(0.0, 1.0) * 255.0) as u8)
}

fn reg(size: f32) -> FontId {
    FontId::proportional(size)
}

fn semi(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semi".into()))
}

fn light(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("light".into()))
}

/// Inter (SIL OFL, assets/fonts) in three weights, with egui's fonts behind it for symbols.
fn install_fonts(ctx: &egui::Context) {
    let mut f = egui::FontDefinitions::default();
    let faces: [(&str, &'static [u8]); 3] = [
        ("inter", include_bytes!("../assets/fonts/Inter-Regular.ttf")),
        ("inter-semi", include_bytes!("../assets/fonts/Inter-SemiBold.ttf")),
        ("inter-light", include_bytes!("../assets/fonts/InterDisplay-Light.ttf")),
    ];
    for (name, bytes) in faces {
        f.font_data.insert(name.into(), Arc::new(egui::FontData::from_static(bytes)));
    }
    let fallback = f.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    f.families.entry(FontFamily::Proportional).or_default().insert(0, "inter".into());
    for (family, face) in [("semi", "inter-semi"), ("light", "inter-light")] {
        let mut v = vec![face.to_string()];
        v.extend(fallback.iter().cloned());
        f.families.insert(FontFamily::Name(family.into()), v);
    }
    ctx.set_fonts(f);
}

pub(super) fn style(ctx: &egui::Context) {
    install_fonts(ctx);
    let mut v = egui::Visuals::light();
    v.panel_fill = BG;
    v.window_fill = CARD;
    v.window_stroke = Stroke::new(1.0, LINE);
    v.window_corner_radius = CornerRadius::same(10);
    v.menu_corner_radius = CornerRadius::same(10);
    v.window_shadow = egui::Shadow { offset: [0, 6], blur: 24, spread: 0, color: black(0.10) };
    v.popup_shadow = egui::Shadow { offset: [0, 4], blur: 16, spread: 0, color: black(0.10) };
    v.extreme_bg_color = CARD;
    v.faint_bg_color = BG;
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = TRACK;
    v.selection.stroke = Stroke::new(1.0, TEXT);
    v.hyperlink_color = TEXT;
    v.text_cursor.stroke = Stroke::new(1.5, INK);
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = CornerRadius::same(7);
        w.bg_stroke = Stroke::NONE;
        w.fg_stroke = Stroke::new(1.0, TEXT);
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(240, 240, 238);
    v.widgets.inactive.bg_fill = Color32::from_rgb(240, 240, 238);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, DIM);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(232, 232, 229);
    v.widgets.hovered.bg_fill = Color32::from_rgb(232, 232, 229);
    v.widgets.active.weak_bg_fill = Color32::from_rgb(222, 222, 219);
    v.widgets.open.weak_bg_fill = Color32::from_rgb(232, 232, 229);
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = vec2(8.0, 6.0);
        s.spacing.button_padding = vec2(10.0, 6.0);
        s.spacing.menu_margin = egui::Margin::same(6);
        s.spacing.scroll = egui::style::ScrollStyle::floating();
        s.text_styles.insert(egui::TextStyle::Body, reg(14.0));
        s.text_styles.insert(egui::TextStyle::Button, reg(14.0));
        s.animation_time = 0.16;
    });
}

/// One line of text, cut with "…" if it doesn't fit.
fn one_line(p: &egui::Painter, s: &str, font: FontId, col: Color32, max_w: f32) -> Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(s.to_string(), font, col);
    job.wrap = egui::text::TextWrapping { max_width: max_w.max(10.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    p.layout_job(job)
}

fn caption(ui: &mut Ui, s: &str) {
    egui::Frame::new().inner_margin(egui::Margin::symmetric(4, 0)).show(ui, |ui| {
        ui.label(RichText::new(s).font(reg(12.0)).color(FAINT));
    });
}

fn paint_card(p: &egui::Painter, rect: Rect) {
    p.rect(rect, 12.0, CARD, Stroke::new(1.0, LINE), egui::StrokeKind::Inside);
}

/// A white card with a small label above it and an optional note below.
fn card<R>(ui: &mut Ui, header: &str, footer: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    if !header.is_empty() {
        egui::Frame::new().inner_margin(egui::Margin { left: 4, right: 4, top: 0, bottom: 7 }).show(ui, |ui| {
            ui.label(RichText::new(header).font(semi(12.0)).color(DIM));
        });
    }
    let bg = ui.painter().add(egui::Shape::Noop);
    let shown = egui::Frame::new().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.0;
        add(ui)
    });
    let rect = shown.response.rect;
    ui.painter().set(bg, egui::Shape::rect_filled(rect, 12.0, CARD));
    ui.painter().rect_stroke(rect, 12.0, Stroke::new(1.0, LINE), egui::StrokeKind::Inside);
    let r = shown.inner;
    if !footer.is_empty() {
        ui.add_space(7.0);
        caption(ui, footer);
    }
    ui.add_space(20.0);
    r
}

/// Whether going from `a` to `b` touches anything the engines use (vs. display-only choices).
pub(super) fn needs_restart(a: &Settings, b: &Settings) -> bool {
    let display_only = |s: &Settings| {
        let mut s = s.clone();
        s.volume = 0.0;
        s.launch_at_login = false;
        serde_json::to_string(&s).unwrap_or_default()
    };
    display_only(a) != display_only(b)
}

fn is_first(ui: &Ui) -> bool {
    ui.cursor().min.y <= ui.max_rect().min.y + 0.5
}

fn separator(ui: &Ui, y: f32) {
    let px = 1.0 / ui.ctx().pixels_per_point().max(1.0);
    let r = ui.max_rect();
    ui.painter().line_segment([pos2(r.min.x + 16.0, y), pos2(r.max.x - 16.0, y)], Stroke::new(px.max(0.5), LINE));
}

enum Trail<'a> {
    None,
    Switch(&'a mut bool),
    /// Included (filled check) or not (empty circle).
    Check(bool),
    Value(String),
    /// A value that also does something when clicked.
    Action(String),
    Chevron,
    /// Expand/collapse chevron.
    Disclose(bool),
}

/// A list row: title, optional subtitle, and a trailing control.
fn row(ui: &mut Ui, title: &str, sub: Option<(&str, Color32)>, mut trail: Trail) -> egui::Response {
    row_styled(ui, title, TEXT, sub, &mut trail)
}

/// A row that is an action (dark text, chevron).
fn link_row(ui: &mut Ui, title: &str) -> egui::Response {
    row_styled(ui, title, TEXT, None, &mut Trail::Chevron)
}

#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
fn link_row_sub(ui: &mut Ui, title: &str, sub: &str) -> egui::Response {
    row_styled(ui, title, TEXT, Some((sub, DIM)), &mut Trail::Chevron)
}

fn row_styled(ui: &mut Ui, title: &str, tcol: Color32, sub: Option<(&str, Color32)>, trail: &mut Trail) -> egui::Response {
    let first = is_first(ui);
    let w = ui.available_width();
    let p = ui.painter().clone();
    let lead = 16.0;
    let tg = match &*trail {
        Trail::Value(s) | Trail::Action(s) => Some(one_line(&p, s, reg(14.0), DIM, w * 0.55)),
        _ => None,
    };
    let tgw = tg.as_ref().map_or(0.0, |g| g.size().x);
    let trail_w = match &*trail {
        Trail::None => 0.0,
        Trail::Switch(_) => 58.0,
        Trail::Check(_) => 40.0,
        Trail::Disclose(_) | Trail::Chevron => 32.0,
        Trail::Value(_) | Trail::Action(_) => tgw + 22.0,
    };
    let text_w = (w - lead - trail_w - 6.0).max(40.0);
    let title_g = one_line(&p, title, reg(14.5), tcol, text_w);
    let sub_g = sub.map(|(s, c)| p.layout(s.to_string(), reg(12.5), c, text_w));
    let content_h = title_g.size().y + sub_g.as_ref().map_or(0.0, |g| g.size().y + 3.0);
    let h = (content_h + 24.0).max(46.0);
    let clickable = !matches!(trail, Trail::None | Trail::Value(_));
    let (rect, mut resp) = ui.allocate_exact_size(vec2(w, h), if clickable { Sense::click() } else { Sense::hover() });
    if clickable {
        resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        let a = if resp.is_pointer_button_down_on() { 0.06 } else if resp.hovered() { 0.03 } else { 0.0 };
        if a > 0.0 {
            p.rect_filled(rect.shrink(4.0), 8.0, black(a));
        }
    }
    if !first {
        separator(ui, rect.min.y);
    }
    let y0 = rect.center().y - content_h / 2.0;
    let th = title_g.size().y;
    p.galley(pos2(rect.min.x + lead, y0), title_g, tcol);
    if let Some(g) = sub_g {
        p.galley(pos2(rect.min.x + lead, y0 + th + 3.0), g, DIM);
    }
    let rx = rect.max.x - 16.0;
    let cy = rect.center().y;
    match trail {
        Trail::None => {}
        Trail::Switch(on) => {
            if resp.clicked() {
                **on = !**on;
                resp.mark_changed();
            }
            let t = ui.ctx().animate_bool_responsive(resp.id, **on);
            paint_switch(&p, Rect::from_center_size(pos2(rx - 20.0, cy), vec2(40.0, 24.0)), t);
        }
        Trail::Check(on) => {
            let t = ui.ctx().animate_bool_responsive(resp.id, *on);
            let c = pos2(rx - 10.0, cy);
            if t < 1.0 {
                p.circle_stroke(c, 9.5, Stroke::new(1.3, FAINT.gamma_multiply(1.0 - t)));
            }
            if t > 0.0 {
                p.circle_filled(c, 10.0 * (0.7 + 0.3 * t), INK.gamma_multiply(t));
                checkmark(&p, c, Color32::WHITE.gamma_multiply(t));
            }
        }
        Trail::Value(_) | Trail::Action(_) => {
            if let Some(g) = tg {
                p.galley(pos2(rx - g.size().x, cy - g.size().y / 2.0), g, DIM);
            }
        }
        Trail::Chevron => chevron(&p, pos2(rx - 4.0, cy), 0.0, FAINT),
        Trail::Disclose(open) => {
            let t = ui.ctx().animate_bool_responsive(resp.id, *open);
            chevron(&p, pos2(rx - 5.0, cy), t * std::f32::consts::FRAC_PI_2, FAINT);
        }
    }
    resp
}

fn paint_switch(p: &egui::Painter, r: Rect, t: f32) {
    p.rect_filled(r, r.height() / 2.0, TRACK.lerp_to_gamma(INK, t));
    let rad = r.height() / 2.0 - 2.5;
    let x = egui::lerp((r.min.x + 2.5 + rad)..=(r.max.x - 2.5 - rad), t);
    let c = pos2(x, r.center().y);
    p.circle_filled(c + vec2(0.0, 0.8), rad + 0.4, black(0.10));
    p.circle_filled(c, rad, Color32::WHITE);
}

/// Thin track, ink fill, white knob with a hairline edge.
fn paint_slider(p: &egui::Painter, x0: f32, x1: f32, cy: f32, t: f32) {
    let kx = egui::lerp(x0..=x1, t.clamp(0.0, 1.0));
    p.rect_filled(Rect::from_min_max(pos2(x0, cy - 2.0), pos2(x1, cy + 2.0)), 2.0, TRACK);
    p.rect_filled(Rect::from_min_max(pos2(x0, cy - 2.0), pos2(kx, cy + 2.0)), 2.0, INK);
    p.circle_filled(pos2(kx, cy + 0.8), 9.5, black(0.08));
    p.circle_filled(pos2(kx, cy), 9.0, Color32::WHITE);
    p.circle_stroke(pos2(kx, cy), 9.0, Stroke::new(1.0, LINE));
}

fn checkmark(p: &egui::Painter, c: Pos2, col: Color32) {
    let pts = vec![c + vec2(-4.2, 0.2), c + vec2(-1.4, 3.0), c + vec2(4.2, -3.0)];
    p.add(egui::Shape::line(pts, Stroke::new(1.7, col)));
}

/// "›", rotated by `angle` (radians, clockwise).
fn chevron(p: &egui::Painter, c: Pos2, angle: f32, col: Color32) {
    let rot = egui::emath::Rot2::from_angle(angle);
    let pts = [vec2(-2.2, -4.8), vec2(2.6, 0.0), vec2(-2.2, 4.8)].iter().map(|v| c + rot * *v).collect();
    p.add(egui::Shape::line(pts, Stroke::new(1.6, col)));
}

/// Row with a dropdown on the right.
fn combo_row(ui: &mut Ui, title: &str, id: &str, selected: String, add: impl FnOnce(&mut Ui)) {
    let first = is_first(ui);
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 48.0), Sense::hover());
    let p = ui.painter().clone();
    if !first {
        separator(ui, rect.min.y);
    }
    let tg = one_line(&p, title, reg(14.5), TEXT, 120.0);
    let tw = tg.size().x;
    p.galley(pos2(rect.min.x + 16.0, rect.center().y - tg.size().y / 2.0), tg, TEXT);
    let cw = (w - 16.0 - tw - 30.0).clamp(80.0, 260.0);
    let cr = Rect::from_min_size(pos2(rect.max.x - 10.0 - cw, rect.center().y - 14.0), vec2(cw, 28.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(cr).layout(Layout::right_to_left(Align::Center)));
    egui::ComboBox::from_id_salt(id).width(cw).height(320.0).truncate().selected_text(RichText::new(selected).color(TEXT)).show_ui(&mut child, add);
}

/// Title and value on one line, slider under it.
fn slider_row(ui: &mut Ui, title: &str, value: &str, v: &mut f64, range: std::ops::RangeInclusive<f64>, step: f64) -> egui::Response {
    let first = is_first(ui);
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 34.0), Sense::hover());
    if !first {
        separator(ui, rect.min.y);
    }
    let p = ui.painter().clone();
    let tg = one_line(&p, title, reg(14.5), TEXT, w * 0.6);
    p.galley(pos2(rect.min.x + 16.0, rect.max.y - tg.size().y - 2.0), tg, TEXT);
    let vg = one_line(&p, value, reg(14.0), DIM, w * 0.35);
    p.galley(pos2(rect.max.x - 16.0 - vg.size().x, rect.max.y - vg.size().y - 2.0), vg, DIM);
    egui::Frame::new().inner_margin(egui::Margin { left: 6, right: 6, top: 2, bottom: 8 }).show(ui, |ui| slider(ui, v, range, step)).inner
}

fn slider(ui: &mut Ui, v: &mut f64, range: std::ops::RangeInclusive<f64>, step: f64) -> egui::Response {
    let w = ui.available_width();
    let (rect, mut resp) = ui.allocate_exact_size(vec2(w, 28.0), Sense::click_and_drag());
    let resp_h = resp.clone().on_hover_cursor(egui::CursorIcon::PointingHand);
    let (lo, hi) = (*range.start(), *range.end());
    let (x0, x1) = (rect.min.x + 12.0, rect.max.x - 12.0);
    if let Some(pos) = resp_h.interact_pointer_pos() {
        if resp.dragged() || resp.clicked() || resp.is_pointer_button_down_on() {
            let t = ((pos.x - x0) / (x1 - x0)).clamp(0.0, 1.0) as f64;
            let mut nv = lo + (hi - lo) * t;
            if step > 0.0 {
                nv = (nv / step).round() * step;
            }
            nv = nv.clamp(lo, hi);
            if (nv - *v).abs() > 1e-9 {
                *v = nv;
                resp.mark_changed();
            }
        }
    }
    let t = (((*v - lo) / (hi - lo)) as f32).clamp(0.0, 1.0);
    let shown = if resp.dragged() { t } else { ui.ctx().animate_value_with_time(resp.id, t, 0.1) };
    paint_slider(ui.painter(), x0, x1, rect.center().y, shown);
    resp
}

/// A segmented control filling the row.
fn seg_row<T: PartialEq + Copy>(ui: &mut Ui, id: &str, v: &mut T, options: &[(T, &str)]) {
    egui::Frame::new().inner_margin(egui::Margin::same(8)).show(ui, |ui| {
        if let Some(n) = segmented(ui, id, *v, options, 32.0) {
            *v = n;
        }
    });
}

/// Title, with a segmented control under it.
fn seg_row_titled<T: PartialEq + Copy>(ui: &mut Ui, title: &str, id: &str, v: &mut T, options: &[(T, &str)]) {
    let first = is_first(ui);
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 34.0), Sense::hover());
    if !first {
        separator(ui, rect.min.y);
    }
    let p = ui.painter().clone();
    let tg = one_line(&p, title, reg(14.5), TEXT, w - 32.0);
    p.galley(pos2(rect.min.x + 16.0, rect.max.y - tg.size().y - 2.0), tg, TEXT);
    egui::Frame::new().inner_margin(egui::Margin { left: 12, right: 12, top: 8, bottom: 12 }).show(ui, |ui| {
        if let Some(n) = segmented(ui, id, *v, options, 30.0) {
            *v = n;
        }
    });
}

/// Light segmented control: a white tile slides to the choice.
fn segmented<T: PartialEq + Copy>(ui: &mut Ui, id: &str, value: T, options: &[(T, &str)], h: f32) -> Option<T> {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let p = ui.painter().clone();
    p.rect_filled(rect, 8.0, Color32::from_rgb(238, 238, 236));
    let n = options.len().max(1) as f32;
    let seg = w / n;
    let idx = options.iter().position(|(v, _)| *v == value).unwrap_or(0) as f32;
    let base = ui.scope_id().with(id);
    let x = ui.ctx().animate_value_with_time(base, idx, 0.2);
    let hl = Rect::from_min_size(pos2(rect.min.x + 2.0 + x * seg, rect.min.y + 2.0), vec2(seg - 4.0, h - 4.0));
    p.rect_filled(hl.translate(vec2(0.0, 0.6)), 6.5, black(0.06));
    p.rect(hl, 6.5, CARD, Stroke::new(1.0, LINE), egui::StrokeKind::Inside);
    let mut out = None;
    for (i, (v, label)) in options.iter().enumerate() {
        let r = Rect::from_min_size(pos2(rect.min.x + i as f32 * seg, rect.min.y), vec2(seg, h));
        let resp = ui.interact(r, base.with(i), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let on = (i as f32 - x).abs() < 0.5;
        let col = if on || resp.hovered() { TEXT } else { DIM };
        let g = one_line(&p, label, if on { semi(13.0) } else { reg(13.0) }, col, seg - 8.0);
        p.galley(r.center() - g.size() / 2.0, g, col);
        if resp.clicked() && *v != value {
            out = Some(*v);
        }
    }
    out
}

/// Pill toggle (multi-select): outlined when off, ink when on.
fn chip(ui: &mut Ui, label: &str, on: bool) -> egui::Response {
    let p = ui.painter().clone();
    let col = if on { Color32::WHITE } else { DIM };
    let g = one_line(&p, label, reg(12.5), col, 200.0);
    let (rect, resp) = ui.allocate_exact_size(g.size() + vec2(24.0, 12.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if on {
        p.rect_filled(rect, rect.height() / 2.0, if resp.hovered() { INK.gamma_multiply(0.85) } else { INK });
    } else {
        p.rect(rect, rect.height() / 2.0, if resp.hovered() { BG } else { CARD }, Stroke::new(1.0, LINE), egui::StrokeKind::Inside);
    }
    p.galley(rect.center() - g.size() / 2.0, g, col);
    resp
}

/// Label on the left, free text on the right.
fn text_row(ui: &mut Ui, title: &str, value: &mut String, hint: &str) {
    let first = is_first(ui);
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 46.0), Sense::hover());
    if !first {
        separator(ui, rect.min.y);
    }
    let p = ui.painter().clone();
    let tg = one_line(&p, title, reg(14.5), TEXT, 120.0);
    let tw = tg.size().x;
    p.galley(pos2(rect.min.x + 16.0, rect.center().y - tg.size().y / 2.0), tg, TEXT);
    let ew = w - tw - 48.0;
    let er = Rect::from_min_size(pos2(rect.max.x - 16.0 - ew, rect.center().y - 12.0), vec2(ew, 24.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(er));
    child.add(
        egui::TextEdit::singleline(value)
            .frame(egui::Frame::NONE)
            .font(reg(14.5))
            .text_color(TEXT)
            .align(egui::Align2::RIGHT_CENTER)
            .hint_text(RichText::new(hint).color(FAINT))
            .desired_width(ew),
    );
}

/// Small rounded button: ink (primary) or outlined.
fn pill(ui: &mut Ui, text: &str, primary: bool) -> egui::Response {
    let p = ui.painter().clone();
    let col = if primary { Color32::WHITE } else { BAD };
    let g = one_line(&p, text, semi(12.5), col, 200.0);
    let (rect, resp) = ui.allocate_exact_size(g.size() + vec2(24.0, 12.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if primary {
        p.rect_filled(rect, rect.height() / 2.0, if resp.hovered() { INK.gamma_multiply(0.85) } else { INK });
    } else {
        p.rect(rect, rect.height() / 2.0, CARD, Stroke::new(1.0, LINE), egui::StrokeKind::Inside);
    }
    p.galley(rect.center() - g.size() / 2.0, g, col);
    resp
}

fn icon_button(ui: &mut Ui, g: Glyph) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter();
    if resp.hovered() {
        p.circle_filled(rect.center(), 16.0, black(0.05));
    }
    glyph(p, rect.center(), g, if resp.hovered() { TEXT } else { DIM }, 0.9);
    resp
}

// ------------------------------------------------------------------ alerts

/// Notification-style card shown inside the lagless window.
fn alert_banner(ui: &mut Ui, text: &str) {
    let bg = ui.painter().add(egui::Shape::Noop);
    let shown = egui::Frame::new().inner_margin(egui::Margin::symmetric(14, 12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        alert_content(ui, text);
    });
    let r = shown.response.rect;
    ui.painter().set(bg, egui::Shape::rect_filled(r, 12.0, CARD));
    ui.painter().rect_stroke(r, 12.0, Stroke::new(1.0, LINE), egui::StrokeKind::Inside);
}

fn alert_content(ui: &mut Ui, text: &str) {
    ui.horizontal(|ui| {
        let (tile, _) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::hover());
        ui.painter().circle_filled(tile.center(), 17.0, BG);
        glyph(ui.painter(), tile.center(), Glyph::Bell, TEXT, 0.9);
        ui.add_space(6.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(RichText::new(text).font(semi(15.0)).color(TEXT));
            ui.label(RichText::new("Heard in the room").font(reg(12.5)).color(DIM));
        });
    });
}

/// Small always-on-top banner at the top of the PC's screen. Click-through and never takes
/// focus, so it shows over a borderless/windowed-fullscreen game without interrupting it.
pub(super) fn alert_overlay(ctx: &egui::Context, text: &str) {
    let screen = ctx.input(|i| i.viewport().monitor_size).unwrap_or(vec2(1920.0, 1080.0));
    let size = vec2(340.0, 72.0);
    let builder = egui::ViewportBuilder::default()
        .with_title("lagless alert")
        .with_decorations(false)
        .with_always_on_top()
        .with_transparent(true)
        .with_mouse_passthrough(true)
        .with_taskbar(false)
        .with_resizable(false)
        .with_active(false)
        .with_inner_size(size)
        .with_position(pos2((screen.x - size.x) / 2.0, 36.0));
    let text = text.to_string();
    ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("lagless-alert"), builder, |ui, _| {
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
            egui::Frame::new()
                .fill(CARD)
                .stroke(Stroke::new(1.0, LINE))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(egui::Margin::symmetric(14, 12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    alert_content(ui, &text);
                });
        });
    });
}

/// Rasterise every glyph the UI uses at every size up front. The alert overlay is a second
/// window sharing the font texture; if new glyphs were added to it while the overlay is up
/// (e.g. the banner's text appearing in the main window), the overlay could draw with a stale copy.
fn warm_fonts(ctx: &egui::Context) {
    const CHARS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789 .,:;!?'\"()[]/-–—…·%+→×°“”";
    let p = egui::Painter::new(ctx.clone(), egui::LayerId::background(), Rect::NOTHING);
    for size in [11.5, 12.0, 12.5, 13.0, 13.5, 14.0, 14.5, 15.0, 17.0, 18.0, 24.0] {
        for font in [reg(size), semi(size)] {
            let _ = p.layout_no_wrap(CHARS.to_string(), font, TEXT);
        }
    }
    let _ = p.layout_no_wrap("0123456789–".to_string(), light(60.0), TEXT);
}

// ------------------------------------------------------------------ icons

#[derive(Clone, Copy)]
enum Glyph {
    Bell,
    Speaker,
    Muted,
    Gear,
}

/// Painted line icons (no icon font): drawn in a ~18 pt box around `c`, scaled by `s`.
fn glyph(p: &egui::Painter, c: Pos2, g: Glyph, col: Color32, s: f32) {
    let v = |x: f32, y: f32| c + vec2(x, y) * s;
    let st = Stroke::new(1.6 * s, col);
    let arc = |center: Pos2, r: f32, a0: f32, a1: f32| -> egui::Shape {
        let pts = (0..=12).map(|i| {
            let a = a0 + (a1 - a0) * i as f32 / 12.0;
            center + vec2(a.cos(), a.sin()) * r * s
        });
        egui::Shape::line(pts.collect(), st)
    };
    match g {
        Glyph::Bell => {
            let body = vec![v(-7.0, 4.5), v(-5.5, 2.5), v(-5.0, -2.5), v(-2.5, -6.5), v(2.5, -6.5), v(5.0, -2.5), v(5.5, 2.5), v(7.0, 4.5)];
            p.add(egui::Shape::convex_polygon(body, col, Stroke::NONE));
            p.circle_filled(v(0.0, 7.0), 2.0 * s, col);
        }
        Glyph::Speaker | Glyph::Muted => {
            let body = vec![v(-8.0, -3.0), v(-4.5, -3.0), v(0.0, -7.0), v(0.0, 7.0), v(-4.5, 3.0), v(-8.0, 3.0)];
            p.add(egui::Shape::convex_polygon(body, col, Stroke::NONE));
            if matches!(g, Glyph::Muted) {
                p.line_segment([v(3.0, -3.5), v(8.5, 3.5)], st);
                p.line_segment([v(8.5, -3.5), v(3.0, 3.5)], st);
            } else {
                p.add(arc(v(0.0, 0.0), 4.5, -0.75, 0.75));
                p.add(arc(v(0.0, 0.0), 8.0, -0.8, 0.8));
            }
        }
        Glyph::Gear => {
            p.circle_stroke(c, 5.2 * s, st);
            p.circle_stroke(c, 1.9 * s, st);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                let d = vec2(a.cos(), a.sin());
                p.line_segment([c + d * 5.2 * s, c + d * 7.8 * s], Stroke::new(2.4 * s, col));
            }
        }
    }
}

fn fmt_khz(rate: u32) -> String {
    if rate % 1000 == 0 { format!("{}", rate / 1000) } else { format!("{:.1}", rate as f32 / 1000.0) }
}
