//! Restore file-backed tabs without storing document bytes, search terms or passwords.
use super::*;
use mypdf_milestone0::home::ReadingState;
use serde::{Deserialize, Serialize};
const DEFAULT_TAB_LIMIT: usize = 32;
pub(super) const MAX_TAB_LIMIT: usize = 64;
const GROUP_TIP_THRESHOLD: usize = 10;

mod inactive;
pub(super) use inactive::timestamp;

#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub(super) struct SavedTab {
    #[serde(default)]
    pub last_used: u64,
    pub path: PathBuf,
    pub view: ReadingState,
    #[serde(default)]
    pub document_group: u64,
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
struct Saved {
    enabled: bool,
    tab_limit: usize,
    group_tip_seen: bool,
    inactive: inactive::Policy,
    tabs: Vec<SavedTab>,
    active: Option<PathBuf>,
    home: bool,
    panels: panels::Layout,
    sidebar: bool,
    inspector: bool,
    outline: bool,
    groups: Vec<tabs::Group>,
    active_group: u64,
}
impl Default for Saved {
    fn default() -> Self {
        Self {
            enabled: true,
            tab_limit: DEFAULT_TAB_LIMIT,
            group_tip_seen: false,
            inactive: Default::default(),
            tabs: vec![],
            active: None,
            home: true,
            panels: panels::Layout::default(),
            sidebar: false,
            inspector: true,
            outline: false,
            groups: tabs::State::default().groups,
            active_group: 0,
        }
    }
}
// The file is deliberately empty. It records an interrupted launch without
// storing panic messages, document names or document bytes. A live instance
// keeps the lock until the UI actually exits.
struct Launch {
    marker: PathBuf,
    _lock: std::fs::File,
}

impl Launch {
    fn begin(root: &std::path::Path) -> std::io::Result<(Self, bool)> {
        use std::fs::File;
        std::fs::create_dir_all(root)?;
        let marker = root.join("desktop.running");
        let (lock, interrupted) = match File::create_new(&marker) {
            Ok(f) => (f, false),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if !marker.symlink_metadata()?.is_file() {
                    return Err(std::io::Error::other("Invalid session marker"));
                }
                (File::open(&marker)?, true)
            }
            Err(e) => return Err(e),
        };
        lock.try_lock()?;
        Ok((
            Self {
                marker,
                _lock: lock,
            },
            interrupted,
        ))
    }

    fn finish(self) {
        let _ = std::fs::remove_file(&self.marker);
    }
}

pub(super) struct State {
    launch: Option<Launch>,
    pub(super) interrupted: bool,
    pub root: PathBuf,
    saved: Saved,
    tab_limit: usize,
    group_tip_seen: bool,
    group_tip_until: Option<f64>,
    inactive: inactive::Tracker,
    last: Option<std::time::Instant>,
    pub closed: Vec<SavedTab>,
    pub options: bool,
    error: Option<String>,
    #[cfg(test)]
    _temporary: tempfile::TempDir,
}
impl State {
    pub(super) fn finish_launch(&mut self) {
        if let Some(launch) = self.launch.take() {
            launch.finish();
        }
    }

    pub(super) fn can_open(&self, count: usize) -> bool {
        count < self.tab_limit
    }

    pub(super) fn limit_message(&self) -> String {
        format!(
            "Tab limit reached ({}). Close a tab or change the limit in Settings → Appearance.",
            self.tab_limit
        )
    }

    pub(super) fn set_tab_limit(&mut self, value: usize) {
        self.tab_limit = value.clamp(1, MAX_TAB_LIMIT);
    }

    pub(super) fn tab_settings(&mut self, ui: &mut egui::Ui, count: usize) {
        ui.horizontal_wrapped(|ui| {
            let label = ui.label("Maximum open tabs");
            let mut value = self.tab_limit;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = ui::control_gap(2.);
                if ui
                    .add_enabled(
                        value > 1,
                        ActionButton::new(Icon::Minus, "Decrease tab limit").compact(),
                    )
                    .clicked()
                {
                    value -= 1;
                }
                ui::numeric_value(
                    ui,
                    egui::DragValue::new(&mut value)
                        .range(1..=MAX_TAB_LIMIT)
                        .speed(0.2),
                )
                .labelled_by(label.id);
                if ui
                    .add_enabled(
                        value < MAX_TAB_LIMIT,
                        ActionButton::new(Icon::Plus, "Increase tab limit").compact(),
                    )
                    .clicked()
                {
                    value += 1;
                }
            });
            self.set_tab_limit(value);
            if self.tab_limit != DEFAULT_TAB_LIMIT && ui.small_button("Reset to 32").clicked() {
                self.tab_limit = DEFAULT_TAB_LIMIT;
            }
        });
        if count > self.tab_limit {
            ui.weak("Open tabs stay open. Close some tabs before opening more.");
        } else {
            ui.weak("Applies across all tab groups. More open PDFs use more memory.");
        }
        ui.add_space(6.);
        self.inactive.settings(ui);
    }

    // Only mark this as seen when the status bar has room and no other
    // message needs it. Persist the flag in the normal workspace checkpoint.
    pub(super) fn show_group_tip(&mut self, count: usize, now: f64) -> bool {
        if count < GROUP_TIP_THRESHOLD {
            self.group_tip_until = None;
            return false;
        }
        if !self.group_tip_seen {
            self.group_tip_seen = true;
            self.group_tip_until = Some(now + 12.);
        }
        self.group_tip_until.is_some_and(|until| now < until)
    }

    pub(super) fn restore_panels(&self, ctx: &egui::Context) {
        self.saved.panels.restore(ctx);
    }
    pub(super) fn invalidate(&mut self) {
        self.last = None;
    }
    pub fn new() -> Self {
        #[cfg(test)]
        let temporary = tempfile::tempdir().unwrap();
        #[cfg(test)]
        let root = temporary.path().to_path_buf();
        #[cfg(not(test))]
        let root = mypdf_milestone0::assets::data_directory();
        let (saved, error) = match preferences::load::<Saved>(&root, "workspace.json") {
            Ok(mut s) => {
                s.tab_limit = s.tab_limit.clamp(1, MAX_TAB_LIMIT);
                s.tabs.truncate(MAX_TAB_LIMIT);
                s.tabs.retain(|t| t.path.is_absolute() && t.view.valid());
                (s, None)
            }
            Err(e) => (Saved::default(), Some(e.to_string())),
        };
        let (launch, interrupted) = match Launch::begin(&root) {
            Ok((marker, interrupted)) => (Some(marker), interrupted),
            Err(_) => (None, true), // Cannot establish a safe automatic restore.
        };
        Self {
            launch,
            interrupted,
            root,
            tab_limit: saved.tab_limit,
            group_tip_seen: saved.group_tip_seen,
            group_tip_until: None,
            inactive: inactive::Tracker::new(saved.inactive),
            saved,
            last: None,
            closed: vec![],
            options: false,
            error,
            #[cfg(test)]
            _temporary: temporary,
        }
    }
}
impl Viewer {
    pub(super) fn restore_tab_groups(&mut self) {
        self.tab_controls.groups = self.workspace.saved.groups.clone();
        let mut ungrouped = self
            .tab_controls
            .groups
            .iter()
            .find(|g| g.id == 0)
            .cloned()
            .unwrap_or_else(|| tabs::State::default().groups.remove(0));
        ungrouped.name = "Ungrouped".into();
        // Retain a permanent fallback and ignore malformed/duplicate saved IDs.
        self.tab_controls
            .groups
            .retain(|g| g.id != 0 && !g.name.trim().is_empty());
        self.tab_controls.groups.truncate(31);
        let mut ids = HashSet::new();
        self.tab_controls.groups.retain(|g| ids.insert(g.id));
        self.tab_controls.groups.insert(0, ungrouped);
    }
    pub(super) fn restore_workspace(&mut self, ctx: &egui::Context) {
        self.restore_tab_groups();
        if self.workspace.interrupted {
            self.workspace.closed.clone_from(&self.workspace.saved.tabs);
            self.home.visible = true;
            return;
        }
        if !self.workspace.saved.enabled {
            return;
        }
        let saved = self.workspace.saved.clone();
        let mut missing = 0;
        let mut available: Vec<_> = saved
            .tabs
            .into_iter()
            .filter(|entry| {
                let found = entry.path.is_file();
                missing += usize::from(!found);
                found
            })
            .collect();
        // A reduced limit must not displace the last active document.
        let limit = self.workspace.tab_limit;
        let skipped = available.len().saturating_sub(limit);
        if let Some(i) = available
            .iter()
            .position(|t| Some(&t.path) == saved.active.as_ref())
            && i >= limit
        {
            available.swap(i, limit - 1);
        }
        for entry in available.into_iter().take(limit) {
            self.restore_tab(entry, ctx);
        }
        if let Some(i) = self
            .tabs
            .iter()
            .position(|t| Some(&t.path) == saved.active.as_ref())
        {
            self.active = i;
        }
        self.home.visible = saved.home || self.tabs.is_empty();
        let group = if saved.groups.iter().any(|g| g.id == saved.active_group) {
            saved.active_group
        } else {
            0
        };
        // Opening files during restore temporarily activates each one.
        self.home.visible = true;
        self.switch_group(group);
        if let Some(i) = self
            .tabs
            .iter()
            .position(|t| Some(&t.path) == saved.active.as_ref() && t.document_group == group)
        {
            self.active = i;
        }
        self.home.visible |= saved.home;
        self.sidebar = saved.sidebar;
        self.inspector = saved.inspector;
        self.outline = saved.outline;
        if skipped > 0 {
            self.status = Some((
                format!(
                    "Restored {limit} tabs. Skipped {skipped} because of the tab limit in Settings → Appearance."
                ),
                false,
            ));
        } else if missing > 0 {
            self.status = Some((
                format!("Restored workspace; {missing} unavailable file(s) were skipped"),
                false,
            ));
        }
    }
    fn restore_tab(&mut self, entry: SavedTab, ctx: &egui::Context) {
        self.open(entry.path.clone(), ctx);
        if let Some(t) = self.tabs.iter_mut().find(|t| t.path == entry.path) {
            if entry.last_used != 0 {
                t.last_used = entry.last_used.min(timestamp());
            }
            t.document_group = if self
                .tab_controls
                .groups
                .iter()
                .any(|g| g.id == entry.document_group)
            {
                entry.document_group
            } else {
                0
            };
            t.view_preferences = entry.view.for_reopen();
            t.reading_options = t.view_preferences.options;
            t.page_layout = reading::PageLayout::from_code(t.view_preferences.layout);
            t.restore_view = true;
        }
    }
    pub(super) fn reopen_closed(&mut self, ctx: &egui::Context) {
        if !self.workspace.can_open(self.tabs.len()) {
            self.status = Some((self.workspace.limit_message(), true));
            return;
        }
        if let Some(entry) = self.workspace.closed.pop() {
            if entry.path.is_file() {
                self.restore_tab(entry, ctx);
            } else {
                self.status = Some(("The closed document is no longer available".into(), true));
            }
        }
    }
    pub(super) fn remember_workspace(&mut self, ctx: &egui::Context) {
        if self.workspace.launch.is_none() {
            return;
        }
        // Preserve the previous session until the user opens a replacement
        // or quits cleanly. An interrupted launch must not erase its own history.
        if self.workspace.interrupted && self.tabs.is_empty() && !self.exit_approved {
            return;
        }
        // Atomic preference writes can stall a scrolling frame, especially on
        // Windows. Defer them while the view moves, retaining a bounded checkpoint
        // and the synchronous flush on approved exit.
        let now = std::time::Instant::now();
        if !self.exit_approved
            && self.reading_memory.settling(now)
            && self.workspace.last.is_some_and(|last| {
                now.saturating_duration_since(last) < reading::READING_SAVE_CHECKPOINT
            })
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(600));
            return;
        }
        if !self.exit_approved
            && self
                .workspace
                .last
                .is_some_and(|t| t.elapsed().as_secs() < 2)
        {
            ctx.request_repaint_after(std::time::Duration::from_secs(2));
            return;
        }
        self.workspace.last = Some(std::time::Instant::now());
        self.sync_tab_group();
        let next = Saved {
            enabled: self.workspace.saved.enabled,
            tab_limit: self.workspace.tab_limit,
            group_tip_seen: self.workspace.group_tip_seen,
            inactive: self.workspace.inactive.policy,
            tabs: self
                .tabs
                .iter()
                // Opening a path checks availability. Avoid synchronous network
                // file queries on the UI thread during the periodic checkpoint.
                .filter(|t| t.has_destination && t.path.is_absolute())
                .map(|t| SavedTab {
                    last_used: t.last_used,
                    document_group: t.document_group,
                    path: t.path.clone(),
                    view: t.view_preferences.for_reopen(),
                })
                .collect(),
            active: self.tabs.get(self.active).map(|t| t.path.clone()),
            home: self.home.visible,
            panels: panels::Layout::capture(ctx),
            sidebar: self.sidebar,
            inspector: self.inspector,
            outline: self.outline,
            groups: self.tab_controls.groups.clone(),
            active_group: self.tab_controls.current_group,
        };
        if next != self.workspace.saved && self.workspace.error.is_none() {
            match preferences::save(&self.workspace.root, "workspace.json", &next) {
                Ok(()) => self.workspace.saved = next,
                Err(e) => self.workspace.error = Some(e.to_string()),
            }
        }
    }
    pub(super) fn workspace_window(&mut self, ctx: &egui::Context) {
        if !self.workspace.options {
            return;
        }
        let mut open = true;
        ui::window(ctx, "Workspace").open(&mut open).resizable(false).show(ctx,|ui|{
            ui::window_escape(ui);
            let mut enabled=self.workspace.saved.enabled;
            if ui.checkbox(&mut enabled,"Reopen my documents when Ashina starts").changed() {
                let mut saved=self.workspace.saved.clone();saved.enabled=enabled;
                match preferences::save(&self.workspace.root,"workspace.json",&saved) {Ok(())=>self.workspace.saved=saved,Err(e)=>self.workspace.error=Some(e.to_string())}
            }
            self.workspace.tab_settings(ui, self.tabs.len());
            ui.weak("Remembers tabs, reading positions and panels locally.\nSave your edits before closing. Recovery copies are temporary.");
            if ui.add_enabled(!self.workspace.closed.is_empty(),ActionButton::new(Icon::Undo,"Reopen Closed Tab")).clicked(){self.reopen_closed(ctx);}
            if let Some(error)=&self.workspace.error {ui.colored_label(theme::danger(),error);}
        });
        self.workspace.options = open;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interrupted_session_skips_automatic_open_and_clean_exit_resets_it() {
        let root = tempfile::tempdir().unwrap();
        let (launch, interrupted) = Launch::begin(root.path()).unwrap();
        assert!(!interrupted);
        assert!(
            Launch::begin(root.path()).is_err(),
            "a live instance owns the lock"
        );
        drop(launch);
        let (launch, interrupted) = Launch::begin(root.path()).unwrap();
        assert!(interrupted);
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        let path = root.path().join("previous.pdf");
        std::fs::write(&path, mypdf_milestone0::convert::blank(200., 300.).unwrap()).unwrap();
        app.workspace.saved.tabs.push(SavedTab {
            path: path.clone(),
            last_used: 0,
            view: Default::default(),
            document_group: 0,
        });
        app.workspace.interrupted = interrupted;
        app.restore_workspace(&ctx);
        assert!(app.home.visible && app.tabs.is_empty());
        app.remember_workspace(&ctx);
        assert_eq!(app.workspace.saved.tabs.len(), 1);
        assert_eq!(app.workspace.closed.len(), 1);
        app.open(path, &ctx);
        assert_eq!(app.tabs.len(), 1, "explicit file opens still work");
        launch.finish();
        let (fresh, interrupted) = Launch::begin(root.path()).unwrap();
        assert!(!interrupted);
        fresh.finish();
    }

    #[test]
    fn tab_limit_stepper_changes_resets_and_stops_at_bounds() {
        use super::super::tests::{click_event, test_button_center};
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut state = State::new();
        let frame = |state: &mut State, events| {
            ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| state.tab_settings(ui, 3));
                },
            )
        };
        let click = |state: &mut State, label| {
            frame(state, vec![]);
            let pos = test_button_center(&frame(state, vec![]), label);
            for pressed in [true, false] {
                frame(state, click_event(pos, pressed));
            }
        };
        click(&mut state, "Increase tab limit");
        assert_eq!(state.tab_limit, DEFAULT_TAB_LIMIT + 1);
        click(&mut state, "Decrease tab limit");
        assert_eq!(state.tab_limit, DEFAULT_TAB_LIMIT);
        for (limit, label) in [
            (1, "Decrease tab limit"),
            (MAX_TAB_LIMIT, "Increase tab limit"),
        ] {
            state.set_tab_limit(limit);
            click(&mut state, label);
            assert_eq!(state.tab_limit, limit);
            click(&mut state, "Reset to 32");
            assert_eq!(state.tab_limit, DEFAULT_TAB_LIMIT);
        }
    }

    #[test]
    fn limits_are_global_and_lowering_one_never_discards_open_edits() {
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        let legacy: Saved = serde_json::from_str(r#"{"enabled":true}"#).unwrap();
        assert_eq!(legacy.tab_limit, 32);
        assert!(!legacy.group_tip_seen);
        assert!(app.workspace.can_open(31));
        assert!(!app.workspace.can_open(32));
        app.workspace.set_tab_limit(99);
        assert!(app.workspace.can_open(63));
        assert!(!app.workspace.can_open(64));
        app.workspace.set_tab_limit(2);
        app.new_blank(&ctx);
        app.tabs[0].document_group = 1;
        app.new_blank(&ctx);
        app.workspace.set_tab_limit(0);
        assert!(app.workspace.can_open(0));
        assert!(!app.workspace.can_open(1));
        let paths: Vec<_> = app.tabs.iter().map(|t| t.path.clone()).collect();
        assert_eq!(paths.len(), 2);
        app.new_blank(&ctx);
        assert!(app.status.as_ref().unwrap().1);
        assert!(app.tabs.iter().map(|t| &t.path).eq(&paths));
        app.open(paths[0].clone(), &ctx);
        assert_eq!(app.active, 0, "existing tabs can still be activated");
        app.workspace.set_tab_limit(3);
        app.new_blank(&ctx);
        assert_eq!(app.tabs.len(), 3);
    }

    #[test]
    fn tab_tip_and_limit_survive_relaunch_and_restore_prefers_the_active_file() {
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        assert!(!app.workspace.show_group_tip(9, 0.));
        assert!(app.workspace.show_group_tip(10, 1.));
        assert!(app.workspace.show_group_tip(12, 2.));
        assert!(!app.workspace.show_group_tip(11, 14.));
        assert!(!app.workspace.show_group_tip(9, 15.));
        assert!(!app.workspace.show_group_tip(10, 16.));
        let root = tempfile::tempdir().unwrap();
        let input = mypdf_milestone0::convert::blank(400., 600.).unwrap();
        for i in 0..18 {
            let path = root.path().join(format!("session-{i}.pdf"));
            std::fs::write(&path, &input).unwrap();
            app.open(path, &ctx);
        }
        assert_eq!(app.tabs.len(), 18);
        let last = app.tabs[17].path.clone();
        app.workspace.set_tab_limit(3);
        app.remember_workspace(&ctx);
        let saved: Saved = preferences::load(&app.workspace.root, "workspace.json").unwrap();
        assert!(saved.group_tip_seen);
        assert_eq!(saved.tab_limit, 3);
        assert_eq!(saved.tabs.len(), 18);
        let mut reopened = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        reopened.workspace.tab_limit = saved.tab_limit;
        reopened.workspace.group_tip_seen = saved.group_tip_seen;
        reopened.workspace.saved = saved;
        reopened.restore_workspace(&ctx);
        assert!(!reopened.workspace.show_group_tip(10, 0.));
        assert_eq!(reopened.tabs.len(), 3);
        assert_eq!(reopened.tabs[reopened.active].path, last);
    }

    #[test]
    fn grouped_workspace_round_trips_order_membership_and_active_documents() {
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        let root = tempfile::tempdir().unwrap();
        for i in 0..4 {
            let path = root.path().join(format!("group-document-{i}.pdf"));
            std::fs::write(&path, mypdf_milestone0::convert::blank(500., 700.).unwrap()).unwrap();
            app.open(path, &ctx);
        }
        app.tab_controls.groups.push(tabs::Group {
            id: 1,
            name: "Work".into(),
            active: Some(app.tabs[1].path.clone()),
        });
        app.tabs[0].document_group = 1;
        app.tabs[1].document_group = 1;
        app.switch_group(1);
        app.active = 1;
        app.sync_tab_group();
        let active_path = app.tabs[1].path.clone();
        app.switch_group(0);
        app.active = 2;
        app.remember_workspace(&ctx);
        let raw = std::fs::read_to_string(app.workspace.root.join("workspace.json")).unwrap();
        let saved: Saved = serde_json::from_str(&raw).unwrap();
        let expected: Vec<_> = app
            .tabs
            .iter()
            .map(|t| (t.path.clone(), t.document_group))
            .collect();
        let mut restored = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        restored.workspace.saved = saved;
        restored.restore_workspace(&ctx);
        assert_eq!(
            restored
                .tabs
                .iter()
                .map(|t| (t.path.clone(), t.document_group))
                .collect::<Vec<_>>(),
            expected
        );
        assert_eq!(restored.tab_controls.current_group, 0);
        assert_eq!(restored.active, 2);
        restored.switch_group(1);
        assert_eq!(restored.tabs[restored.active].path, active_path);
        restored.close(restored.active);
        restored.reopen_closed(&ctx);
        assert_eq!(restored.tabs[restored.active].document_group, 1);
        assert_eq!(restored.tabs[restored.active].path, active_path);
        let legacy: Saved = serde_json::from_str(r#"{"enabled":true,"tabs":[]}"#).unwrap();
        assert_eq!(legacy.groups[0].name, "Ungrouped");
    }
    #[test]
    fn workspace_restores_order_active_tab_views_and_closed_tabs_without_capturing_content() {
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        let root = tempfile::tempdir().unwrap();
        let first = root.path().join("one.pdf");
        let second = root.path().join("two.pdf");
        let bytes = mypdf_milestone0::convert::blank(500., 700.).unwrap();
        std::fs::write(&first, &bytes).unwrap();
        std::fs::write(&second, &bytes).unwrap();
        let first = first.canonicalize().unwrap();
        let second = second.canonicalize().unwrap();
        app.open(first.clone(), &ctx);
        app.open(second.clone(), &ctx);
        app.active = 0;
        app.tabs[0].view_preferences.scale = Some(1.75);
        app.sidebar = false;
        app.inspector = true;
        app.home.visible = false;
        app.remember_workspace(&ctx);
        let raw = std::fs::read_to_string(app.workspace.root.join("workspace.json")).unwrap();
        assert!(!raw.contains("%PDF"));
        assert!(!raw.contains("password"));
        let saved: Saved = serde_json::from_str(&raw).unwrap();
        assert_eq!(saved.active, Some(first.clone()));
        assert_eq!(saved.tabs.len(), 2);
        app.tabs.clear();
        app.workspace.saved = saved;
        app.restore_workspace(&ctx);
        assert_eq!(app.tabs[0].path, first);
        assert_eq!(app.tabs[1].path, second);
        assert_eq!(app.active, 0);
        assert_eq!(app.tabs[0].view_preferences.scale, Some(1.75));
        assert!(!app.sidebar);
        app.close(1);
        assert_eq!(app.tabs.len(), 1);
        app.reopen_closed(&ctx);
        assert_eq!(app.tabs.len(), 2);
        assert_eq!(app.tabs[1].path, second);
    }
}
