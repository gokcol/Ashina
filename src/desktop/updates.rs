//! Non-blocking update checks and offline release notes.
use super::*;
use mypdf_milestone0::updates::{self as release, Channel, Edition, Report};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

// Only fixed website fragments leave the app, never PDF paths, selections or script names.
fn open_video_tutorials(ctx: &egui::Context, topic: &'static str) {
    ctx.open_url(egui::OpenUrl::new_tab(format!(
        "https://ashina.gokcol.online/#{topic}"
    )));
}

#[cfg(windows)]
fn open_microsoft_store(owner: Option<isize>, destination: &str) -> Result<(), String> {
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

    // egui's OpenUrl is a browser action. Dispatch this fixed protocol URI
    // through Windows so the registered Store app receives it directly.
    let uri: Vec<_> = destination.encode_utf16().chain([0]).collect();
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
fn open_microsoft_store(_: Option<isize>, _: &str) -> Result<(), String> {
    Err("Microsoft Store updates are available on Windows.".into())
}

mod card;
mod highlights;
#[cfg(test)]
mod tests;

const DAY: u64 = 24 * 60 * 60;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Preferences {
    automatic: bool,
    last_check: u64,
    // Written before dispatch so an interrupted or failed request cannot
    // trigger another automatic check on the next launch.
    last_attempt: u64,
    seen_notes: String,
    pending_notice: bool,
    cached: Option<Report>,
}

impl Preferences {
    fn restore_for(&mut self, channel: Option<Channel>) {
        // Older builds included a changelog hash. A wording change alone
        // should not prompt someone who already read this release's notes.
        if let Some((version, _)) = self.seen_notes.split_once(':') {
            self.seen_notes = version.to_owned();
        }
        if self
            .cached
            .as_ref()
            .is_some_and(|report| !channel.is_some_and(|c| report.valid_for(c)))
        {
            self.cached = None;
        }
        // Legacy preferences could have a time without a completed result.
        if self.cached.is_none() {
            self.last_check = 0;
        }
        self.automatic &= channel.is_some_and(|c| c.edition().can_check());
        self.pending_notice &=
            self.automatic && self.cached.as_ref().is_some_and(|r| r.available.is_some());
    }

    fn check_due(&self, at: u64) -> bool {
        let last = self.last_attempt.max(self.last_check);
        self.automatic && (last == 0 || at.saturating_sub(last) >= DAY)
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum View {
    About,
    Help,
    Notes,
    Update,
    Privacy,
}

pub(super) struct State {
    view: Option<View>,
    edition: Edition,
    prefs: Preferences,
    root: Option<PathBuf>,
    pending: Option<mpsc::Receiver<Result<Report, String>>>,
    error: Option<String>,
    preference_error: Option<String>,
    action_error: Option<String>,
    copied_until: Option<Instant>,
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
            view: None,
            edition: channel.map_or(Edition::Sideloaded, Channel::edition),
            prefs,
            root,
            pending: None,
            error: None,
            preference_error,
            action_error: None,
            copied_until: None,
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
        self.edition = channel.edition();
        self.show(View::Update);
        let suffix = match channel {
            Channel::Windows => "-Setup.exe",
            Channel::WindowsArm => "-Setup-arm64.exe",
            Channel::MacArm => ".dmg",
            Channel::MacIntel => "-intel.dmg",
            Channel::Store => "",
            _ => panic!("no updates for this edition"),
        };
        let url = if channel == Channel::Store {
            release::STORE_URL.into()
        } else {
            format!(
                "{}/download/v4.0.3/Ashina-4.0.3{suffix}",
                release::RELEASES_URL
            )
        };
        self.prefs.cached = Some(Report {
            channel,
            installed: channel.installed_version().into(),
            available: Some(release::Available {
                version: (channel != Channel::Store).then(|| "4.0.3".into()),
                notes: "Improved image editing and page sizing.\n\n• Resize individual pages.\n• Drag image handles at the page edges.".into(),
                url,
            }),
        });
    }
    fn persist(&mut self) {
        if let Some(root) = &self.root {
            self.preference_error = preferences::save(root, "updates.json", &self.prefs)
                .err()
                .map(|e| format!("Could not save update preferences: {e}"));
        }
    }

    pub(super) fn is_open(&self) -> bool {
        self.view.is_some()
    }

    fn show(&mut self, view: View) {
        self.view = Some(view);
        self.action_error = None;
        self.copied_until = None;
        match view {
            View::Notes => self.dismiss_notes(),
            View::Update => self.acknowledge(),
            _ => {}
        }
    }

    fn dismiss_notes(&mut self) {
        if self.prefs.seen_notes != release::VERSION {
            self.prefs.seen_notes = release::VERSION.into();
            self.persist();
        }
    }

    fn acknowledge(&mut self) {
        if std::mem::take(&mut self.prefs.pending_notice) {
            self.persist();
        }
    }

    fn start(&mut self, ctx: &egui::Context, automatic: bool) {
        if self.pending.is_some() || !self.edition.can_check() {
            return;
        }
        self.error = None;
        self.action_error = None;
        self.prefs.last_attempt = now();
        self.prefs.cached = None;
        self.prefs.pending_notice = false;
        self.persist();
        if automatic && self.preference_error.is_some() {
            // Without a durable attempt time, a restart could repeat this check.
            return;
        }
        #[cfg(not(test))]
        let request = release::prepare(self.window_handle);
        // Exercise the worker and UI offline without opening a native Store.
        #[cfg(test)]
        let request: anyhow::Result<release::PendingCheck> =
            Ok(Box::pin(async { anyhow::bail!("Offline") }));
        let pending = match request {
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
        self.prefs.last_attempt = at;
        match result {
            Ok(report) => {
                self.prefs.last_check = at;
                self.prefs.pending_notice = self.prefs.automatic
                    && self.view != Some(View::Update)
                    && report.available.is_some();
                self.prefs.cached = Some(report);
                self.error = None;
            }
            Err(error) => {
                self.prefs.cached = None;
                self.prefs.pending_notice = false;
                self.error = Some(error);
            }
        }
        self.persist();
    }

    fn poll(&mut self, ctx: &egui::Context, idle: bool) {
        if let Some(result) = self.pending.as_ref().and_then(|rx| match rx.try_recv() {
            Ok(r) => Some(r),
            Err(mpsc::TryRecvError::Disconnected) => {
                Some(Err("Update checker stopped. Please try again.".into()))
            }
            Err(mpsc::TryRecvError::Empty) => None,
        }) {
            self.pending = None;
            // A check is discovery only. In particular, do not start Sparkle
            // or present a native dialog when a background result arrives.
            self.accept(result, now());
        }
        if !self.prefs.automatic || !self.edition.can_check() {
            return;
        }
        if self.next_tick <= Instant::now() && idle && self.pending.is_none() {
            self.next_tick = Instant::now() + Duration::from_secs(60);
            if self.prefs.check_due(now()) {
                self.start(ctx, true);
            }
        }
        ctx.request_repaint_after(Duration::from_secs(60));
    }

    fn check(&mut self, ctx: &egui::Context) {
        if self.edition == Edition::MacAppStore {
            #[cfg(all(target_os = "macos", feature = "mac-app-store", not(test)))]
            {
                use objc2_app_kit::NSWorkspace;
                use objc2_foundation::{NSString, NSURL};
                let uri = NSString::from_str(release::MAC_APP_STORE_URL);
                if !NSURL::URLWithString(&uri)
                    .is_some_and(|url| NSWorkspace::sharedWorkspace().openURL(&url))
                {
                    self.show(View::Update);
                    self.action_error = Some(
                        "Could not open the App Store. Open Updates in the App Store app.".into(),
                    );
                }
            }
            return;
        }
        self.show(View::Update);
        self.start(ctx, false);
    }
}

impl Viewer {
    // A workflow can cover the document entirely, even when launched from Home.
    // Its native Help menu may open a browser without dismissing the workflow.
    fn workflow_tutorial(&self) -> Option<&'static str> {
        if self.sharing.is_open() {
            Some("export-share")
        } else if self.editor.collections.is_open() {
            Some("stamps")
        } else if self.shrink.is_some()
            || self.ocr_confirm
            || self.ocr_result.is_some()
            || self.compare_chooser.is_some()
        {
            Some("pdf-tools")
        } else {
            self.productivity.automation_tutorial()
        }
    }

    fn video_topic(&self, ctx: &egui::Context) -> &'static str {
        use editing::{Mode, Tool};
        if let Some(topic) = self.workflow_tutorial() {
            return topic;
        }
        if self.home.visible || !self.active_document_ready() {
            return "tutorials";
        }
        if self.comparison.is_some() {
            return "pdf-tools";
        }
        if self.zen.is_some() || (self.inspector && self.translation.open && !self.digital_docked())
        {
            return "translate-zen";
        }
        if self.inspector && self.signature_panel_open() {
            return "signatures";
        }
        match self.editor.mode {
            Mode::Read | Mode::Pages => "reading",
            Mode::Edit => "editing",
            Mode::Annotate => {
                let stamp_selected = if self.editor.library_open {
                    self.inspector && !self.touch_settings_active(ctx)
                } else {
                    matches!(self.mark_inspector_content(), Some((Icon::Stamp, _)))
                };
                if self.editor.tool == Tool::Asset || stamp_selected {
                    "stamps"
                } else {
                    "annotations"
                }
            }
            Mode::Draw => "drawing",
            Mode::Forms => "forms",
            Mode::Sign => "signatures",
            Mode::Convert => "export-share",
        }
    }

    fn information_blocked(&self, ctx: &egui::Context, video: bool) -> bool {
        let workflow_video = video && self.workflow_tutorial().is_some();
        (!workflow_video && (self.workbench_owns_shortcuts() || self.productivity.recording()))
            || self.editor.voice.recorder.is_some()
            || self.editor.voice.pending_permission
            || self.editor.signature_open
            || (!video && self.editor.library_open)
            || self.editor.selection_dialog_open()
            || self.digital.busy
            || self.digital.open && !self.digital_docked()
            || self.recovery.open
            || self.close_intent.is_some()
            || self.link_confirm.is_some()
            || self.accessible_text
            || self.table.chooser
            || self.redaction.active
            || self.content.busy
            || self.organizer.busy
            // The palette removes itself before dispatching a result. egui retains
            // its layer until the end of the frame, unlike its visibility flag.
            || (!workflow_video && ctx.memory(|m| m.top_modal_layer().is_some_and(|l| l.id != workbench::palette_id())))
    }

    pub(super) fn update_action(&mut self, action: &str, ctx: &egui::Context) -> bool {
        let open = self.updates.is_open();
        if !matches!(
            action,
            "about" | "help" | "video_tutorials" | "whats_new" | "check_updates"
        ) {
            if open && matches!(action, "close" | "quit" | "settings") {
                self.updates.view = None;
                return action == "close";
            }
            // Do not let a native menu accelerator modify an obscured PDF.
            return open;
        }
        if !open && self.information_blocked(ctx, action == "video_tutorials") {
            return true;
        }
        match action {
            "about" => self.updates.show(View::About),
            "help" => self.updates.show(View::Help),
            "video_tutorials" => open_video_tutorials(ctx, self.video_topic(ctx)),
            "whats_new" => self.updates.show(View::Notes),
            _ => self.updates.check(ctx),
        }
        true
    }

    pub(super) fn updates_window(&mut self, ctx: &egui::Context) {
        #[cfg(all(target_os = "macos", not(feature = "mac-app-store")))]
        if super::mac_updater::take_quit_request() {
            self.updates.view = None;
            self.request_close(None, ctx);
        }
        let idle = !self.updates.is_open()
            && !self.information_blocked(ctx, false)
            && !self.editor.text_editing
            && self.content.pending_text().is_none()
            && !egui::Popup::is_any_open(ctx)
            && self.save_batch.is_none()
            && self.zen.is_none();
        self.updates.poll(
            ctx,
            idle && !ctx.wants_keyboard_input() && !ctx.input(|i| i.pointer.any_down()),
        );
        if idle {
            self.updates.badge(ctx, self.home.visible);
        }
        if self.updates.is_open() {
            let unsaved = self.updates.view == Some(View::Update)
                && (self
                    .tabs
                    .iter()
                    .any(|t| self.document_needs_save(t) || self.table.has_editor(t.id))
                    || self.content.busy
                    || self.organizer.busy);
            let topic = self.video_topic(ctx);
            self.updates
                .window_with_store(ctx, unsaved, topic, open_microsoft_store);
        }
    }
}
