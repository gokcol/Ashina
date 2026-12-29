//! Compare Documents: two versions side by side. What was removed, added or
//! changed is marked on both pages and listed on the right.
use super::*;
use mypdf_milestone0::compare::{Change, Kind};

mod job;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Mode {
    #[default]
    Text,
    Visual,
    Combined,
}
impl Mode {
    const ALL: [Self; 3] = [Self::Text, Self::Visual, Self::Combined];
    fn label(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::Visual => "Visual",
            Self::Combined => "Combined",
        }
    }
    fn description(self) -> &'static str {
        match self {
            Self::Text => "Find added, removed and changed words. For scans, choose Visual.",
            Self::Visual => {
                "Compare the appearance of pages, including scans, signatures, drawings and formatting."
            }
            Self::Combined => "Show word edits alongside changes to images, signatures and layout.",
        }
    }
}
fn region_label(change: &Change) -> &'static str {
    match (change.old_at, change.new_at, change.kind) {
        (None, Some(_), _) => "Page added",
        (Some(_), None, _) => "Page removed",
        (_, _, Kind::Added) => "New visible content",
        (_, _, Kind::Removed) => "Visible content removed",
        _ => "Page appearance changed",
    }
}

/// A version to compare: an open document or a file.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Pick {
    Tab(u64),
    File(PathBuf),
}
/// Choosing the two versions.
pub(super) struct Chooser {
    mode: Mode,
    pub older: Option<Pick>,
    pub newer: Option<Pick>,
}

/// The comparison canvas has no editable selection. Keep application and
/// file actions available without routing edits to a hidden document tool.
pub(super) fn allows_command(action: &str) -> bool {
    matches!(
        action,
        "about"
            | "help"
            | "whats_new"
            | "check_updates"
            | "settings"
            | "quit"
            | "close"
            | "home"
            | "new"
            | "open"
            | "reopen_closed"
            | "workspace"
            | "save"
            | "save_as"
            | "save_all"
            | "print"
            | "compare"
            | "compare_saved"
            | "inspector"
            | "recovery"
            | "theme_system"
            | "theme_light"
            | "theme_dark"
            | "toggle_menu_bar"
            | "window_minimize"
            | "window_maximize"
    )
}

pub(super) struct Comparison {
    pub older: u64,
    pub newer: u64,
    /// Private to this comparison. Never a regular tab, recent file or save target.
    pub(super) saved: Option<Box<Tab>>,
    job: Option<job::Job>,
    /// Revisions in display order, taken with the worker's immutable snapshots.
    revisions: Option<[Option<u64>; 2]>,
    stale: bool,
    pub(super) mode: Mode,
    pub result: Option<Result<Arc<Vec<Change>>, String>>,
    pub selected: Option<usize>,
    /// Scroll both versions (and the list) to the selected change.
    reveal: bool,
    /// Some pages had more text than Ashina reads.
    limited: bool,
}
impl Comparison {
    fn new(older: u64, newer: u64) -> Self {
        Self {
            older,
            newer,
            saved: None,
            job: None,
            revisions: None,
            stale: false,
            mode: Mode::Text,
            result: None,
            selected: None,
            reveal: false,
            limited: false,
        }
    }
    fn changes(&self) -> Arc<Vec<Change>> {
        match &self.result {
            Some(Ok(changes)) => changes.clone(),
            _ => Arc::default(),
        }
    }
    pub(super) fn select(&mut self, index: usize) {
        let count = self.changes().len();
        if count > 0 {
            self.selected = Some(index.min(count - 1));
            self.reveal = true;
        }
    }
    fn step(&mut self, forward: bool) {
        let count = self.changes().len();
        if count == 0 {
            return;
        }
        let next = match (self.selected, forward) {
            (None, _) => 0,
            (Some(i), true) => (i + 1) % count,
            (Some(i), false) => (i + count - 1) % count,
        };
        self.select(next);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Older,
    Newer,
}
impl Side {
    fn words(self, change: &Change) -> &[mypdf_milestone0::compare::Word] {
        match self {
            Side::Older => &change.old,
            Side::Newer => &change.new,
        }
    }
    fn at(self, change: &Change) -> Option<(usize, [f32; 4])> {
        match self {
            Side::Older => change.old_at,
            Side::Newer => change.new_at,
        }
    }
}

fn color(kind: Kind) -> Color32 {
    match kind {
        Kind::Removed => theme::danger(),
        Kind::Added => theme::success(),
        Kind::Changed => theme::warning(),
    }
}
fn label(kind: Kind) -> &'static str {
    match kind {
        Kind::Removed => "Removed",
        Kind::Added => "Added",
        Kind::Changed => "Changed",
    }
}
fn shorten(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        text.to_owned()
    } else {
        format!("{}…", text.chars().take(limit - 1).collect::<String>())
    }
}

/// The highlights of one version's page: neighbouring words on a line join
/// into one mark. Each mark names its change.
fn marks(changes: &[Change], side: Side, page: usize) -> Vec<(usize, [f32; 4])> {
    let mut out: Vec<(usize, [f32; 4])> = vec![];
    for (index, change) in changes.iter().enumerate() {
        let words = side.words(change);
        if words.is_empty() {
            if change.is_visual() {
                if let Some((p, r)) = side.at(change)
                    && p == page
                {
                    out.push((index, r));
                }
                continue;
            }
            // Where the words were taken out or would go.
            if let Some((p, r)) = side.at(change)
                && p == page
            {
                out.push((index, [r[0] - 1., r[1] - 1., r[2] + 1., r[3] + 1.]));
            }
            continue;
        }
        for word in words.iter().filter(|w| w.page == page) {
            match out.last_mut() {
                // The same line: the boxes overlap by most of their height.
                Some((i, r))
                    if *i == index
                        && r[3].min(word.rect[3]) - r[1].max(word.rect[1])
                            > 0.5 * (r[3] - r[1]).min(word.rect[3] - word.rect[1])
                        && word.rect[0] >= r[0]
                        && word.rect[0] - r[2] < 20. =>
                {
                    r[2] = r[2].max(word.rect[2]);
                    r[1] = r[1].min(word.rect[1]);
                    r[3] = r[3].max(word.rect[3]);
                }
                _ => out.push((index, word.rect)),
            }
        }
    }
    out
}

/// Draw a page's picture, asking for it when it is not drawn yet.
fn paint_page(ui: &egui::Ui, tab: &mut Tab, page: usize, rect: Rect, scale: f32, tick: u64) {
    let size = tab.pages[page];
    ui::shadow(ui.painter(), rect, 1, 2);
    ui.painter().rect_filled(rect, 0.0, Color32::WHITE);
    let key = viewer::raster_key(page, size, scale * ui.ctx().pixels_per_point(), false);
    tab.request(key);
    let fallback = tab
        .rasters
        .keys()
        .filter(|k| k.page == page && !k.thumbnail)
        .min_by_key(|k| k.scale.abs_diff(key.scale))
        .copied();
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    let shown = [Some(key), fallback]
        .into_iter()
        .flatten()
        .find(|k| tab.rasters.contains_key(k));
    if let Some(raster) = shown.and_then(|k| tab.rasters.get_mut(&k)) {
        raster.used = tick;
        ui.painter()
            .image(raster.texture.id(), rect, uv, Color32::WHITE);
    } else {
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            tab.render_errors
                .get(&page)
                .map(String::as_str)
                .unwrap_or("Rendering page…"),
            FontId::proportional(14.0),
            theme::muted(),
        );
    }
    ui.painter().rect_stroke(
        rect,
        0.0,
        Stroke::new(1.0, Color32::from_black_alpha(12)),
        egui::StrokeKind::Outside,
    );
}

/// One version's pages with its marks. Returns the change clicked on.
#[allow(clippy::too_many_arguments)]
fn column(
    ui: &mut egui::Ui,
    tab: &mut Tab,
    side: Side,
    changes: &[Change],
    selected: Option<usize>,
    reveal: bool,
    tick: u64,
    editor: &mut editing::EditorState,
) -> Option<usize> {
    ui.horizontal(|ui| {
        ui.add_space(12.);
        let (text, tint) = match side {
            Side::Older => ("Older", theme::muted()),
            Side::Newer => ("Newer", theme::accent()),
        };
        pill(ui, text, tint);
        ui.add(
            egui::Label::new(
                RichText::new(tab.name())
                    .font(ui::strong(ui, 13.))
                    .color(theme::ink()),
            )
            .truncate(),
        );
    });
    ui.add_space(4.);
    if tab.pages.is_empty() {
        ui.centered_and_justified(|ui| ui.spinner());
        return None;
    }
    let available = ui.available_size();
    let width = available.x - 14.;
    let widest = tab.pages.iter().map(|p| p.width).fold(1.0, f32::max);
    let scale = ((width - 32.) / widest).clamp(0.1, 4.);
    let mut tops = Vec::with_capacity(tab.pages.len());
    let mut height = 12.0;
    for page in &tab.pages {
        tops.push(height);
        height += page.height * scale + 16.0;
    }
    let mut scroll = egui::ScrollArea::vertical()
        .id_salt(("compare", tab.id))
        .auto_shrink([false, false]);
    if reveal
        && let Some(change) = selected.and_then(|i| changes.get(i))
        && let Some((page, r)) = side.at(change)
        && page < tops.len()
    {
        scroll =
            scroll.vertical_scroll_offset((tops[page] + r[1] * scale - available.y / 3.).max(0.));
    }
    let mut clicked = None;
    scroll.show_viewport(ui, |ui, viewport| {
        let (canvas, response) = ui.allocate_exact_size(vec2(width, height), egui::Sense::click());
        let pointer = response
            .clicked()
            .then(|| response.interact_pointer_pos())
            .flatten();
        for (page, top) in tops.iter().copied().enumerate() {
            let size = tab.pages[page];
            if top + size.height * scale < viewport.min.y - 200. || top > viewport.max.y + 200. {
                continue;
            }
            let page_rect = Rect::from_min_size(
                canvas.min + vec2((width - size.width * scale) / 2., top),
                vec2(size.width * scale, size.height * scale),
            );
            paint_page(ui, tab, page, page_rect, scale, tick);
            // The regular page worker omits editable overlays, including saved stamps.
            if let Some(s) = tab.session.as_ref().filter(|s| s.editable) {
                for a in s
                    .annotations
                    .iter()
                    .filter(|a| a.page == page && !a.object.hidden)
                {
                    editing::paint_annotation(editor, ui.ctx(), ui.painter(), page_rect, scale, a);
                }
            }
            for (index, r) in marks(changes, side, page) {
                let mark = Rect::from_min_max(
                    page_rect.min + vec2(r[0], r[1]) * scale,
                    page_rect.min + vec2(r[2], r[3]) * scale,
                )
                .expand(1.)
                .intersect(page_rect);
                let tint = color(changes[index].kind);
                let chosen = selected == Some(index);
                ui.painter().rect_filled(
                    mark,
                    2.,
                    tint.gamma_multiply(if changes[index].is_visual() {
                        if chosen { 0.17 } else { 0.08 }
                    } else if chosen {
                        0.42
                    } else {
                        0.24
                    }),
                );
                if chosen || changes[index].is_visual() {
                    ui.painter().rect_stroke(
                        mark,
                        2.,
                        Stroke::new(
                            if chosen { 2. } else { 1. },
                            if chosen {
                                tint
                            } else {
                                tint.gamma_multiply(0.65)
                            },
                        ),
                        egui::StrokeKind::Outside,
                    );
                }
                if pointer.is_some_and(|p| mark.expand(2.).contains(p)) {
                    clicked = Some(index);
                }
            }
        }
    });
    clicked
}

impl Viewer {
    pub(super) fn can_compare_saved(&self) -> bool {
        !self.home.visible
            && self.tabs.get(self.active).is_some_and(|t| {
                t.has_destination
                    && t.disk_fingerprint.is_some()
                    && t.protection.is_none()
                    && t.session.is_some()
            })
    }

    pub(super) fn compare_last_saved(&mut self, ctx: &egui::Context) {
        if !self.can_compare_saved() {
            self.status = Some((
                "Compare with Last Saved needs a saved PDF without password protection.".into(),
                false,
            ));
            return;
        }
        if self.saving_tab.is_some()
            || self.content.busy
            || self.organizer.busy
            || self.signature_busy
            || self.digital.busy
        {
            self.status = Some((
                "Wait for the current operation before comparing.".into(),
                false,
            ));
            return;
        }
        let id = self.tabs[self.active].id;
        if self.unfinished_edit(Some(id)) || !self.apply_pending_annotation() {
            return;
        }
        if self.pending_document_edits(&self.tabs[self.active]) {
            self.status = Some(("Apply the current edit before comparing.".into(), false));
            return;
        }
        let path = self.tabs[self.active].path.clone();
        let mut saved = self.load_tab(path, None, ctx);
        saved.remember_open = false;
        saved.restore_view = false;
        saved.path = PathBuf::from(format!("Last saved · {}", saved.name()));
        let mut comparison = Comparison::new(saved.id, id);
        comparison.saved = Some(Box::new(saved));
        comparison.mode = Mode::Combined;
        self.comparison = Some(comparison);
    }

    pub(super) fn request_compare(&mut self) {
        let newer = (!self.home.visible)
            .then(|| self.tabs.get(self.active))
            .flatten()
            .map(|t| Pick::Tab(t.id));
        let older = match self.tabs.as_slice() {
            [a, b] => [a, b]
                .into_iter()
                .find(|t| Some(Pick::Tab(t.id)) != newer)
                .map(|t| Pick::Tab(t.id)),
            _ => None,
        };
        self.compare_chooser = Some(Chooser {
            older,
            newer,
            mode: Mode::Text,
        });
    }

    fn pick_name(&self, pick: &Pick) -> String {
        match pick {
            Pick::Tab(id) => self
                .tabs
                .iter()
                .find(|t| t.id == *id)
                .map(|t| t.name())
                .unwrap_or_default(),
            Pick::File(path) => path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
                .into_owned(),
        }
    }

    pub(super) fn compare_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut chooser) = self.compare_chooser.take() else {
            return;
        };
        let documents: Vec<(Pick, String)> = self
            .tabs
            .iter()
            .filter(|t| t.error.is_none())
            .map(|t| (Pick::Tab(t.id), t.name()))
            .collect();
        let names = [&chooser.older, &chooser.newer].map(|p| p.as_ref().map(|p| self.pick_name(p)));
        let same = chooser.older.is_some() && chooser.older == chooser.newer;
        let ready = chooser.older.is_some() && chooser.newer.is_some() && !same;
        let (mut browse, mut start, mut cancel) = (None, false, false);
        let modal = egui::Modal::new(egui::Id::new("compare_documents"))
            .backdrop_color(Color32::from_black_alpha(64))
            .frame(ui::modal_frame())
            .show(ctx, |ui| {
                ui.set_width(380.);
                ui::modal_close(ui, true);
                ui.vertical_centered(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(54., 54.), egui::Sense::hover());
                    ui::badge(
                        ui.painter(),
                        r,
                        Icon::Compare,
                        ui::Fill::Brand,
                        Color32::WHITE,
                    );
                    ui.add_space(12.);
                    ui::title(ui, "Compare documents", 16.);
                });
                ui.add_space(10.);
                ui::dialog_scroll(ui, "compare_options", 420., 247., |ui| {
                    if let Some(i) =
                        ui::segmented(ui, &Mode::ALL.map(Mode::label), chooser.mode as usize)
                    {
                        chooser.mode = Mode::ALL[i];
                    }
                    ui.label(
                        RichText::new(chooser.mode.description())
                            .size(12.5)
                            .color(theme::muted()),
                    );
                    ui.add_space(10.);
                    for (side, title) in [
                        (Side::Older, "Older version"),
                        (Side::Newer, "Newer version"),
                    ] {
                        let (current, name) = match side {
                            Side::Older => (&mut chooser.older, &names[0]),
                            Side::Newer => (&mut chooser.newer, &names[1]),
                        };
                        ui::field(ui, title, |ui| {
                            egui::ComboBox::from_id_salt(("compare_pick", title))
                                .width(ui.available_width())
                                .selected_text(name.clone().unwrap_or_else(|| "Choose…".into()))
                                .show_ui(ui, |ui| {
                                    for (pick, document) in &documents {
                                        if ui
                                            .selectable_label(
                                                current.as_ref() == Some(pick),
                                                document,
                                            )
                                            .clicked()
                                        {
                                            *current = Some(pick.clone());
                                        }
                                    }
                                    if !documents.is_empty() {
                                        ui.separator();
                                    }
                                    if ui.selectable_label(false, "Choose a file…").clicked() {
                                        browse = Some(side);
                                    }
                                });
                        });
                        ui.add_space(6.);
                    }
                    if ui
                        .add(ActionButton::new(Icon::Swap, "Swap older and newer"))
                        .clicked()
                    {
                        std::mem::swap(&mut chooser.older, &mut chooser.newer);
                    }
                    if same {
                        ui.add_space(4.);
                        ui::callout(ui, ui::Tone::Warning, "Choose two different documents.");
                    }
                });
                ui.add_space(14.);
                let half = (ui.available_width() - 10.) / 2.;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.;
                    ui.allocate_ui(vec2(half, 32.), |ui| {
                        cancel =
                            ui::dialog_button(ui, "Cancel", ui::DialogTone::Secondary).clicked();
                    });
                    ui.allocate_ui(vec2(half, 32.), |ui| {
                        ui.add_enabled_ui(ready, |ui| {
                            start =
                                ui::dialog_button(ui, "Compare", ui::DialogTone::Primary).clicked();
                        });
                    });
                });
            });
        if ui::cancelled(&modal) {
            cancel = true;
        }
        if let Some(side) = browse
            && let Some(path) = self.native_pick(
                rfd::FileDialog::new()
                    .set_title(match side {
                        Side::Older => "Choose the older version",
                        Side::Newer => "Choose the newer version",
                    })
                    .add_filter("PDF documents", &["pdf"]),
            )
        {
            let path = std::fs::canonicalize(&path).unwrap_or(path);
            // A file that is already open is the open document.
            let pick = self
                .tabs
                .iter()
                .find(|t| t.path == path)
                .map_or(Pick::File(path), |t| Pick::Tab(t.id));
            match side {
                Side::Older => chooser.older = Some(pick),
                Side::Newer => chooser.newer = Some(pick),
            }
        }
        if start && ready {
            if let (Some(older), Some(newer)) = (chooser.older, chooser.newer) {
                self.start_compare(older, newer, ctx);
                if let Some(c) = &mut self.comparison {
                    c.mode = chooser.mode;
                }
            }
        } else if !cancel {
            self.compare_chooser = Some(chooser);
        }
    }

    pub(super) fn start_compare(&mut self, older: Pick, newer: Pick, ctx: &egui::Context) {
        let tab_of = |this: &mut Self, pick: Pick| match pick {
            Pick::Tab(id) => this.tabs.iter().any(|t| t.id == id).then_some(id),
            Pick::File(path) => {
                this.open(path.clone(), ctx);
                let path = std::fs::canonicalize(&path).unwrap_or(path);
                this.tabs.iter().find(|t| t.path == path).map(|t| t.id)
            }
        };
        let (Some(older), Some(newer)) = (tab_of(self, older), tab_of(self, newer)) else {
            return;
        };
        if older == newer {
            self.status = Some(("Choose two different documents.".into(), true));
            return;
        }
        if let Some(index) = self.tabs.iter().position(|t| t.id == newer) {
            self.active = index;
        }
        self.home.visible = false;
        self.comparison = Some(Comparison::new(older, newer));
    }

    /// Start or finish the comparison as both versions become ready. Ends it
    /// when either is closed or another document is chosen.
    pub(super) fn compare_tick(&mut self, ctx: &egui::Context) {
        let Some(c) = &mut self.comparison else {
            return;
        };
        let find = |id: u64| {
            self.tabs
                .iter()
                .chain(c.saved.as_deref())
                .find(|t| t.id == id)
        };
        let (Some(a), Some(b)) = (find(c.older), find(c.newer)) else {
            self.comparison = None;
            return;
        };
        let active = self.tabs.get(self.active).map(|t| t.id);
        if self.home.visible
            || (active != Some(c.newer) && !(c.saved.is_some() && active == Some(c.older)))
        {
            self.comparison = None;
            return;
        }
        let revisions = [a, b].map(|t| t.session.as_ref().map(|s| s.revision()));
        // Check before polling, even when the result was ready on a previous frame.
        // Undo/Redo can change either page under the comparison without changing
        // tab IDs or on-disk fingerprints.
        if c.revisions.is_some_and(|started| started != revisions) {
            c.job = None;
            c.revisions = None;
            c.stale = true;
            c.result = Some(Err(
                "A document changed. Compare again to see the latest changes.".into(),
            ));
            c.selected = None;
            c.reveal = false;
            c.limited = false;
            return;
        }
        if c.result.is_none() && c.job.is_none() {
            let files = [a, b];
            if let Some((tab, error)) = files
                .into_iter()
                .find_map(|t| t.error.as_ref().map(|e| (t.name(), e)))
            {
                c.result = Some(Err(format!("{tab} could not be opened. {error}")));
            } else if files
                .iter()
                .any(|t| t.protection.as_ref().is_some_and(|p| p.restricted()))
                || c.saved.as_ref().is_some_and(|t| t.locked.is_some())
            {
                c.result = Some(Err(
                    "Comparison is unavailable for this protected PDF.".into()
                ));
            } else if files
                .iter()
                .all(|t| !t.pages.is_empty() && (c.mode == Mode::Visual || t.index_done))
            {
                if c.saved.is_some()
                    && (a.disk_fingerprint.is_none() || a.disk_fingerprint != b.disk_fingerprint)
                {
                    c.result = Some(Err("The PDF on disk changed outside Ashina. Use Save As to keep your edits separately.".into()));
                    return;
                }
                c.limited = c.mode != Mode::Visual
                    && files
                        .iter()
                        .any(|t| t.search_limited || t.text.iter().flatten().any(|t| t.limited));
                c.revisions = Some(revisions);
                c.job = Some(job::Job::start(a, b, c.mode, ctx));
            }
        }
        if let Some(job) = &c.job {
            match job.try_recv() {
                Ok(result) => {
                    c.job = None;
                    let first = result.as_ref().is_ok_and(|r| !r.is_empty());
                    c.result = Some(result.map(Arc::new));
                    if first {
                        c.select(0);
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    c.job = None;
                    c.result = Some(Err("Ashina could not compare these documents.".into()));
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
    }

    pub(super) fn compare_screen(&mut self, ctx: &egui::Context) {
        let Some(c) = &mut self.comparison else {
            return;
        };
        let changes = c.changes();
        if !ctx.wants_keyboard_input() {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)) {
                c.step(true);
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)) {
                c.step(false);
            }
        }
        let names = [c.older, c.newer].map(|id| {
            self.tabs
                .iter()
                .chain(c.saved.as_deref())
                .find(|t| t.id == id)
                .map(|t| t.name())
                .unwrap_or_default()
        });
        let (mut done, mut swap, mut rerun) = (false, false, false);
        let mut mode = c.mode;
        egui::TopBottomPanel::top("compare_bar")
            .frame(
                egui::Frame::new()
                    .fill(theme::toolbar())
                    .inner_margin(egui::Margin::symmetric(12, 6)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(20., 20.), egui::Sense::hover());
                    ui::draw_icon(ui.painter(), r, Icon::Compare, theme::accent());
                    egui::ComboBox::from_id_salt("compare_mode")
                        .width(112.)
                        .selected_text(mode.label())
                        .show_ui(ui, |ui| {
                            for option in Mode::ALL {
                                ui.selectable_value(&mut mode, option, option.label())
                                    .on_hover_text(option.description());
                            }
                        });
                    ui.add_space(6.);
                    ui.add_sized(
                        [(ui.available_width() - 400.).max(0.), ui::target_size(29.)],
                        egui::Label::new(
                            RichText::new(format!("{}  →  {}", names[0], names[1]))
                                .size(12.5)
                                .color(theme::muted()),
                        )
                        .truncate(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.;
                        done = ui
                            .add(ActionButton::new(Icon::Check, "Done").primary())
                            .clicked();
                        // Keep the change list reachable even when its panel is closed.
                        if panels::Side::Right
                            .toggle(ui, self.inspector, || Some((Icon::Compare, "Changes")))
                        {
                            self.inspector = !self.inspector;
                        }
                        swap = ui
                            .add(ActionButton::new(Icon::Swap, "Swap sides"))
                            .on_hover_text("Show the newer version on the left")
                            .clicked();
                        if !matches!(c.result, Some(Ok(_))) {
                            return;
                        }
                        ui.add_space(10.);
                        let any = !changes.is_empty();
                        if ui
                            .add_enabled(
                                any,
                                ActionButton::new(Icon::Right, "Next change")
                                    .compact()
                                    .tooltip("Next change · ↓"),
                            )
                            .clicked()
                        {
                            c.step(true);
                        }
                        let position = match c.selected {
                            Some(i) if any => format!("{} of {}", i + 1, changes.len()),
                            _ => format!("{} changes", changes.len()),
                        };
                        ui.label(RichText::new(position).size(12.5).color(theme::muted()));
                        if ui
                            .add_enabled(
                                any,
                                ActionButton::new(Icon::Left, "Previous change")
                                    .compact()
                                    .tooltip("Previous change · ↑"),
                            )
                            .clicked()
                        {
                            c.step(false);
                        }
                    });
                });
            });
        if self.inspector {
            self.change_list(ctx, &changes);
        }
        let Some(c) = &mut self.comparison else {
            return;
        };
        let reveal = std::mem::take(&mut c.reveal);
        let (older, newer, selected, result) = (c.older, c.newer, c.selected, c.result.clone());
        let mut clicked = None;
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(theme::canvas())
                    .inner_margin(egui::Margin::symmetric(0, 8)),
            )
            .show(ctx, |ui| {
                match &result {
                    None => {
                        ui.centered_and_justified(|ui| {
                            ui.vertical_centered(|ui| {
                                ui.add_space(ui.available_height() * 0.4);
                                ui.spinner();
                                ui.label(
                                    RichText::new(c.job.as_ref().map_or_else(
                                        || "Reading both versions…".into(),
                                        job::Job::label,
                                    ))
                                    .color(theme::muted()),
                                );
                            });
                        });
                        return;
                    }
                    Some(Err(message)) => {
                        ui.vertical_centered(|ui| {
                            ui.add_space(ui.available_height() * 0.3);
                            ui.set_max_width(420.);
                            ui::callout(ui, ui::Tone::Warning, message);
                            if c.stale {
                                ui.add_space(8.);
                                rerun = ui
                                    .add(
                                        ActionButton::new(Icon::Compare, "Compare again").primary(),
                                    )
                                    .clicked();
                            }
                        });
                        return;
                    }
                    Some(Ok(_)) => {}
                }
                let full = ui.available_rect_before_wrap();
                let half = (full.width() - 1.) / 2.;
                let left = Rect::from_min_size(full.min, vec2(half, full.height()));
                let right =
                    Rect::from_min_size(full.min + vec2(half + 1., 0.), vec2(half, full.height()));
                ui.painter().vline(
                    full.center().x,
                    full.y_range(),
                    Stroke::new(1., theme::line()),
                );
                let tick = self.tick;
                for (rect, id, side) in [(left, older, Side::Older), (right, newer, Side::Newer)] {
                    let Some(tab) = self
                        .tabs
                        .iter_mut()
                        .chain(c.saved.as_deref_mut())
                        .find(|t| t.id == id)
                    else {
                        return;
                    };
                    let mut column_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(rect)
                            .layout(egui::Layout::top_down(egui::Align::Min)),
                    );
                    if let Some(index) = column(
                        &mut column_ui,
                        tab,
                        side,
                        &changes,
                        selected,
                        reveal,
                        tick,
                        &mut self.editor,
                    ) {
                        clicked = Some(index);
                    }
                }
                ui.allocate_rect(full, egui::Sense::hover());
            });
        if let Some(c) = &mut self.comparison
            && let Some(index) = clicked
        {
            c.select(index);
        }
        if let Some(c) = &mut self.comparison
            && (swap || rerun || mode != c.mode)
        {
            let (older, newer) = if swap {
                (c.newer, c.older)
            } else {
                (c.older, c.newer)
            };
            let saved = c.saved.take();
            *c = Comparison::new(older, newer);
            c.saved = saved;
            c.mode = mode;
            ctx.request_repaint();
            if let Some(index) = self.tabs.iter().position(|t| t.id == newer) {
                self.active = index;
            }
        }
        if done {
            self.comparison = None;
        }
    }

    fn change_list(&mut self, ctx: &egui::Context, changes: &[Change]) {
        let Some(c) = &mut self.comparison else {
            return;
        };
        let reveal = c.reveal;
        let limited = c.limited;
        let ready = matches!(c.result, Some(Ok(_)));
        panels::fixed_right("compare_changes", 300.)
            .frame(
                egui::Frame::new()
                    .fill(theme::paper())
                    .inner_margin(egui::Margin::symmetric(14, 12)),
            )
            .show(ctx, |ui| {
                panels::heading(ui, "Changes");
                if !ready {
                    if c.stale {
                        ui::caption(ui, "Previous results are out of date.");
                    } else if c.result.is_none() {
                        ui::caption(ui, "The list appears when both versions are read.");
                    }
                    return;
                }
                let count = |kind| changes.iter().filter(|c| c.kind == kind).count();
                ui.horizontal_wrapped(|ui| {
                    for kind in [Kind::Changed, Kind::Added, Kind::Removed] {
                        pill(ui, &format!("{} {}", count(kind), label(kind).to_lowercase()), color(kind));
                    }
                });
                if limited {
                    ui.add_space(6.);
                    ui::callout(ui, ui::Tone::Warning, "Some pages have more text than Ashina reads, so changes there may be missed.");
                }
                ui.add_space(8.);
                if changes.is_empty() {
                    ui::callout(ui, ui::Tone::Success, match c.mode {
                        Mode::Text=>"Both versions have the same words in the same order.",
                        Mode::Visual=>"No visible differences found at the comparison resolution.",
                        Mode::Combined=>"No text or visual differences found at the comparison resolution.",
                    });
                }
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    for (index, change) in changes.iter().enumerate() {
                        let chosen = c.selected == Some(index);
                        let response = egui::Frame::new()
                            .fill(if chosen { theme::accent_soft() } else { theme::surface() })
                            .stroke(Stroke::new(1., if chosen { theme::accent_line() } else { theme::line() }))
                            .corner_radius(9)
                            .inner_margin(egui::Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    pill(ui, label(change.kind), color(change.kind));
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        ui.label(RichText::new(format!("Page {}", change.page() + 1)).size(11.5).color(theme::muted()));
                                    });
                                });
                                if change.is_visual() {
                                    ui.label(region_label(change));
                                    if let (Some((a,_)),Some((b,_)))=(change.old_at,change.new_at) && a!=b{
                                        ui.small(format!("Page {} → {}",a+1,b+1));
                                    }
                                }
                                let (old, new) = (change.old_text(), change.new_text());
                                if !old.is_empty() {
                                    ui.add(egui::Label::new(RichText::new(shorten(&old, 160)).size(12.5).strikethrough().color(theme::danger())).wrap());
                                }
                                if !new.is_empty() {
                                    ui.add(egui::Label::new(RichText::new(shorten(&new, 160)).size(12.5).color(theme::ink())).wrap());
                                }
                            })
                            .response
                            .interact(egui::Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        response.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("{} on page {}", label(change.kind), change.page() + 1))
                        });
                        if chosen && reveal {
                            response.scroll_to_me(Some(egui::Align::Center));
                        }
                        if response.clicked() {
                            c.select(index);
                        }
                        ui.add_space(5.);
                    }
                    ui.add_space(4.);
                    ui.label(
                        RichText::new(c.mode.description())
                            .size(11.5)
                            .color(theme::muted()),
                    );
                });
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::App;

    #[test]
    fn comparison_does_not_route_edits_to_a_hidden_page_organizer() {
        use mypdf_milestone0::{annotations, convert};
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        for name in ["Older.pdf", "Newer.pdf"] {
            app.open_memory(name.into(), convert::blank(500., 700.).unwrap(), &ctx);
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while app.tabs.iter().any(|t| !t.index_done) {
            assert!(std::time::Instant::now() < deadline);
            app.events(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let mark = annotations::Annotation::new(
            0,
            [20., 100., 140., 200.],
            annotations::Kind::Rectangle,
            Default::default(),
        );
        let session = app.tabs[1].session.as_mut().unwrap();
        session.commit(vec![mark]).unwrap();
        let revision = session.revision();
        app.editor.mode = editing::Mode::Pages;
        app.start_compare(Pick::Tab(app.tabs[0].id), Pick::Tab(app.tabs[1].id), &ctx);
        for command in [
            "duplicate",
            "cut",
            "delete",
            "paste",
            "edit_undo",
            "undo",
            "annotate_pen",
        ] {
            app.action(command, &ctx);
        }
        for (key, modifiers) in [
            (egui::Key::Delete, egui::Modifiers::NONE),
            (egui::Key::D, egui::Modifiers::COMMAND),
            (egui::Key::Z, egui::Modifiers::COMMAND),
        ] {
            let _ = ctx.run(
                egui::RawInput {
                    events: vec![egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers,
                    }],
                    modifiers,
                    ..Default::default()
                },
                |ctx| app.shortcuts(ctx),
            );
        }
        assert!(!app.organizer.busy);
        assert!(app.editor.mode == editing::Mode::Pages);
        assert_eq!(app.tabs[1].session.as_ref().unwrap().revision(), revision);
        let inspector = app.inspector;
        app.action("inspector", &ctx);
        assert_ne!(app.inspector, inspector);
        app.action("close", &ctx);
        assert_eq!(app.close_intent, Some(Some(app.tabs[1].id)));
    }

    #[test]
    fn compare_with_last_saved_invalidates_after_undo_and_swapped_redo() {
        use crate::desktop::tests::{click_event, test_button_center};
        use mypdf_milestone0::{annotations, convert};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Marked.pdf");
        std::fs::write(&path, convert::blank(500., 700.).unwrap()).unwrap();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.open(path, &ctx);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let tick = |app: &mut Viewer| {
            assert!(std::time::Instant::now() < deadline, "{:?}", app.status);
            app.events(&ctx);
            app.compare_tick(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        let click = |app: &mut Viewer, label: &str| {
            let mut frame = |events| {
                ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1280., 800.))),
                        events,
                        ..Default::default()
                    },
                    |ctx| app.compare_screen(ctx),
                )
            };
            frame(vec![]);
            let at = test_button_center(&frame(vec![]), label);
            for pressed in [true, false] {
                frame(click_event(at, pressed));
            }
        };
        while !app.tabs[0].index_done {
            tick(&mut app);
        }
        let mark = annotations::Annotation::new(
            0,
            [20., 100., 140., 200.],
            annotations::Kind::Rectangle,
            Default::default(),
        );
        app.tabs[0]
            .session
            .as_mut()
            .unwrap()
            .commit(vec![mark])
            .unwrap();
        app.action("compare_saved", &ctx);
        while app.comparison.as_ref().unwrap().result.is_none() {
            tick(&mut app);
        }
        assert!(
            app.comparison
                .as_ref()
                .unwrap()
                .changes()
                .iter()
                .any(Change::is_visual)
        );
        app.editor_undo(false);
        tick(&mut app);
        let c = app.comparison.as_ref().unwrap();
        assert!(c.stale && c.changes().is_empty() && c.selected.is_none());
        click(&mut app, "Compare again");
        while app.comparison.as_ref().unwrap().result.is_none() {
            tick(&mut app);
        }
        let c = app.comparison.as_ref().unwrap();
        assert!(matches!(&c.result, Some(Ok(changes)) if changes.is_empty()));
        click(&mut app, "Swap sides");
        tick(&mut app);
        let c = app.comparison.as_ref().unwrap();
        assert_eq!(c.older, app.tabs[0].id);
        assert!(c.revisions.is_some() && !c.stale);
        app.editor_undo(true);
        tick(&mut app);
        let c = app.comparison.as_ref().unwrap();
        assert!(c.stale && c.job.is_none() && matches!(&c.result, Some(Err(_))));
        click(&mut app, "Done");
        assert!(app.comparison.is_none());
    }

    #[test]
    fn compare_with_last_saved_is_read_only_and_rejects_external_replacements() {
        use mypdf_milestone0::{annotations, convert};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Current.pdf");
        let original = convert::blank(500., 700.).unwrap();
        std::fs::write(&path, &original).unwrap();
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.open(path.clone(), &ctx);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let tick = |app: &mut Viewer| {
            assert!(std::time::Instant::now() < deadline, "{:?}", app.status);
            app.events(&ctx);
            app.compare_tick(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        while !app.tabs[0].index_done {
            tick(&mut app);
        }
        let id = app.tabs[0].id;
        let mark = annotations::Annotation::new(
            0,
            [20., 100., 140., 200.],
            annotations::Kind::Rectangle,
            Default::default(),
        );
        app.tabs[0]
            .session
            .as_mut()
            .unwrap()
            .commit(vec![mark])
            .unwrap();
        for changed in [false, true] {
            if changed {
                std::fs::write(&path, convert::blank(400., 500.).unwrap()).unwrap();
            }
            app.action("compare_saved", &ctx);
            while app.comparison.as_ref().unwrap().result.is_none() {
                tick(&mut app);
            }
            let c = app.comparison.take().unwrap();
            assert_eq!(c.mode, Mode::Combined);
            assert_eq!(c.newer, id);
            assert_eq!(app.tabs.len(), 1, "snapshot is not a user tab");
            assert!(app.tabs[0].session.as_ref().unwrap().dirty());
            if changed {
                assert!(c.result.unwrap().unwrap_err().contains("outside Ashina"));
            } else {
                assert!(c.changes().iter().any(Change::is_visual));
                assert_eq!(std::fs::read(&path).unwrap(), original);
            }
        }
    }

    #[test]
    fn comparison_includes_unsaved_artwork_and_avoids_counting_a_word_twice() {
        use mypdf_milestone0::{annotations, convert};
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        for n in ["24", "37"] {
            app.open_memory(
                format!("{n}.pdf").into(),
                convert::text_to_pdf(&format!("Counted {n} nests"), false).unwrap(),
                &ctx,
            );
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        let frame = |app: &mut Viewer| {
            assert!(std::time::Instant::now() < deadline);
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1280., 800.))),
                    ..Default::default()
                },
                |ctx| app.update(ctx, &mut eframe::Frame::_new_kittest()),
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        while app.tabs.iter().any(|t| !t.index_done) {
            frame(&mut app);
        }
        let newer = app.tabs[1].session.as_mut().unwrap();
        let mark = annotations::Annotation::new(
            0,
            [100., 320., 200., 400.],
            annotations::Kind::Rectangle,
            annotations::Style::default(),
        );
        newer.commit(vec![mark]).unwrap();
        let older = app.tabs[0].id;
        let newer = app.tabs[1].id;
        for mode in [Mode::Visual, Mode::Combined] {
            app.start_compare(Pick::Tab(older), Pick::Tab(newer), &ctx);
            app.comparison.as_mut().unwrap().mode = mode;
            while app.comparison.as_ref().unwrap().result.is_none() {
                frame(&mut app);
            }
            let session = app.comparison.as_ref().unwrap();
            let changes = session.result.as_ref().unwrap().as_ref().unwrap();
            assert!(
                changes
                    .iter()
                    .any(|c| c.is_visual() && c.new_at.unwrap().1[1] > 300.)
            );
            if mode == Mode::Combined {
                assert_eq!(changes.len(), 2, "{changes:?}");
                assert_eq!(changes[0].old_text(), "24");
                assert_eq!(changes[0].new_text(), "37");
            } else {
                assert!(changes.iter().all(Change::is_visual));
            }
            assert_eq!(session.selected, Some(0));
            assert!(app.tabs[1].session.as_ref().unwrap().dirty());
        }
    }

    #[test]
    fn two_versions_are_compared_side_by_side_and_changes_can_be_stepped() {
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        let older =
            "Payment is due in thirty days.\nThe seller insures the goods.\nDisputes go to Ankara.";
        let newer =
            "Payment is due in sixty days.\nDisputes go to Ankara.\nThis starts on signing.";
        for (name, text) in [("Old.pdf", older), ("New.pdf", newer)] {
            let pdf = mypdf_milestone0::convert::text_to_pdf(text, false).unwrap();
            app.open_memory(PathBuf::from(name), pdf, &ctx);
        }
        let ids = [app.tabs[0].id, app.tabs[1].id];
        let frame = |app: &mut Viewer| {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1300., 860.))),
                    ..Default::default()
                },
                |ctx| app.update(ctx, &mut eframe::Frame::_new_kittest()),
            );
        };
        // Choosing: the open document is the newer version, the other one older.
        app.request_compare();
        let chooser = app.compare_chooser.as_ref().unwrap();
        assert_eq!(chooser.newer, Some(Pick::Tab(ids[1])));
        assert_eq!(chooser.older, Some(Pick::Tab(ids[0])));
        app.compare_chooser = None;
        app.start_compare(Pick::Tab(ids[0]), Pick::Tab(ids[1]), &ctx);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while app.comparison.as_ref().is_some_and(|c| c.result.is_none()) {
            assert!(std::time::Instant::now() < deadline);
            frame(&mut app);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let c = app.comparison.as_ref().unwrap();
        let changes = c.changes();
        let kinds: Vec<Kind> = changes.iter().map(|c| c.kind).collect();
        assert_eq!(kinds, [Kind::Changed, Kind::Removed, Kind::Added]);
        assert_eq!(c.selected, Some(0), "the first change is shown");
        // Down and up step through them, wrapping around.
        let key = |app: &mut Viewer, key| {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1300., 860.))),
                    events: [true, false]
                        .map(|pressed| egui::Event::Key {
                            key,
                            physical_key: None,
                            pressed,
                            repeat: false,
                            modifiers: egui::Modifiers::NONE,
                        })
                        .to_vec(),
                    ..Default::default()
                },
                |ctx| app.update(ctx, &mut eframe::Frame::_new_kittest()),
            );
        };
        key(&mut app, egui::Key::ArrowDown);
        assert_eq!(app.comparison.as_ref().unwrap().selected, Some(1));
        key(&mut app, egui::Key::ArrowUp);
        key(&mut app, egui::Key::ArrowUp);
        assert_eq!(app.comparison.as_ref().unwrap().selected, Some(2));
        // Choosing another document ends the comparison; the tabs stay.
        app.active = 0;
        frame(&mut app);
        assert!(app.comparison.is_none());
        assert_eq!(app.tabs.len(), 2);
        // Swapping sides compares the other way round.
        app.start_compare(Pick::Tab(ids[1]), Pick::Tab(ids[0]), &ctx);
        while app.comparison.as_ref().is_some_and(|c| c.result.is_none()) {
            assert!(std::time::Instant::now() < deadline);
            frame(&mut app);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let kinds: Vec<Kind> = app
            .comparison
            .as_ref()
            .unwrap()
            .changes()
            .iter()
            .map(|c| c.kind)
            .collect();
        assert_eq!(kinds, [Kind::Changed, Kind::Added, Kind::Removed]);
    }
}
