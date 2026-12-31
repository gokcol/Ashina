//! Autosave work runs on one serial I/O worker, independent of rendering.
use super::*;
use mypdf_milestone0::{
    annotations,
    recovery::{Entry, Store},
    security::Protection,
};
use std::time::{Duration, Instant};

enum Command {
    Write {
        id: u64,
        path: PathBuf,
        revision: u64,
        page: usize,
        source: Arc<[u8]>,
        annotations: Vec<annotations::Annotation>,
        /// The signed file that edits of an unlocked signed PDF are appended to.
        original: Option<Arc<[u8]>>,
        protection: Option<Protection>,
    },
    Clear(u64),
    Shown(Vec<Entry>),
    Restore(Entry),
    Preview(Entry),
    Remove(Entry),
    Shutdown(mpsc::Sender<()>),
}
enum Event {
    Scanned {
        fresh: Vec<Entry>,
        previous: Vec<Entry>,
        warnings: Vec<String>,
    },
    Written(u64, u64, Result<(), String>),
    Restored(Entry, Result<RestoredPdf, String>),
    Removed(PathBuf, Result<(), String>),
    Previewed(PathBuf, Result<Preview<egui::ColorImage>, String>),
    Error(String),
}
impl Event {
    fn scan(store: &mut Store) -> Self {
        match store.scan() {
            Ok((entries, warnings)) => {
                let (previous, fresh) = entries.into_iter().partition(|e| store.was_shown(e));
                Self::Scanned {
                    fresh,
                    previous,
                    warnings,
                }
            }
            Err(e) => Self::Error(format!("Recovery scan failed: {e:#}")),
        }
    }
}
fn snapshot_details(entry: &Entry) -> String {
    let time = i64::try_from(entry.metadata.updated)
        .ok()
        .and_then(|t| time::OffsetDateTime::from_unix_timestamp(t).ok())
        .map(|t| {
            format!(
                "{:04}-{:02}-{:02} · {:02}:{:02}:{:02} UTC",
                t.year(),
                t.month() as u8,
                t.day(),
                t.hour(),
                t.minute(),
                t.second()
            )
        })
        .unwrap_or_else(|| "Time unavailable".into());
    format!("{time}  ·  Page {}", entry.metadata.page.saturating_add(1))
}

fn discard_message(entry: &Entry) -> String {
    format!(
        "{}\n{}\n\nThis removes the unsaved changes in this copy. Your original PDF stays untouched.",
        entry.metadata.original.display(),
        snapshot_details(entry)
    )
}

struct Preview<T> {
    image: T,
    page: usize,
    pages: usize,
    bytes: usize,
}

impl Preview<egui::ColorImage> {
    fn render(bytes: Vec<u8>, page: usize) -> anyhow::Result<Self> {
        anyhow::ensure!(
            !lopdf::Document::load_mem(&bytes)?.is_encrypted(),
            "Restore this copy and enter its password to view it."
        );
        let length = bytes.len();
        let (image, pages) = home::preview_page(bytes, page)?;
        Ok(Self {
            image,
            page: page.min(pages - 1),
            pages,
            bytes: length,
        })
    }
}

struct RestoredPdf {
    bytes: Vec<u8>,
    signed: bool,
}
impl RestoredPdf {
    fn prepare(bytes: Vec<u8>) -> anyhow::Result<Self> {
        let doc = lopdf::Document::load_mem(&bytes)?;
        if doc.is_encrypted() {
            // Opening via Worker::from_bytes prompts for the original password.
            // Do not acknowledge restoration until that worker actually loads it.
            return Ok(Self {
                bytes,
                signed: false,
            });
        }
        let caps = annotations::inspect(&doc);
        let signed = caps.signed || caps.certified;
        if signed {
            // These local snapshots contain edits the user already enabled.
            // Keep the complete recovered revision as the incremental-save
            // baseline so neither earlier signatures nor unsaved edits are lost.
            mypdf_milestone0::signature_edit::unlock(&bytes)?;
        }
        mypdf_milestone0::content::editable(&bytes)?;
        Ok(Self { bytes, signed })
    }
}
struct Tracking {
    revision: u64,
    changed: Instant,
    deadline: Instant,
    writing: Option<u64>,
    written: Option<u64>,
    error: Option<String>,
}

impl Tracking {
    const MAX_DELAY: Duration = Duration::from_secs(30);

    fn new(revision: u64, now: Instant) -> Self {
        Self {
            revision,
            changed: now,
            deadline: now + Self::MAX_DELAY,
            writing: None,
            written: None,
            error: None,
        }
    }

    fn observe(&mut self, revision: u64, now: Instant) -> Option<Instant> {
        if self.revision != revision {
            // Idle time after a completed snapshot isn't time spent editing.
            if self.written == Some(self.revision) {
                self.deadline = now + Self::MAX_DELAY;
            }
            self.revision = revision;
            self.changed = now;
        }
        (self.written != Some(revision))
            .then(|| (self.changed + Duration::from_secs(5)).min(self.deadline))
    }

    fn completed(&mut self, revision: u64, current: u64, now: Instant) {
        // Undo can return to a previously autosaved revision while its replacement
        // is still in flight. Restore that copy without another debounce delay.
        self.observe(current, now);
        self.deadline = if revision != current && self.written == Some(current) {
            now
        } else {
            now + Self::MAX_DELAY
        };
        self.written = Some(revision);
        self.error = None;
    }
}

pub(super) struct Recovery {
    #[cfg(test)]
    temporary: tempfile::TempDir,
    tx: mpsc::Sender<Command>,
    rx: mpsc::Receiver<Event>,
    tracking: HashMap<u64, Tracking>,
    clean: std::collections::HashSet<u64>,
    origins: HashMap<u64, Entry>,
    pending: HashMap<u64, Entry>,
    entries: Vec<Entry>,
    previous: Vec<Entry>,
    to_acknowledge: Vec<Entry>,
    busy: bool,
    pub open: bool,
    pub error: Option<String>,
    discard: Option<Entry>,
    removing: Option<PathBuf>,
    remove_error: Option<String>,
    previewing: Option<PathBuf>,
    preview: Option<(PathBuf, Result<Preview<egui::TextureHandle>, String>)>,
}
impl Drop for Recovery {
    fn drop(&mut self) {
        // Rust doesn't wait for detached threads when the app exits. Let the
        // serial worker finish any queued clears and receipts before quitting.
        // Never hang shutdown on a stalled drive or a failed worker.
        let (done, stopped) = mpsc::channel();
        if self.tx.send(Command::Shutdown(done)).is_ok() {
            let _ = stopped.recv_timeout(Duration::from_secs(2));
        }
    }
}
impl Recovery {
    pub fn new(ctx: &egui::Context) -> Self {
        let (tx, commands) = mpsc::channel();
        let (events, rx) = mpsc::channel();
        let wake = ctx.clone();
        #[cfg(test)]
        let temporary = tempfile::tempdir().unwrap();
        #[cfg(test)]
        let root = temporary.path().join("recovery");
        #[cfg(not(test))]
        let root = mypdf_milestone0::assets::data_directory().join("recovery");
        std::thread::spawn(move || {
            let mut store = match Store::new(&root) {
                Ok(s) => s,
                Err(e) => {
                    let _ = events.send(Event::Error(format!("Autosave unavailable: {e:#}")));
                    wake.request_repaint();
                    return;
                }
            };
            let _ = events.send(Event::scan(&mut store));
            wake.request_repaint();
            for command in commands {
                match command {
                    Command::Shutdown(done) => {
                        drop(store);
                        let _ = done.send(());
                        return;
                    }
                    Command::Shown(entries) => {
                        let mut failure = None;
                        for entry in entries {
                            if let Err(e) = store.mark_shown(&entry) {
                                failure = Some(e);
                            }
                        }
                        if let Some(e) = failure {
                            let _ = events.send(Event::Error(format!(
                                "Some recovery copies may appear again at startup: {e:#}"
                            )));
                        }
                    }
                    Command::Write {
                        id,
                        path,
                        revision,
                        page,
                        source,
                        annotations,
                        original,
                        protection,
                    } => {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                            || -> anyhow::Result<()> {
                                use std::borrow::Cow;
                                let mut bytes = if revision == 0 {
                                    Cow::Borrowed(source.as_ref())
                                } else {
                                    Cow::Owned(annotations::export(&source, &annotations)?)
                                };
                                if let Some(original) = original {
                                    bytes = Cow::Owned(
                                        mypdf_milestone0::signature_edit::incremental_update(
                                            &original, &bytes,
                                        )?,
                                    );
                                }
                                if let Some(protection) = protection {
                                    anyhow::ensure!(
                                        protection.supports_recovery(),
                                        "Save manually to preserve this PDF’s protection."
                                    );
                                    bytes = Cow::Owned(protection.save(&bytes)?);
                                }
                                store.write(id, path, revision, page, &bytes)
                            },
                        ))
                        .map_err(|_| "Recovery worker could not process this PDF".to_owned())
                        .and_then(|r| r.map_err(|e| format!("{e:#}")));
                        let _ = events.send(Event::Written(id, revision, result));
                    }
                    Command::Clear(id) => {
                        if let Err(e) = store.clear(id) {
                            let _ = events
                                .send(Event::Error(format!("Recovery cleanup failed: {e:#}")));
                        }
                    }
                    Command::Remove(e) => {
                        let result = store.remove(&e).map_err(|err| format!("{err:#}"));
                        let _ = events.send(Event::Removed(e.file, result));
                    }
                    Command::Preview(e) => {
                        // Check the snapshot on the serial worker. Keep rendering
                        // off that worker so it cannot hold up autosaves.
                        let bytes = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            store.read(&e)
                        }))
                        .unwrap_or_else(|_| Err(anyhow::anyhow!("Unable to read recovery copy")));
                        let wake = wake.clone();
                        let events = events.clone();
                        std::thread::spawn(move || {
                            let result =
                                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                    Preview::render(bytes?, e.metadata.page)
                                }))
                                .unwrap_or_else(|_| Err(anyhow::anyhow!("Preview unavailable")))
                                .map_err(|error| format!("{error:#}"));
                            let _ = events.send(Event::Previewed(e.file, result));
                            wake.request_repaint();
                        });
                    }
                    Command::Restore(e) => {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            RestoredPdf::prepare(store.read(&e)?)
                        }))
                        .map_err(|_| {
                            "Could not process this recovery PDF; the copy was retained".to_owned()
                        })
                        .and_then(|r| r.map_err(|e| format!("{e:#}")));
                        let _ = events.send(Event::Restored(e, result));
                    }
                }
                wake.request_repaint();
            }
        });
        Self {
            #[cfg(test)]
            temporary,
            tx,
            rx,
            tracking: HashMap::new(),
            clean: Default::default(),
            origins: HashMap::new(),
            pending: HashMap::new(),
            entries: vec![],
            previous: vec![],
            to_acknowledge: vec![],
            busy: false,
            open: false,
            error: None,
            discard: None,
            removing: None,
            remove_error: None,
            previewing: None,
            preview: None,
        }
    }
    pub(super) fn show_all(&mut self) {
        self.open = true;
        if !self.previous.is_empty() {
            self.entries.append(&mut self.previous);
            self.entries
                .sort_by_key(|e| std::cmp::Reverse(e.metadata.updated));
        }
    }
    fn discard_copy(&mut self, entry: Entry) {
        let file = entry.file.clone();
        self.remove_error = None;
        if self.tx.send(Command::Remove(entry)).is_ok() {
            self.removing = Some(file);
        } else {
            self.remove_error =
                Some("Recovery unavailable. Your recovery copy is unchanged.".into());
        }
    }

    fn removed(&mut self, file: PathBuf, result: Result<(), String>) {
        // Restored tabs also issue Remove after a successful save/autosave.
        // Their acknowledgements must not finish an unrelated manual discard.
        if self.removing.as_ref() != Some(&file) {
            if let Err(error) = result {
                self.error = Some(format!("Recovery cleanup failed: {error}"));
            }
            return;
        }
        self.removing = None;
        if let Err(error) = result {
            self.remove_error = Some(format!("Could not discard this recovery copy: {error}"));
            return;
        }
        self.entries.retain(|entry| entry.file != file);
        if self.entries.is_empty() && !self.previous.is_empty() {
            // The last new copy was discarded. Older ones still belong in View.
            self.open = false;
        }
        if self.preview.as_ref().is_some_and(|(path, _)| *path == file) {
            self.preview = None;
        }
    }
    pub fn clear(&mut self, id: u64) {
        self.pending.remove(&id);
        self.tracking.remove(&id);
        let _ = self.tx.send(Command::Clear(id));
        if let Some(entry) = self.origins.remove(&id) {
            let _ = self.tx.send(Command::Remove(entry));
        }
    }
    pub(super) fn protection_changed(&mut self, id: u64, dirty: Option<u64>) {
        // A pending write uses the old protection. Clear it on the same
        // serial worker before taking a snapshot with the new policy.
        self.clear(id);
        if let Some(revision) = dirty {
            let now = Instant::now();
            let mut tracking = Tracking::new(revision, now);
            tracking.deadline = now;
            self.tracking.insert(id, tracking);
        }
    }
    pub(super) fn restoring(&self, id: u64) -> bool {
        self.pending.contains_key(&id)
    }
    pub(super) fn loaded(&mut self, id: u64) -> bool {
        let Some(entry) = self.pending.remove(&id) else {
            return false;
        };
        self.error = None;
        self.remove_error = None;
        self.entries.retain(|e| e.file != entry.file);
        self.preview = None;
        self.origins.insert(id, entry);
        self.open &= !self.entries.is_empty();
        true
    }
    pub(super) fn failed(&mut self, id: u64, error: &str) {
        if self.pending.remove(&id).is_some() {
            self.error = Some(format!(
                "Could not restore: {error}. The recovery copy was retained; you can retry."
            ));
            self.open = true;
        }
    }
    pub(super) fn issue(&self, active: Option<u64>) -> Option<&str> {
        active
            .and_then(|id| self.tracking.get(&id)?.error.as_deref())
            .or(self.remove_error.as_deref())
            .or(self.error.as_deref())
            .or_else(|| {
                self.tracking
                    .iter()
                    .filter_map(|(id, t)| Some((id, t.error.as_deref()?)))
                    .min_by_key(|(id, _)| *id)
                    .map(|(_, e)| e)
            })
    }
    pub fn label(&self, id: u64, revision: u64) -> &'static str {
        if self.error.is_some() || self.tracking.get(&id).is_some_and(|t| t.error.is_some()) {
            "Autosave needs attention"
        } else if self
            .tracking
            .get(&id)
            .is_some_and(|t| t.written == Some(revision) && t.writing.is_none())
        {
            "Recovery copy saved"
        } else {
            "Unsaved changes"
        }
    }
}
impl Viewer {
    pub(super) fn recovery_tick(&mut self, ctx: &egui::Context) {
        for event in self.recovery.rx.try_iter().collect::<Vec<_>>() {
            match event {
                Event::Scanned {
                    fresh,
                    previous,
                    warnings,
                } => {
                    let recovery = &mut self.recovery;
                    recovery.to_acknowledge = fresh.clone();
                    recovery.entries = fresh;
                    recovery.previous = previous;
                    if recovery.open {
                        // View → Document Recovery was selected before the scan finished.
                        recovery.show_all();
                    } else {
                        recovery.open = !recovery.entries.is_empty();
                    }
                    if !warnings.is_empty() {
                        recovery.error = Some(warnings.join("\n"));
                    }
                }
                Event::Error(e) => self.recovery.error = Some(e),
                Event::Removed(file, result) => self.recovery.removed(file, result),
                Event::Written(id, revision, result) => {
                    self.recovery.busy = false;
                    // Undo to saved, then Redo can re-create the tracker with
                    // the very same revision while the old write is finishing.
                    // Its Clear is already queued, so that copy won't survive.
                    if let Some(t) = self.recovery.tracking.get_mut(&id)
                        && t.writing == Some(revision)
                    {
                        t.writing = None;
                        let now = Instant::now();
                        let tab = self.tabs.iter().find(|tab| tab.id == id);
                        match result {
                            Ok(()) => {
                                let current = tab
                                    .and_then(|tab| tab.session.as_ref())
                                    .map_or(revision, |s| s.revision());
                                t.completed(revision, current, now);
                                // A restored tab may already have been undone to
                                // the original copy. Keep it until caught up.
                                if current == revision
                                    && let Some(e) = self.recovery.origins.remove(&id)
                                {
                                    let _ = self.recovery.tx.send(Command::Remove(e));
                                }
                            }
                            Err(e) => {
                                // A late failure can follow a successful rename.
                                // Don't assume the previous revision is still on disk.
                                t.written = None;
                                t.deadline = now + Tracking::MAX_DELAY;
                                t.changed = now + Duration::from_secs(25);
                                let name = tab
                                    .and_then(|tab| tab.path.file_name())
                                    .unwrap_or_default()
                                    .to_string_lossy();
                                t.error = Some(format!(
                                    "Autosave failed for {name}: {e}. Save to keep your work."
                                ));
                            }
                        }
                    }
                }
                Event::Previewed(path, result) => {
                    self.recovery.previewing = None;
                    if self.recovery.open && self.recovery.entries.iter().any(|e| e.file == path) {
                        self.recovery.preview = Some((
                            path,
                            result.map(|preview| Preview {
                                image: ctx.load_texture(
                                    "recovery_preview",
                                    preview.image,
                                    egui::TextureOptions::LINEAR,
                                ),
                                page: preview.page,
                                pages: preview.pages,
                                bytes: preview.bytes,
                            }),
                        ));
                    }
                }
                Event::Restored(entry, result) => {
                    self.recovery.busy = false;
                    if !self.recovery.entries.iter().any(|e| e.file == entry.file) {
                        self.recovery.entries.push(entry.clone());
                    }
                    match result {
                        Ok(restored) if self.workspace.can_open(self.tabs.len()) => {
                            let title = entry
                                .metadata
                                .original
                                .file_stem()
                                .unwrap_or_default()
                                .to_string_lossy();
                            let path = PathBuf::from(format!(
                                "{title} (Recovered {}).pdf",
                                self.next_id + 1
                            ));
                            self.open_memory(path, restored.bytes, ctx);
                            if let Some(tab) = self.tabs.get_mut(self.active) {
                                tab.page = entry.metadata.page;
                                tab.restore_view = false;
                                if restored.signed {
                                    tab.signed_original = tab.bytes.clone();
                                }
                                self.recovery.pending.insert(tab.id, entry);
                            }
                            // Loading is asynchronous. Keep the recovery entry
                            // until the renderer confirms that the tab opened.
                            self.status = Some(("Opening recovery copy…".into(), false));
                        }
                        Ok(_) => self.recovery.error = Some(self.workspace.limit_message()),
                        Err(e) => {
                            self.recovery.error = Some(format!(
                                "Could not restore: {e}. The recovery copy was retained; you can retry."
                            ));
                            self.recovery.open = true;
                        }
                    }
                }
            }
        }
        let now = Instant::now();
        let mut next = None;
        let mut clean = std::mem::take(&mut self.recovery.clean);
        clean.extend(self.recovery.tracking.keys().copied());
        for tab in &self.tabs {
            let Some(s) = &tab.session else { continue };
            // A protected document's content is never written out unprotected.
            if !s.dirty() {
                continue;
            }
            clean.remove(&tab.id);
            if tab
                .protection
                .as_ref()
                .is_some_and(|p| !p.supports_recovery())
            {
                continue;
            }
            let tracking = self
                .recovery
                .tracking
                .entry(tab.id)
                .or_insert_with(|| Tracking::new(s.revision(), now));
            if let Some(due) = tracking.observe(s.revision(), now) {
                ctx.request_repaint_after(Duration::from_secs(1));
                // One worker serves every tab. Honor the oldest deadline, even
                // when the first tab is edited faster than we can write it.
                if !self.recovery.busy
                    && now >= due
                    && next.is_none_or(|(deadline, _, _)| due < deadline)
                {
                    next = Some((due, tab, s));
                }
            }
        }
        for id in clean.drain() {
            self.recovery.clear(id);
        }
        self.recovery.clean = clean;
        if let Some((_, tab, s)) = next {
            self.recovery.busy = self
                .recovery
                .tx
                .send(Command::Write {
                    id: tab.id,
                    path: if tab.protection.is_some() {
                        PathBuf::from("Protected document.pdf")
                    } else {
                        tab.path.clone()
                    },
                    protection: tab.protection.clone(),
                    revision: s.revision(),
                    page: tab.page,
                    source: s.source.clone(),
                    annotations: s.annotations.clone(),
                    original: tab.signed_original.clone(),
                })
                .is_ok();
            if self.recovery.busy {
                if let Some(t) = self.recovery.tracking.get_mut(&tab.id) {
                    t.writing = Some(s.revision());
                }
            } else {
                self.recovery.error =
                    Some("Autosave worker unavailable. Save to keep your changes.".into());
            }
        }
    }
    pub(super) fn recovery_window(&mut self, ctx: &egui::Context) {
        if !self.recovery.open
            || self
                .tabs
                .get(self.active)
                .is_some_and(|tab| tab.locked.is_some())
        {
            return;
        }
        let mut open = true;
        let mut restore = None;
        let mut preview = None;
        let mut visible = false;
        ui::window(ctx, "Document recovery")
            .open(&mut open)
            .default_width(460.)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                visible = ui.is_visible() && !ui.is_sizing_pass();
                ui::window_escape(ui);
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(44., 44.), egui::Sense::hover());
                    ui::badge(ui.painter(), r, Icon::Reload, ui::Fill::Brand, Color32::WHITE);
                    ui.add_space(4.);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.;
                        ui::title(ui, "Pick up where you left off", 18.);
                        ui.label(
                            RichText::new(
                                "These local copies contain unsaved changes. Original PDFs are unchanged.",
                            )
                            .size(12.5)
                            .color(theme::muted()),
                        );
                    });
                });
                ui.add_space(12.);
                if let Some(e) = self.recovery.issue(self.tabs.get(self.active).map(|t| t.id)) {
                    ui.colored_label(theme::danger(), e);
                }
                if self.recovery.entries.is_empty() {
                    ui.label("No recovery copies are waiting.");
                }
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 240.).clamp(100., 390.))
                    .show(ui, |ui| {
                        for entry in &self.recovery.entries {
                            ui.push_id(&entry.file, |ui| {
                                egui::Frame::new()
                                    .fill(theme::paper())
                                    .stroke(Stroke::new(1., theme::line()))
                                    .corner_radius(12.)
                                    .inner_margin(12.)
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.label(
                                            RichText::new(
                                                entry
                                                    .metadata
                                                    .original
                                                    .file_name()
                                                    .unwrap_or_default()
                                                    .to_string_lossy(),
                                            )
                                            .family(ui::semibold()),
                                        );
                                        ui.label(RichText::new(snapshot_details(entry)).small().color(theme::muted()));
                                        if let Some(folder) = entry.metadata.original.parent().filter(|p| !p.as_os_str().is_empty()) {
                                            ui.add(egui::Label::new(RichText::new(folder.display().to_string()).small().color(theme::muted())).truncate());
                                        }
                                        let shown = self.recovery.preview.as_ref().filter(|(path, _)| path == &entry.file);
                                        if let Some((_, result)) = shown {
                                            match result {
                                                Ok(p) => {
                                                    ui.vertical_centered(|ui| {
                                                        let size = p.image.size_vec2();
                                                        let size = size * (196. / size.y).min(ui.available_width() / size.x).min(1.);
                                                        ui.image((p.image.id(), size));
                                                        ui.small(format!("Page {} of {}  ·  {}", p.page + 1, p.pages, shrink::size(p.bytes)));
                                                    });
                                                }
                                                Err(error) => { ui.colored_label(theme::danger(), error); }
                                            }
                                        }
                                        if self.recovery.removing.as_ref() == Some(&entry.file) {
                                            ui.horizontal(|ui| {
                                                ui.spinner();
                                                ui.label("Discarding copy…");
                                            });
                                            return;
                                        }
                                        ui.add_enabled_ui(!self.recovery.busy && self.recovery.pending.is_empty() && self.recovery.removing.is_none(), |ui| {
                                            ui.horizontal_wrapped(|ui| {
                                                if ui
                                                    .add(
                                                        ActionButton::new(Icon::Undo, "Restore")
                                                            .primary(),
                                                    )
                                                    .clicked()
                                                {
                                                    restore = Some(entry.clone());
                                                }
                                                if self.recovery.previewing.as_ref() == Some(&entry.file) {
                                                    ui.spinner();
                                                } else if ui.add_enabled(
                                                    self.recovery.previewing.is_none(),
                                                    ActionButton::new(Icon::Read, if shown.is_some() { "Hide" } else { "Preview" }),
                                                ).clicked() {
                                                    preview = Some(entry.clone());
                                                }
                                                if ui
                                                    .add(ActionButton::new(
                                                        Icon::Trash,
                                                        "Discard copy",
                                                    ))
                                                    .clicked()
                                                {
                                                    self.recovery.discard = Some(entry.clone());
                                                }
                                            });
                                        });
                                    });
                                ui.add_space(8.);
                            });
                        }
                    });
                ui.label(
                    RichText::new(
                        "Closing keeps these copies. View → Document Recovery shows all copies.",
                    )
                    .small()
                    .color(theme::muted()),
                );
            });
        // A scan alone doesn't mean the user saw the window. In particular,
        // a startup failure must leave the next launch free to prompt again.
        if visible && !ctx.will_discard() && !self.recovery.to_acknowledge.is_empty() {
            let entries = std::mem::take(&mut self.recovery.to_acknowledge);
            if self.recovery.tx.send(Command::Shown(entries)).is_err() {
                self.recovery.error = Some("Recovery copies may appear again at startup.".into());
            }
        }
        self.recovery.open = open;
        if !open {
            self.recovery.preview = None;
        } else if let Some(entry) = preview {
            let shown = self
                .recovery
                .preview
                .take()
                .is_some_and(|(path, _)| path == entry.file);
            if !shown {
                let file = entry.file.clone();
                if self.recovery.tx.send(Command::Preview(entry)).is_ok() {
                    self.recovery.previewing = Some(file);
                } else {
                    self.recovery.error =
                        Some("Preview unavailable. Your recovery copy is unchanged.".into());
                }
            }
        }
        if let Some(e) = restore {
            self.recovery.error = None;
            self.recovery.busy = self.recovery.tx.send(Command::Restore(e)).is_ok();
        }
        if let Some(entry) = self.recovery.discard.clone() {
            match ui::confirmation(
                ctx,
                "discard_recovery",
                "Discard this recovery copy?",
                &discard_message(&entry),
                &[
                    ("Keep Copy", ui::DialogTone::Primary),
                    ("Discard Copy", ui::DialogTone::Destructive),
                ],
                0,
            ) {
                Some(0) => self.recovery.discard = None,
                Some(1) => {
                    self.recovery.discard = None;
                    self.recovery.discard_copy(entry);
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
impl Viewer {
    /// Whether autosave is keeping track of a tab's changes.
    pub(super) fn recovery_tracks(&self, id: u64) -> bool {
        self.recovery.tracking.contains_key(&id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn restore_fixture(
        bytes: &[u8],
    ) -> (
        tempfile::TempDir,
        Viewer,
        egui::Context,
        mpsc::Sender<Event>,
        Entry,
    ) {
        let root = tempfile::tempdir().unwrap();
        let store = Store::new(root.path()).unwrap();
        store.write(1, "Original.pdf".into(), 1, 0, bytes).unwrap();
        drop(store);
        let mut store = Store::new(root.path()).unwrap();
        let entry = store.scan().unwrap().0.remove(0);
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        let (tx, rx) = mpsc::channel();
        app.recovery.rx = rx;
        app.recovery.entries.push(entry.clone());
        app.recovery.open = true;
        (root, app, ctx, tx, entry)
    }

    #[test]
    fn startup_only_offers_new_copies_and_view_reopens_them_all() {
        let bytes = mypdf_milestone0::convert::blank(500., 700.).unwrap();
        let (root, mut app, ctx, events, old) = restore_fixture(&bytes);
        let (tx, commands) = mpsc::channel();
        app.recovery.tx = tx;
        let present = |app: &mut Viewer, store: &Store| {
            for _ in 0..4 {
                let _ = ctx.run(egui::RawInput::default(), |ctx| app.recovery_window(ctx));
            }
            let Command::Shown(shown) = commands.try_recv().unwrap() else {
                panic!()
            };
            assert_eq!(shown.len(), 1);
            assert_eq!(shown[0].file, app.recovery.entries[0].file);
            store.mark_shown(&shown[0]).unwrap();
            assert!(
                commands.try_recv().is_err(),
                "only one receipt per presentation"
            );
        };
        app.recovery.open = false;
        let mut store = Store::new(root.path()).unwrap();
        events.send(Event::scan(&mut store)).unwrap();
        app.recovery_tick(&ctx);
        assert!(app.recovery.open);
        assert!(commands.try_recv().is_err(), "a scan is not a presentation");
        assert!(!store.was_shown(&old));
        present(&mut app, &store);
        drop(store);

        let mut store = Store::new(root.path()).unwrap();
        app.recovery.open = false;
        events.send(Event::scan(&mut store)).unwrap();
        app.recovery_tick(&ctx);
        assert!(!app.recovery.open);
        app.action("recovery", &ctx);
        assert!(app.recovery.open);
        assert_eq!(app.recovery.entries.len(), 1);
        assert_eq!(store.read(&app.recovery.entries[0]).unwrap(), bytes);
        drop(store);

        // Even an identical PDF at the same path from another session is new.
        let next = Store::new(root.path()).unwrap();
        next.write(1, old.metadata.original.clone(), 1, 0, &bytes)
            .unwrap();
        drop(next);
        let mut store = Store::new(root.path()).unwrap();
        app.recovery.open = false;
        events.send(Event::scan(&mut store)).unwrap();
        app.recovery_tick(&ctx);
        assert!(app.recovery.open);
        assert_eq!(app.recovery.entries.len(), 1);
        let latest = app.recovery.entries[0].clone();
        assert_ne!(latest.file, old.file);
        present(&mut app, &store);
        store.remove(&latest).unwrap();
        app.recovery.removing = Some(latest.file.clone());
        events.send(Event::Removed(latest.file, Ok(()))).unwrap();
        app.recovery_tick(&ctx);
        assert!(!app.recovery.open);
        app.action("recovery", &ctx);
        assert_eq!(app.recovery.entries.len(), 1);
        assert_eq!(app.recovery.entries[0].file, old.file);
        assert_eq!(store.read(&old).unwrap(), bytes);
    }

    #[test]
    fn manual_open_survives_a_late_scan_and_dismissal_survives_a_late_restore() {
        let bytes = mypdf_milestone0::convert::blank(500., 700.).unwrap();
        let (root, mut app, ctx, events, first) = restore_fixture(&bytes);
        let mut store = Store::new(root.path()).unwrap();
        store.scan().unwrap();
        store.mark_shown(&first).unwrap();
        app.recovery.entries.clear();
        app.recovery.open = false;
        app.action("recovery", &ctx);
        events.send(Event::scan(&mut store)).unwrap();
        app.recovery_tick(&ctx);
        assert!(app.recovery.open);
        assert_eq!(app.recovery.entries.len(), 1);
        assert!(app.recovery.to_acknowledge.is_empty());
        let second = Store::new(root.path()).unwrap();
        second.write(2, "Second.pdf".into(), 1, 0, &bytes).unwrap();
        drop(second);
        events.send(Event::scan(&mut store)).unwrap();
        app.recovery_tick(&ctx);
        assert_eq!(app.recovery.entries.len(), 2);
        assert_eq!(app.recovery.to_acknowledge.len(), 1);
        app.recovery.pending.insert(7, first);
        app.recovery.open = false;
        assert!(app.recovery.loaded(7));
        assert!(!app.recovery.open);
        assert_eq!(app.recovery.entries.len(), 1);
    }

    #[test]
    fn discard_identifies_the_snapshot_and_waits_for_the_right_acknowledgement() {
        let bytes = mypdf_milestone0::convert::blank(500., 700.).unwrap();
        let (root, mut app, ctx, events, entry) = restore_fixture(&bytes);
        let mut store = Store::new(root.path()).unwrap();
        let source = store.scan().unwrap().0.remove(0);
        let mut sample = entry.clone();
        sample.metadata.updated = 3723;
        sample.metadata.original = PathBuf::from("Folder").join("Original.pdf");
        let message = discard_message(&sample);
        assert!(message.contains(&sample.metadata.original.display().to_string()));
        assert!(message.contains("1970-01-01 · 01:02:03 UTC"));
        assert!(message.contains("Page 1"));

        let (tx, commands) = mpsc::channel();
        app.recovery.tx = tx;
        app.recovery.discard_copy(entry.clone());
        assert!(matches!(commands.try_recv(), Ok(Command::Remove(e)) if e.file == entry.file));
        events
            .send(Event::Removed("unrelated".into(), Ok(())))
            .unwrap();
        app.recovery_tick(&ctx);
        assert_eq!(app.recovery.entries.len(), 1);
        assert_eq!(app.recovery.removing.as_ref(), Some(&entry.file));

        events
            .send(Event::Removed(
                entry.file.clone(),
                Err("disk failure".into()),
            ))
            .unwrap();
        app.recovery_tick(&ctx);
        assert!(app.recovery.removing.is_none());
        assert!(app.recovery.issue(None).unwrap().contains("disk failure"));
        assert_eq!(app.recovery.entries.len(), 1);
        assert_eq!(store.read(&source).unwrap(), bytes);

        app.recovery.discard_copy(entry.clone());
        let Command::Remove(request) = commands.try_recv().unwrap() else {
            panic!()
        };
        store.remove(&request).unwrap();
        events.send(Event::Removed(request.file, Ok(()))).unwrap();
        app.recovery_tick(&ctx);
        assert!(app.recovery.removing.is_none() && app.recovery.entries.is_empty());
        assert!(app.recovery.issue(None).is_none());
        assert!(!entry.file.exists());
    }

    #[test]
    fn failed_discard_dispatch_keeps_the_recovery_copy_visible() {
        let bytes = mypdf_milestone0::convert::blank(500., 700.).unwrap();
        let (_root, mut app, _ctx, _events, entry) = restore_fixture(&bytes);
        app.recovery.tx = mpsc::channel().0;
        app.recovery.discard_copy(entry.clone());
        assert!(app.recovery.removing.is_none());
        assert!(app.recovery.issue(None).unwrap().contains("unchanged"));
        assert_eq!(app.recovery.entries.len(), 1);
        assert!(entry.file.exists());
    }

    #[test]
    fn opening_a_real_file_never_reuses_a_recovery_display_name() {
        let bytes = mypdf_milestone0::convert::blank(500., 700.).unwrap();
        let (root, mut app, ctx, _tx, _entry) = restore_fixture(&bytes);
        let other = mypdf_milestone0::convert::blank(200., 300.).unwrap();
        let path = root.path().canonicalize().unwrap().join("Recovered.pdf");
        std::fs::write(&path, &other).unwrap();
        app.open_memory(path.clone(), bytes.clone(), &ctx);
        app.open(path.clone(), &ctx);
        assert_eq!(app.tabs.len(), 2);
        assert!(app.tabs[1].has_destination);
        app.open_memory(path.clone(), bytes, &ctx);
        assert_eq!(app.tabs.len(), 3);
        assert!(!app.tabs[2].has_destination);
        app.open(path, &ctx);
        assert_eq!(app.active, 1);
    }

    #[test]
    fn recovery_opens_its_own_bytes_even_when_an_open_tab_has_the_suggested_name() {
        let bytes = mypdf_milestone0::convert::blank(500., 700.).unwrap();
        let (_root, mut app, ctx, tx, entry) = restore_fixture(&bytes);
        let other = mypdf_milestone0::convert::blank(200., 300.).unwrap();
        let name = format!("Original (Recovered {}).pdf", app.next_id + 2);
        app.open_memory(name.into(), other.clone(), &ctx);
        let existing = app.tabs[0].id;
        tx.send(Event::Restored(
            entry.clone(),
            Ok(RestoredPdf::prepare(bytes.clone()).unwrap()),
        ))
        .unwrap();
        app.recovery_tick(&ctx);
        assert_eq!(app.tabs.len(), 2);
        assert_eq!(app.active, 1);
        assert_eq!(app.tabs[0].path, app.tabs[1].path);
        assert_eq!(app.tabs[0].bytes.as_deref(), Some(other.as_slice()));
        assert_eq!(app.tabs[1].bytes.as_deref(), Some(bytes.as_slice()));
        assert!(!app.recovery.pending.contains_key(&existing));
        assert_eq!(app.recovery.pending[&app.tabs[1].id].file, entry.file);
    }

    #[test]
    fn a_preview_uses_the_snapshot_without_restoring_or_removing_it() {
        let bytes = mypdf_milestone0::convert::blank(500., 700.).unwrap();
        let (root, mut app, ctx, tx, entry) = restore_fixture(&bytes);
        let mut store = Store::new(root.path()).unwrap();
        let source = store.scan().unwrap().0.remove(0);
        let preview = Preview::render(store.read(&source).unwrap(), usize::MAX).unwrap();
        assert_eq!(
            (preview.page, preview.pages, preview.bytes),
            (0, 1, bytes.len())
        );
        assert_eq!(preview.image.height(), 400);
        tx.send(Event::Previewed(entry.file.clone(), Ok(preview)))
            .unwrap();
        app.recovery_tick(&ctx);
        assert!(app.recovery.preview.is_some() && app.recovery.open);
        assert!(app.tabs.is_empty() && !app.recovery.busy);
        let _ = ctx.run(egui::RawInput::default(), |ctx| app.recovery_window(ctx));
        assert_eq!(store.read(&source).unwrap(), bytes);
        assert_eq!(app.recovery.entries.len(), 1);
    }

    #[test]
    fn signed_recovery_restores_editing_and_incremental_save_baseline() {
        let signed = super::super::signatures::signed_fixture(
            &mypdf_milestone0::convert::blank(595., 842.).unwrap(),
            "Recovery Desktop Signer",
        );
        assert!(mypdf_milestone0::content::editable(&signed).is_err());
        let (_root, mut app, ctx, tx, entry) = restore_fixture(&signed);
        app.recovery.error = Some("Previous failure".into());
        tx.send(Event::Restored(
            entry.clone(),
            Ok(RestoredPdf::prepare(signed.clone()).unwrap()),
        ))
        .unwrap();
        app.recovery_tick(&ctx);
        assert_eq!(
            app.recovery.entries.len(),
            1,
            "keep copy listed until loading succeeds"
        );
        assert!(!app.recovery.busy && app.recovery.restoring(app.tabs[0].id));
        let deadline = Instant::now() + Duration::from_secs(15);
        while app.tabs[0].session.is_none() {
            app.events(&ctx);
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
        let tab = &mut app.tabs[0];
        let session = tab.session.as_mut().unwrap();
        assert!(session.dirty() && session.editable && tab.signed);
        assert!(!tab.has_destination);
        assert_eq!(tab.signed_original.as_deref().unwrap(), signed);
        assert!(!app.recovery.open && !app.recovery.busy && app.recovery.error.is_none());
        assert!(app.recovery.entries.is_empty());
        assert!(
            entry.file.exists(),
            "only explicit save or discard removes recovery data"
        );
        let mut marks = session.annotations.clone();
        marks.push(annotations::Annotation::new(
            0,
            [10., 10., 80., 80.],
            annotations::Kind::Rectangle,
            Default::default(),
        ));
        session.commit(marks).unwrap();
        let edited = annotations::export(&session.source, &session.annotations).unwrap();
        let saved = mypdf_milestone0::signature_edit::incremental_update(
            tab.signed_original.as_ref().unwrap(),
            &edited,
        )
        .unwrap();
        assert!(saved.starts_with(&signed));
        let proof = mypdf_milestone0::signing::verify(&saved, None).unwrap();
        assert!(proof[0].crypto_valid && proof[0].digest_matches);
        assert_eq!(
            annotations::load(&lopdf::Document::load_mem(&saved).unwrap()).len(),
            1
        );
    }

    #[test]
    fn failed_restore_keeps_the_copy_visible_and_retryable() {
        let mut bytes = vec![];
        lopdf::Document::new().save_to(&mut bytes).unwrap();
        let (_root, mut app, ctx, tx, entry) = restore_fixture(&bytes);
        app.recovery.entries.clear();
        tx.send(Event::Restored(
            entry.clone(),
            Err("Simulated read failure".into()),
        ))
        .unwrap();
        app.recovery_tick(&ctx);
        assert!(app.recovery.open && !app.recovery.busy);
        assert_eq!(app.recovery.entries.len(), 1);
        assert!(entry.file.exists());
        // A PDF can pass storage checks but fail asynchronous renderer loading.
        tx.send(Event::Restored(
            entry.clone(),
            Ok(RestoredPdf::prepare(bytes).unwrap()),
        ))
        .unwrap();
        app.recovery_tick(&ctx);
        assert_eq!(app.recovery.entries.len(), 1);
        let deadline = Instant::now() + Duration::from_secs(15);
        while app.tabs[0].error.is_none() {
            app.events(&ctx);
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(app.recovery.open && !app.recovery.busy);
        assert_eq!(app.recovery.entries.len(), 1);
        assert!(app.recovery.pending.is_empty() && app.recovery.origins.is_empty());
        assert!(
            app.recovery
                .error
                .as_ref()
                .unwrap()
                .contains("you can retry")
        );
        assert!(entry.file.exists());
    }

    #[test]
    fn autosave_debounces_after_idle_and_caps_continuous_edits() {
        let start = Instant::now();
        let mut t = Tracking::new(0, start);
        t.written = Some(0);
        let edit = start + Duration::from_secs(3600);
        assert_eq!(t.observe(1, edit), Some(edit + Duration::from_secs(5)));
        for i in 2..=32 {
            let now = edit + Duration::from_secs(i);
            assert!(t.observe(i, now).unwrap() <= edit + Duration::from_secs(30));
        }
        assert!(t.observe(0, edit + Duration::from_secs(34)).is_none());
    }

    #[test]
    fn undo_then_redo_while_writing_requires_a_fresh_recovery_copy() {
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        let (events, rx) = mpsc::channel();
        let (tx, commands) = mpsc::channel();
        app.recovery.rx = rx;
        app.recovery.tx = tx;
        app.new_blank(&ctx);
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.tabs[0].session.is_none() {
            app.events(&ctx);
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
        let id = app.tabs[0].id;
        let session = app.tabs[0].session.as_mut().unwrap();
        session.mark_saved(0);
        session
            .commit(vec![annotations::Annotation::new(
                0,
                [12., 12., 32., 32.],
                annotations::Kind::Rectangle,
                Default::default(),
            )])
            .unwrap();
        let revision = session.revision();
        let expect_write = |app: &mut Viewer| {
            app.recovery.tracking.get_mut(&id).unwrap().changed =
                Instant::now() - Duration::from_secs(6);
            app.recovery_tick(&ctx);
            assert!(matches!(
                commands.try_recv(),
                Ok(Command::Write { id: tab, revision: rev, .. }) if tab == id && rev == revision
            ));
        };
        app.recovery_tick(&ctx);
        expect_write(&mut app);
        app.tabs[0].session.as_mut().unwrap().undo();
        app.recovery_tick(&ctx);
        assert!(matches!(commands.try_recv(), Ok(Command::Clear(tab)) if tab == id));
        app.tabs[0].session.as_mut().unwrap().redo();
        app.recovery_tick(&ctx);
        events.send(Event::Written(id, revision, Ok(()))).unwrap();
        app.recovery_tick(&ctx);
        assert_eq!(app.recovery.label(id, revision), "Unsaved changes");
        expect_write(&mut app);
        events.send(Event::Written(id, revision, Ok(()))).unwrap();
        app.recovery_tick(&ctx);
        assert_eq!(app.recovery.label(id, revision), "Recovery copy saved");

        // This time Undo returns to an unsaved revision which still has
        // a recovery copy. A later write may overwrite it while we wait.
        for success in [true, false] {
            let session = app.tabs[0].session.as_mut().unwrap();
            session.commit(vec![]).unwrap();
            let newer = session.revision();
            app.recovery_tick(&ctx);
            app.recovery.tracking.get_mut(&id).unwrap().deadline = Instant::now();
            app.recovery_tick(&ctx);
            assert!(matches!(
                commands.try_recv(),
                Ok(Command::Write { revision: rev, .. }) if rev == newer
            ));
            app.tabs[0].session.as_mut().unwrap().undo();
            app.recovery_tick(&ctx);
            assert_eq!(app.recovery.label(id, revision), "Unsaved changes");
            let result = if success {
                Ok(())
            } else {
                Err("disk full".into())
            };
            events.send(Event::Written(id, newer, result)).unwrap();
            app.recovery_tick(&ctx);
            if !success {
                assert_eq!(app.recovery.label(id, revision), "Autosave needs attention");
                assert!(commands.try_recv().is_err());
                app.recovery.tracking.get_mut(&id).unwrap().deadline = Instant::now();
                app.recovery_tick(&ctx);
            }
            assert!(matches!(
                commands.try_recv(),
                Ok(Command::Write { revision: rev, .. }) if rev == revision
            ));
            events.send(Event::Written(id, revision, Ok(()))).unwrap();
            app.recovery_tick(&ctx);
            assert_eq!(app.recovery.label(id, revision), "Recovery copy saved");
        }
    }

    #[test]
    fn clean_shutdown_drains_cleanup_commands_before_releasing_the_worker() {
        let mut recovery = Recovery::new(&egui::Context::default());
        let (tx, commands) = mpsc::channel();
        recovery.tx = tx;
        recovery.clear(42);
        let worker = std::thread::spawn(move || {
            assert!(matches!(commands.recv(), Ok(Command::Clear(42))));
            let Command::Shutdown(done) = commands.recv().unwrap() else {
                panic!("expected shutdown after cleanup");
            };
            done.send(()).expect("the app waited for cleanup");
        });
        drop(recovery);
        worker.join().unwrap();
    }

    #[test]
    fn older_tab_deadline_wins_and_autosave_failures_are_isolated() {
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        let (events, rx) = mpsc::channel();
        let (tx, commands) = mpsc::channel();
        app.recovery.rx = rx;
        app.recovery.tx = tx;
        app.new_blank(&ctx);
        app.new_blank(&ctx);
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.tabs.len() < 2 || app.tabs.iter().any(|t| t.session.is_none()) {
            app.events(&ctx);
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
        let (a, b) = (app.tabs[0].id, app.tabs[1].id);
        app.recovery_tick(&ctx);
        for (id, elapsed) in [(a, 6), (b, 12)] {
            app.recovery.tracking.get_mut(&id).unwrap().changed =
                Instant::now() - Duration::from_secs(elapsed);
        }
        app.recovery_tick(&ctx);
        assert!(matches!(commands.try_recv(), Ok(Command::Write{id,..}) if id == b));
        events
            .send(Event::Written(b, 0, Err("disk full".into())))
            .unwrap();
        app.recovery_tick(&ctx);
        assert!(matches!(commands.try_recv(), Ok(Command::Write{id,..}) if id == a));
        events.send(Event::Written(a, 0, Ok(()))).unwrap();
        app.recovery_tick(&ctx);
        assert_eq!(app.recovery.label(a, 0), "Recovery copy saved");
        assert_eq!(app.recovery.label(b, 0), "Autosave needs attention");
        assert!(app.recovery.issue(Some(a)).unwrap().contains("disk full"));
        assert!(commands.try_recv().is_err());
        app.recovery.tracking.get_mut(&b).unwrap().deadline = Instant::now();
        app.recovery_tick(&ctx);
        assert!(matches!(commands.try_recv(), Ok(Command::Write{id,..}) if id == b));
        events.send(Event::Written(b, 0, Ok(()))).unwrap();
        app.recovery_tick(&ctx);
        assert!(app.recovery.issue(None).is_none());
    }

    #[test]
    fn protected_edits_recover_only_after_unlock_and_can_be_cancelled() {
        use mypdf_milestone0::security;
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.new_blank(&ctx);
        let until = |app: &mut Viewer, ready: &dyn Fn(&Viewer) -> bool| {
            let deadline = Instant::now() + Duration::from_secs(25);
            while !ready(app) {
                app.events(&ctx);
                app.recovery_tick(&ctx);
                assert!(Instant::now() < deadline, "{:?}", app.recovery.issue(None));
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        until(&mut app, &|a| a.tabs[0].session.is_some());
        let password = "test-recovery-password";
        let tab = &mut app.tabs[0];
        let id = tab.id;
        tab.path = "private-name.pdf".into();
        tab.protection = Some(Protection::new(zeroize::Zeroizing::new(
            password.to_owned(),
        )));
        tab.session
            .as_mut()
            .unwrap()
            .commit(vec![annotations::Annotation::new(
                0,
                [50., 90., 200., 140.],
                annotations::Kind::Text {
                    text: "confidential edit".into(),
                },
                Default::default(),
            )])
            .unwrap();
        app.recovery_tick(&ctx);
        app.recovery.tracking.get_mut(&id).unwrap().changed =
            Instant::now() - Duration::from_secs(6);
        until(&mut app, &|a| a.recovery.tracking[&id].written.is_some());
        let root = app.recovery.temporary.path().join("recovery");
        let (done, stopped) = mpsc::channel();
        app.recovery.tx.send(Command::Shutdown(done)).unwrap();
        stopped.recv_timeout(Duration::from_secs(5)).unwrap();
        let mut store = Store::new(&root).unwrap();
        let entry = store.scan().unwrap().0.remove(0);
        let raw = std::fs::read(&entry.file).unwrap();
        for secret in ["private-name", "confidential edit", password] {
            assert!(!raw.windows(secret.len()).any(|w| w == secret.as_bytes()));
        }
        let bytes = store.read(&entry).unwrap();
        assert!(security::unlock(&bytes, "").is_err());
        assert!(Preview::render(bytes.clone(), 0).is_err());
        assert_eq!(
            annotations::load(
                &lopdf::Document::load_mem(&security::unlock(&bytes, password).unwrap()).unwrap()
            )
            .len(),
            1
        );
        let (tx, rx) = mpsc::channel();
        app.recovery.rx = rx;
        for cancel in [true, false] {
            tx.send(Event::Restored(
                entry.clone(),
                Ok(RestoredPdf::prepare(bytes.clone()).unwrap()),
            ))
            .unwrap();
            until(&mut app, &|a| {
                a.tabs.len() == 2 && a.tabs[1].locked.is_some()
            });
            assert!(app.tabs[1].session.is_none() && entry.file.exists());
            assert!(
                !app.recovery.busy,
                "a password prompt must not block other autosaves"
            );
            if cancel {
                app.close(1);
                assert!(!app.recovery.busy && app.recovery.entries.len() == 1);
            } else {
                let locked = app.tabs[1].locked.as_mut().unwrap();
                locked.submit(&ctx, zeroize::Zeroizing::new(password.to_owned()));
                let deadline = Instant::now() + Duration::from_secs(20);
                while app.tabs[1].session.is_none() {
                    let _ = ctx.run(Default::default(), |ctx| app.password_prompt(ctx));
                    app.events(&ctx);
                    assert!(Instant::now() < deadline);
                    std::thread::sleep(Duration::from_millis(5));
                }
                let tab = &app.tabs[1];
                let s = tab.session.as_ref().unwrap();
                assert!(tab.protection.is_some() && s.dirty() && !tab.has_destination);
                assert_eq!(s.annotations.len(), 1);
                assert!(app.recovery.origins.contains_key(&tab.id));
            }
        }
    }

    #[test]
    fn changing_protection_invalidates_an_inflight_snapshot_even_at_the_same_revision() {
        let ctx = egui::Context::default();
        let mut recovery = Recovery::new(&ctx);
        let (tx, rx) = mpsc::channel();
        recovery.tx = tx;
        let mut t = Tracking::new(7, Instant::now());
        t.writing = Some(7);
        t.written = Some(6);
        recovery.tracking.insert(2, t);
        recovery.busy = true;
        recovery.protection_changed(2, Some(7));
        let t = recovery.tracking.get_mut(&2).unwrap();
        assert_eq!((t.writing, t.written), (None, None));
        assert!(t.observe(7, Instant::now()).unwrap() <= Instant::now());
        assert!(matches!(rx.try_recv(), Ok(Command::Clear(2))));
        assert!(recovery.busy);
    }

    #[test]
    fn interrupted_quit_keeps_autosaving_until_a_real_exit() {
        use eframe::App;
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.new_blank(&ctx);
        let deadline = Instant::now() + Duration::from_secs(15);
        while app.tabs[0].session.is_none() {
            app.events(&ctx);
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        let id = app.tabs[0].id;
        app.recovery_tick(&ctx);
        app.approve_exit(&ctx);
        let _ = ctx.run(Default::default(), |ctx| {
            app.update(ctx, &mut eframe::Frame::_new_kittest())
        });
        assert!(!app.exit_approved && app.recovery.tracking.contains_key(&id));
        app.request_close(None, &ctx);
        assert!(app.close_intent.is_some());
        app.approve_exit(&ctx);
        #[cfg(windows)]
        app.on_exit(None);
        #[cfg(not(windows))]
        app.on_exit();
        assert!(!app.recovery.tracking.contains_key(&id));
    }

    #[test]
    fn autosave_tracks_revision_and_does_not_mark_document_saved() {
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.new_blank(&ctx);
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            app.events(&ctx);
            app.recovery_tick(&ctx);
            if app.tabs[0].session.is_some() {
                break;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
        let id = app.tabs[0].id;
        app.recovery.tracking.get_mut(&id).unwrap().changed =
            Instant::now() - Duration::from_secs(6);
        loop {
            app.recovery_tick(&ctx);
            if app.recovery.tracking[&id].written == Some(0) {
                break;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(app.tabs[0].session.as_ref().unwrap().dirty());
        assert_eq!(app.recovery.label(id, 0), "Recovery copy saved");
        assert_eq!(app.recovery.label(id, 1), "Unsaved changes");
        app.tabs[0].session.as_mut().unwrap().mark_saved(0);
        app.recovery_tick(&ctx);
        assert!(!app.recovery.tracking.contains_key(&id));
    }
}
