//! Non-blocking update checks and offline release notes.
use super::*;
use mypdf_milestone0::updates::{self as release, Channel, Report};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[cfg(windows)]
fn open_microsoft_store(owner: Option<isize>) -> Result<(), String> {
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

    // egui's OpenUrl is a browser action. Dispatch this fixed protocol URI
    // through Windows so the registered Store app receives it directly.
    let uri: Vec<_> = release::STORE_URL.encode_utf16().chain([0]).collect();
    // SAFETY: eframe owns the optional HWND, and both strings are NUL-terminated
    // and valid throughout this synchronous call on the UI thread.
    let result = unsafe {
        ShellExecuteW(
            owner.unwrap_or_default() as *mut _,
            windows_sys::w!("open"),
            uri.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    } as isize;
    if result <= 32 {
        return Err(format!(
            "Windows could not open Microsoft Store (code {result}). Open the Store and find Ashina PDF Editor in your Library."
        ));
    }
    Ok(())
}

#[cfg(not(windows))]
fn open_microsoft_store(_: Option<isize>) -> Result<(), String> {
    Err("Microsoft Store updates are available on Windows.".into())
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Preferences {
    automatic: bool,
    /// Time of the last completed, successful query.
    last_check: u64,
    retry_at: u64,
    seen_notes: String,
    /// Only this result is acknowledged by View or Later. The Store doesn't
    /// supply a pending version, so a permanent version key loses reminders.
    pending_notice: bool,
    cached: Option<Report>,
}
const DAY: u64 = 24 * 60 * 60;
const FIRST_RETRY: u64 = 30 * 60;
const NEXT_RETRY: u64 = 4 * 60 * 60;

impl Preferences {
    fn restore_for(&mut self, channel: Option<Channel>) {
        if let Some(report) = &self.cached
            && (Some(report.channel) != channel
                || release::Version::parse(&report.installed)
                    != release::Version::parse(env!("CARGO_PKG_VERSION"))
                || report
                    .available
                    .as_ref()
                    .is_some_and(|a| !release::valid_destination(report.channel, &a.url)))
        {
            self.cached = None;
            self.retry_at = 0;
        }
        // Older builds also saved last_check when a query never finished.
        if self.cached.is_none() {
            self.last_check = 0;
        }
        self.pending_notice &=
            self.automatic && self.cached.as_ref().is_some_and(|r| r.available.is_some());
    }

    fn check_due(&self, at: u64, just_enabled: bool) -> bool {
        if !self.automatic {
            return false;
        }
        if self.retry_at != 0 {
            // Do not get stuck after a system clock correction.
            return at >= self.retry_at || self.retry_at - at > NEXT_RETRY;
        }
        // Opting in should refresh an old manual result, without immediately
        // repeating the same Store request when the user just checked by hand.
        let interval = if just_enabled { FIRST_RETRY } else { DAY };
        self.last_check == 0 || at < self.last_check || at - self.last_check >= interval
    }
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn notes_id() -> String {
    use sha2::{Digest, Sha256};
    format!(
        "{}:{:x}",
        env!("CARGO_PKG_VERSION"),
        Sha256::digest(release::CHANGELOG.as_bytes())
    )
}
pub(super) struct State {
    pub open: bool,
    notes: bool,
    prefs: Preferences,
    root: Option<PathBuf>,
    pending: Option<mpsc::Receiver<Result<Report, String>>>,
    error: Option<String>,
    preference_error: Option<String>,
    showing_cached: bool,
    store: bool,
    background: bool,
    next_tick: Instant,
    window_handle: Option<isize>,
}
impl Default for State {
    fn default() -> Self {
        let root = if cfg!(test) {
            None
        } else {
            Some(mypdf_milestone0::assets::data_directory())
        };
        let loaded = root
            .as_ref()
            .map(|p| preferences::load::<Preferences>(p, "updates.json"));
        let preference_error = loaded
            .as_ref()
            .and_then(|r| r.as_ref().err())
            .map(|e| format!("Could not load update preferences: {e}"));
        let mut prefs = loaded.and_then(Result::ok).unwrap_or_default();
        let channel = release::installed_channel().ok();
        prefs.restore_for(channel);
        Self {
            open: !cfg!(test) && prefs.seen_notes != notes_id(),
            notes: true,
            prefs,
            root,
            pending: None,
            error: None,
            preference_error,
            showing_cached: false,
            store: channel == Some(Channel::Store),
            background: false,
            next_tick: Instant::now(),
            window_handle: None,
        }
    }
}
impl State {
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        #[cfg(target_os = "windows")]
        let window_handle = {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            _cc.window_handle().ok().and_then(|h| match h.as_raw() {
                RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
                _ => None,
            })
        };
        #[cfg(not(target_os = "windows"))]
        let window_handle = None;
        Self {
            window_handle,
            ..Self::default()
        }
    }

    #[cfg(test)]
    pub(super) fn preview_available(&mut self, channel: Channel) {
        self.show(false);
        self.store = channel == Channel::Store;
        self.showing_cached = false;
        self.prefs.cached = Some(Report { channel, installed: env!("CARGO_PKG_VERSION").into(), available: Some(release::Available {
            version: (channel != Channel::Store).then(|| "2.4.3".into()),
            notes: "Improved image editing and page sizing.\n\n• Resize individual pages.\n• Drag image handles at the page edges.".into(),
            url: channel.url().into(),
        }) });
    }
    fn begin_install(&mut self, _ctx: &egui::Context, _background: bool) {
        #[cfg(target_os = "macos")]
        if let Err(error) = super::mac_updater::check(_ctx, _background) {
            self.error = Some(error);
        }
    }
    fn persist(&mut self) {
        if let Some(root) = &self.root {
            self.preference_error = preferences::save(root, "updates.json", &self.prefs)
                .err()
                .map(|e| format!("Could not save update preferences: {e}"));
        }
    }
    pub fn show(&mut self, notes: bool) {
        self.open = true;
        self.notes = notes;
        self.showing_cached = self.prefs.cached.is_some();
        if !notes {
            self.acknowledge();
        }
    }
    fn acknowledge(&mut self) {
        if std::mem::take(&mut self.prefs.pending_notice) {
            self.persist();
        }
    }
    fn start(&mut self, ctx: &egui::Context, background: bool) {
        if self.pending.is_some() {
            return;
        }
        self.error = None;
        self.background = background;
        let pending = match release::prepare(self.window_handle) {
            Ok(pending) => pending,
            Err(error) => {
                self.accept(Err(format!("{error:#}")), now());
                return;
            }
        };
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        let wake = ctx.clone();
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                release::check_prepared(pending)
            }))
            .map_err(|_| "The update check could not finish. Please try again.".to_owned())
            .and_then(|r| r.map_err(|e| format!("{e:#}")));
            let _ = tx.send(result);
            wake.request_repaint();
        });
    }
    fn accept(&mut self, result: Result<Report, String>, at: u64) {
        match result {
            Ok(report) => {
                self.prefs.last_check = at;
                self.prefs.retry_at = 0;
                self.prefs.pending_notice = self.prefs.automatic
                    && (!self.open || self.notes)
                    && report.available.is_some()
                    && matches!(
                        report.channel,
                        Channel::Store | Channel::Windows | Channel::WindowsArm
                    );
                self.store = report.channel == Channel::Store;
                self.prefs.cached = Some(report);
                self.showing_cached = false;
                self.error = None;
            }
            Err(error) => {
                // Respect the Store's 30-minute minimum between fresh checks.
                // Persistent outages back off, including across restarts.
                let delay = if self.prefs.retry_at == 0 {
                    FIRST_RETRY
                } else {
                    NEXT_RETRY
                };
                self.prefs.retry_at = at.saturating_add(delay);
                self.error = Some(error);
                self.showing_cached = self.prefs.cached.is_some();
            }
        }
        self.persist();
    }
    fn poll(&mut self, ctx: &egui::Context) {
        if let Some(result) = self.pending.as_ref().and_then(|rx| match rx.try_recv() {
            Ok(r) => Some(r),
            Err(mpsc::TryRecvError::Disconnected) => {
                Some(Err("Update checker stopped. Please try again.".into()))
            }
            Err(mpsc::TryRecvError::Empty) => None,
        }) {
            self.pending = None;
            let native_update = !cfg!(test)
                && result.as_ref().is_ok_and(|r| {
                    matches!(r.channel, Channel::MacArm | Channel::MacIntel)
                        && r.available.is_some()
                });
            self.accept(result, now());
            if native_update {
                self.begin_install(ctx, self.background);
            }
        }
        if self.next_tick <= Instant::now() {
            self.next_tick = Instant::now() + Duration::from_secs(60);
            if !cfg!(test) && self.prefs.check_due(now(), false) {
                self.start(ctx, true);
            }
        }
        if self.prefs.automatic {
            ctx.request_repaint_after(Duration::from_secs(60));
        }
    }
    fn window(&mut self, ctx: &egui::Context, unsaved: bool) {
        self.window_with_store(ctx, unsaved, open_microsoft_store);
    }
    fn window_with_store(
        &mut self,
        ctx: &egui::Context,
        unsaved: bool,
        open_store: impl FnOnce(Option<isize>) -> Result<(), String>,
    ) {
        self.poll(ctx);
        if self.prefs.pending_notice && !self.open {
            egui::Area::new(egui::Id::new("update_notification"))
                .anchor(egui::Align2::RIGHT_BOTTOM, vec2(-20., -60.))
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label("Ashina update available");
                            if ui.button("View").clicked() {
                                self.show(false);
                            }
                            if ui.button("Later").clicked() {
                                self.acknowledge();
                            }
                        });
                    });
                });
        }
        if !self.open {
            return;
        }
        let mut open = true;
        let mut close = false;
        let mut check = false;
        let mut changed = false;
        let width = ui::dialog_width(ctx, 620.);
        let mut install = false;
        let mut launch_store = false;
        let store = self.store;
        ui::window(ctx, "Ashina updates")
            .open(&mut open).collapsible(false).resizable(false)
            .default_width(width).default_pos(ctx.content_rect().center() - vec2(width / 2., 240.))
            .show(ctx, |ui| {
                ui::window_escape(ui);
                ui.set_width(width);
                ui::dialog_scroll(ui, "updates_body", 600., 186., |ui| {
                    ui.add_space(8.);
                    ui.horizontal_top(|ui| {
                        let (mark, _) = ui.allocate_exact_size(vec2(64., 64.), egui::Sense::hover());
                        ui::logo(ui.painter(), mark);
                        ui.add_space(12.);
                        ui.vertical(|ui| {
                            let title = if self.notes { "What's New in Ashina" }
                                else if self.pending.is_some() { "Checking for updates…" }
                                else if self.error.is_some() { "Update check unavailable" }
                                else if self.showing_cached { "Last update check" }
                                else if self.prefs.cached.as_ref().is_some_and(|r| r.available.is_some()) { "A new version of Ashina is available!" }
                                else if store && self.prefs.cached.is_some() { "No update reported" }
                                else if self.prefs.cached.is_some() { "You're up to date" }
                                else { "Keep Ashina up to date" };
                            ui.label(RichText::new(title).size(21.).strong());
                            ui.add_space(6.);
                            ui.label(format!("You have Ashina {}.", self.prefs.cached.as_ref().map_or(env!("CARGO_PKG_VERSION"), |r| r.installed.as_str())));
                            if let Some(report) = &self.prefs.cached && !self.notes {
                                ui.weak(format!("Updates from {}", report.channel.label()));
                            }
                        });
                    });
                    ui.add_space(16.);
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut self.notes, true, "What's New");
                        if ui.selectable_value(&mut self.notes, false, "Check for Updates").clicked() {
                            check = true;
                        }
                    });
                    ui.add_space(8.);
                    egui::Frame::group(ui.style()).inner_margin(16.).corner_radius(10).show(ui, |ui| {
                        ui.set_min_width((width - 34.).max(120.));
                        ui.vertical(|ui| {
                            ui.set_min_height(180.);
                            if self.notes {
                                let log = release::changelog();
                                ui.heading(format!("Version {}", env!("CARGO_PKG_VERSION")));
                                ui.add_space(12.);
                                for item in log.unreleased { ui.label(format!("• {item}")); ui.add_space(4.); }
                                if let Some(notes) = log.releases.into_iter().find(|n| n.version == env!("CARGO_PKG_VERSION")) {
                                    for item in notes.changes { ui.label(format!("• {item}")); ui.add_space(4.); }
                                }
                            } else {
                                if self.pending.is_some() { ui.horizontal(|ui| { ui.spinner(); ui.label("Looking for the latest version…"); }); }
                                if let Some(error) = &self.error { ui.colored_label(theme::danger(), error); }
                                if self.pending.is_none() && let Some(report) = &self.prefs.cached {
                                    if self.showing_cached { ui.weak("Previous result · choose Check now to refresh"); }
                                    if let Some(update) = &report.available {
                                        ui.heading(update.version.as_ref().map_or("Available update".into(), |v| format!("Version {v}")));
                                        ui.add_space(12.);
                                        for line in update.notes.lines() {
                                            if line.starts_with('#') { ui.strong(line.trim_start_matches('#').trim()); }
                                            else { ui.label(line); }
                                        }
                                    } else if store {
                                        ui.label("Microsoft Store offered no update at the last check. New releases can take a few hours to appear.");
                                    } else if !self.showing_cached {
                                        ui.label("You have the latest published version available for your installation.");
                                    }
                                } else if self.pending.is_none() && self.error.is_none() {
                                    ui.label("Check for new features, improvements, and fixes.");
                                    ui.add_space(8.);
                                    ui.weak("Mac updates come from GitHub. Windows Store installations update through Microsoft Store.");
                                }
                            }
                            ui.add_space(16.);
                            ui.hyperlink_to("Release history", release::RELEASES_URL);
                        });
                    });
                    ui.add_space(12.);
                    changed |= ui.checkbox(&mut self.prefs.automatic, "Check daily while Ashina is open").changed();
                    if let Some(error) = &self.preference_error { ui.colored_label(theme::danger(), error); }
                    if !self.notes && unsaved && store {
                        ui.weak("Finish editing and save your open documents before updating through Microsoft Store.");
                    }
                });
                ui.add_space(12.);
                ui.horizontal_wrapped(|ui| {
                    close = ui.add_sized([90., 34.], egui::Button::new("Close")).clicked();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !self.notes && store {
                            let available = self.prefs.cached.as_ref().is_some_and(|r| r.available.is_some());
                            let label = if available { "Update through Microsoft Store" } else { "Open Microsoft Store" };
                            launch_store = ui.add_enabled(!unsaved, ui::ActionButton::new(Icon::Export, label).primary()).clicked();
                        } else if !self.notes && let Some(report) = &self.prefs.cached && let Some(update) = &report.available {
                            let mac = matches!(report.channel, Channel::MacArm | Channel::MacIntel);
                            let label = if mac { "Download and Install…" } else { "Download Windows update" };
                            if ui.add(ui::ActionButton::new(Icon::Export, label).primary()).clicked() {
                                if mac {
                                    install = true;
                                } else {
                                    ctx.open_url(egui::OpenUrl::new_tab(&update.url));
                                }
                            }
                        }
                        check |= ui.add_enabled(self.pending.is_none(), ui::ActionButton::new(Icon::Redo, "Check now")).clicked();
                    });
                });
                ui.add_space(4.);
            });
        open &= !close;
        if launch_store {
            self.error = open_store(self.window_handle).err();
            ctx.request_repaint();
        }
        if install {
            self.begin_install(ctx, false);
        }
        if changed {
            if !self.prefs.automatic {
                self.prefs.pending_notice = false;
            } else if !check && !cfg!(test) && self.prefs.check_due(now(), true) {
                self.start(ctx, true);
            }
            self.persist();
            self.next_tick = Instant::now();
            ctx.request_repaint();
        }
        if check {
            self.notes = false;
            self.acknowledge();
            self.start(ctx, false);
        }
        if !open {
            self.prefs.seen_notes = notes_id();
            self.persist();
        }
        self.open = open;
    }
}
impl Viewer {
    pub(super) fn update_action(&mut self, action: &str, ctx: &egui::Context) -> bool {
        match action {
            "whats_new" => self.updates.show(true),
            "check_updates" => {
                self.updates.show(false);
                self.updates.start(ctx, false);
            }
            _ => return false,
        }
        true
    }
    pub(super) fn updates_window(&mut self, ctx: &egui::Context) {
        #[cfg(target_os = "macos")]
        if super::mac_updater::take_quit_request() {
            self.request_close(None, ctx);
        }
        let unsaved = self.tabs.iter().any(|t| {
            t.session.as_ref().is_some_and(|s| s.dirty())
                || self.content.has_pending_text_change(t.id)
                || self.pending_form_edits(t.id)
                || self.table.has_editor(t.id)
        }) || self.content.busy
            || self.organizer.busy;
        self.updates.window(ctx, unsaved);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_update_buttons_use_the_installed_channel() {
        use super::super::tests::{click_event, test_button_center};
        for (channel, available) in [
            (Channel::Store, true),
            (Channel::Store, false),
            (Channel::Windows, true),
            (Channel::WindowsArm, true),
        ] {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let mut state = State::default();
            state.preview_available(channel);
            if !available {
                state.accept(Ok(store_report(false)), 1000);
            }
            state.window_handle = Some(123);
            let store = channel == Channel::Store;
            let label = if !available {
                "Open Microsoft Store"
            } else if store {
                "Update through Microsoft Store"
            } else {
                "Download Windows update"
            };
            let mut calls = 0;
            let mut urls = Vec::new();
            let mut frame = |events| {
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(900., 900.))),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        state.window_with_store(ctx, false, |owner| {
                            assert_eq!(owner, Some(123));
                            calls += 1;
                            Err("Store unavailable".into())
                        })
                    },
                );
                for command in &output.platform_output.commands {
                    if let egui::OutputCommand::OpenUrl(url) = command {
                        urls.push(url.url.clone());
                    }
                }
                output
            };
            for _ in 0..4 {
                frame(vec![]);
            }
            let at = test_button_center(&frame(vec![]), label);
            for pressed in [true, false] {
                frame(click_event(at, pressed));
            }
            if store {
                assert_eq!(calls, 1);
                assert!(urls.is_empty() && state.open);
                assert_eq!(state.error.as_deref(), Some("Store unavailable"));
            } else {
                assert_eq!(calls, 0);
                assert_eq!(urls, [channel.url()]);
            }
        }
    }
    #[cfg(windows)]
    #[test]
    #[ignore = "Opens Ashina PDF Editor in the native Microsoft Store for manual verification"]
    fn windows_live_store_product_page() {
        open_microsoft_store(None).unwrap();
    }

    #[test]
    fn close_button_dismisses_and_marks_notes_seen() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut state = State::default();
        state.show(true);
        let frame = |state: &mut State, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1000., 850.))),
                    events,
                    ..Default::default()
                },
                |ctx| state.window(ctx, false),
            )
        };
        for notes in [true, false] {
            state.show(notes);
            // Release-note wrapping can change the initial window height; let
            // egui constrain it to the viewport before locating the button.
            for _ in 0..6 {
                frame(&mut state, vec![]);
            }
            let output = frame(&mut state, vec![]);
            let nodes = output.platform_output.accesskit_update.unwrap().nodes;
            let r = nodes
                .iter()
                .find(|(_, n)| n.label() == Some("Close"))
                .unwrap()
                .1
                .bounds()
                .unwrap();
            let pos = pos2(((r.x0 + r.x1) / 2.) as f32, ((r.y0 + r.y1) / 2.) as f32);
            for pressed in [true, false] {
                frame(
                    &mut state,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                );
            }
            assert!(!state.open, "Close must dismiss either tab");
            assert_eq!(state.prefs.seen_notes, notes_id());
        }
    }
    fn automatic_store() -> State {
        State {
            background: true,
            store: true,
            prefs: Preferences {
                automatic: true,
                ..Preferences::default()
            },
            ..State::default()
        }
    }

    fn store_report(available: bool) -> Report {
        Report {
            channel: Channel::Store,
            installed: concat!(env!("CARGO_PKG_VERSION"), ".0").into(),
            available: available.then(|| release::Available {
                version: None,
                notes: "Store update".into(),
                url: release::STORE_URL.into(),
            }),
        }
    }

    fn reload(prefs: &Preferences, channel: Channel) -> Preferences {
        let mut restored: Preferences =
            serde_json::from_slice(&serde_json::to_vec(prefs).unwrap()).unwrap();
        restored.restore_for(Some(channel));
        restored
    }

    #[test]
    fn daily_checks_retry_after_failures_without_losing_the_last_result() {
        let mut state = automatic_store();
        assert!(state.prefs.check_due(1000, false));
        state.accept(Ok(store_report(false)), 1000);
        assert!(!state.prefs.check_due(1001, false));
        assert!(!state.prefs.check_due(1001, true));
        assert!(state.prefs.check_due(1000 + FIRST_RETRY, true));
        assert!(!state.prefs.check_due(1000 + FIRST_RETRY, false));
        assert!(state.prefs.check_due(900, false));
        let next = 1000 + DAY;
        assert!(state.prefs.check_due(next, false));
        state.accept(Err("Offline".into()), next);
        assert_eq!(state.prefs.last_check, 1000);
        assert!(state.showing_cached);
        state.prefs = reload(&state.prefs, Channel::Store);
        assert!(!state.prefs.check_due(next + FIRST_RETRY - 1, false));
        let retry = next + FIRST_RETRY;
        assert!(state.prefs.check_due(retry, false));
        state.accept(Err("Still offline".into()), retry);
        assert!(!state.prefs.check_due(retry + NEXT_RETRY - 1, false));
        assert!(state.prefs.check_due(retry + NEXT_RETRY, false));
        state.accept(Ok(store_report(true)), retry + NEXT_RETRY);
        assert_eq!(state.prefs.retry_at, 0);
        assert!(state.prefs.pending_notice);
        assert!(!state.prefs.check_due(retry + NEXT_RETRY + 1, false));
        state.accept(Err("Offline".into()), retry + NEXT_RETRY + DAY);
        assert!(state.prefs.cached.unwrap().available.is_some());
    }

    #[test]
    fn an_update_arriving_with_the_dialog_closed_surfaces_a_clickable_notice() {
        use super::super::tests::{click_event, test_button_center};
        let mut state = automatic_store();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let (tx, rx) = mpsc::channel();
        state.pending = Some(rx);
        tx.send(Ok(store_report(true))).unwrap();
        let mut frame = |events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(900., 800.))),
                    events,
                    ..Default::default()
                },
                |ctx| state.window(ctx, false),
            )
        };
        for _ in 0..4 {
            frame(vec![]);
        }
        let at = test_button_center(&frame(vec![]), "Later");
        for pressed in [true, false] {
            frame(click_event(at, pressed));
        }
        assert!(!state.open && !state.prefs.pending_notice);
        assert!(state.prefs.cached.as_ref().unwrap().available.is_some());
        assert!(state.prefs.check_due(state.prefs.last_check + DAY, false));
    }

    #[test]
    fn later_dismisses_just_one_store_check_and_unseen_notices_survive_restart() {
        let mut state = automatic_store();
        state.accept(Ok(store_report(true)), 1000);
        assert!(reload(&state.prefs, Channel::Store).pending_notice);
        state.acknowledge();
        state.prefs = reload(&state.prefs, Channel::Store);
        assert!(!state.prefs.pending_notice);
        assert!(!state.prefs.check_due(1000 + DAY - 1, false));
        state.accept(Ok(store_report(true)), 1000 + DAY);
        assert!(state.prefs.pending_notice);
        state.show(false);
        assert!(!state.prefs.pending_notice);
        state.prefs.automatic = false;
        state.open = false;
        state.accept(Ok(store_report(true)), 1000 + 2 * DAY);
        assert!(!state.prefs.pending_notice);
        assert!(!state.prefs.check_due(1000 + 3 * DAY, false));
    }

    #[test]
    fn interrupted_and_cross_channel_checks_never_block_the_store() {
        let mut legacy: Preferences = serde_json::from_str(
            r#"{"automatic":true,"last_check":1000,"dismissed":"Store:3.8.8.0:store-update"}"#,
        )
        .unwrap();
        legacy.restore_for(Some(Channel::Store));
        assert!(legacy.check_due(1010, false));
        let mut state = automatic_store();
        state.accept(Ok(store_report(true)), 1000);
        let other = reload(&state.prefs, Channel::Windows);
        assert!(other.check_due(1010, false) && other.cached.is_none() && !other.pending_notice);
        state.prefs.cached.as_mut().unwrap().installed = "1.0.0.0".into();
        let updated = reload(&state.prefs, Channel::Store);
        assert!(
            updated.check_due(1010, false) && updated.cached.is_none() && !updated.pending_notice
        );
        state.prefs.cached = Some(Report {
            channel: Channel::Windows,
            installed: env!("CARGO_PKG_VERSION").into(),
            available: None,
        });
        assert!(reload(&state.prefs, Channel::Store).check_due(1010, false));
        state.prefs.cached = None;
        state.accept(Err("Unavailable".into()), 1020);
        let retry = reload(&state.prefs, Channel::Store);
        assert!(!retry.check_due(1021, false));
        assert!(retry.check_due(1020 + FIRST_RETRY, false));
    }
    #[test]
    fn notes_and_store_update_controls_work_without_a_document() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut state = State::default();
        state.show(true);
        let labels = |state: &mut State, dirty: bool| {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(900., 900.))),
                    ..Default::default()
                },
                |ctx| state.window(ctx, dirty),
            );
            output.platform_output.accesskit_update.unwrap().nodes
        };
        labels(&mut state, false);
        assert!(
            labels(&mut state, false)
                .iter()
                .any(|(_, n)| n.label() == Some("What's New"))
        );
        state.show(false);
        for (result, label) in [
            (Ok(store_report(false)), "Open Microsoft Store"),
            (
                Err("Service unavailable".to_owned()),
                "Open Microsoft Store",
            ),
            (Ok(store_report(true)), "Update through Microsoft Store"),
        ] {
            state.accept(result, 1000);
            for dirty in [true, false] {
                labels(&mut state, dirty);
                let nodes = labels(&mut state, dirty);
                let button = &nodes
                    .iter()
                    .find(|(_, n)| n.label() == Some(label))
                    .unwrap()
                    .1;
                assert_eq!(button.is_disabled(), dirty);
                assert!(
                    !nodes
                        .iter()
                        .any(|(_, n)| n.label() == Some("Download Windows update"))
                );
            }
        }
    }
}
