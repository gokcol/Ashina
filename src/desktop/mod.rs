#[cfg(any(windows, test))]
mod graphics;
#[cfg(windows)]
pub(crate) use graphics::{run_windows_graphics, windows_graphics};
#[cfg(all(windows, test))]
#[allow(unused_imports)]
pub(crate) use graphics::{test_rejected_glow, validate_parallels_gl, windows_software_graphics};

mod annotation_geometry;
mod annotation_image;
mod annotation_render;
mod annotation_text;
mod asset_collections;
mod clipboard;
mod command;
mod comment_thread;
mod comparison;
mod content;
mod details;
mod digital;
mod editing;
#[cfg(test)]
mod footer_tests;
mod form_tools;
mod header_footer;
mod health;
mod home;
pub mod icon;
mod insert_files;
mod interface;
mod line_labels;
#[cfg(target_os = "macos")]
mod mac_touch;
#[cfg(all(target_os = "macos", not(feature = "mac-app-store")))]
mod mac_updater;
mod manipulation;
mod memory;
mod menu;
mod navigate;
mod navigation_editor;
mod nup;
pub mod open_with;
mod organize;
mod page_resize;
mod panels;
#[cfg(any(windows, test))]
mod parallels;
mod pen_tools;
#[cfg(any(not(target_os = "macos"), test))]
mod portable_menu;
mod preferences;
#[cfg(test)]
mod preview;
mod print;
mod productivity;
mod properties;
mod protect;
mod reading;
mod recent_menu;
mod recognize;
mod recovery;
mod redaction;
mod review;
mod save;
mod search_results;
mod selection;
mod selection_keys;
mod sharing;
mod shell_menu;
mod shrink;
mod sign_tools;
mod signatures;
mod stamp_properties;
mod styles;
mod svg_visual;
mod table_tools;
mod tabs;
#[cfg(test)]
#[path = "../../tests/support/cases.rs"]
mod test_config;
mod text_selection;
mod theme;
#[cfg(test)]
mod thumbnail_tests;
mod thumbnails;
mod touch_navigation;
mod touch_tools;
mod translation;
mod translation_note;
mod ui;
mod updates;
mod voice_audio;
mod watermark;
#[cfg(any(target_os = "windows", test))]
mod wheel;
mod window_drag;
#[cfg(any(target_os = "windows", test))]
mod window_fit;
mod workbench;
mod workspace;
mod xfa;
mod zen;
use interface::{StatusContext, tab_caption};
use ui::{ActionButton, Icon};

use eframe::egui::{self, Color32, FontId, Rect, RichText, Stroke, TextureHandle, pos2, vec2};
use mypdf_milestone0::navigation;
use mypdf_milestone0::viewer::{self, Event, PageSize, PageText, RasterKey, SearchHit, Worker};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, mpsc};

const CACHE_BUDGET: usize = 128 * 1024 * 1024;
const HISTORY_BUDGET: usize = 512 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq)]
enum Zoom {
    Width,
    Page,
    Scale(f32),
}
#[derive(Clone)]
struct Raster {
    texture: TextureHandle,
    bytes: usize,
    used: u64,
}
struct Tab {
    last_used: u64,
    document_group: u64,
    placement_guides: Option<(u64, usize, mypdf_milestone0::form_detect::PageGuides)>,
    id: u64,
    path: PathBuf,
    /// False for new, imported, or recovered in-memory documents until first Save.
    has_destination: bool,
    disk_fingerprint: Option<mypdf_milestone0::file_save::Fingerprint>,
    worker: Worker,
    visibility: memory::Visibility,
    bytes: Option<Arc<[u8]>>,
    pages: Vec<PageSize>,
    signed: bool,
    /// The signed file that edits are appended to, once editing is unlocked.
    signed_original: Option<Arc<[u8]>>,
    signatures: signatures::TabSignatures,
    unsaved_on_load: bool,
    remember_open: bool,
    session: Option<mypdf_milestone0::annotations::Session>,
    capabilities: Option<mypdf_milestone0::annotations::Capabilities>,
    editing_warning: Option<String>,
    xfa: Option<xfa::View>,
    selected_annotation: Option<String>,
    /// A multi-object selection on one page; empty unless at least two marks are chosen.
    group: Vec<String>,
    error: Option<String>,
    page: usize,
    page_input: String,
    /// Last page and scroll area that revealed it. Docking changes the area.
    thumbnail_page: Option<(usize, egui::Id)>,
    zoom: Zoom,
    /// Page chosen for an explicit width fit. Scrolling alone never changes scale.
    width_reference: Option<usize>,
    scale: f32,
    jump: Option<(usize, Option<f32>)>,
    document_view: Option<(Rect, egui::Vec2, f32)>,
    document_layout: Option<Arc<reading::Layout>>,
    document_layout_key: Option<reading::LayoutKey>,
    workspace_view: Option<reading::WorkspaceView>,
    last_pinch: Option<std::time::Instant>,
    page_layout: reading::PageLayout,
    view_preferences: mypdf_milestone0::home::ReadingState,
    restore_view: bool,
    /// Reapply the previous canvas anchor even if the layout is unchanged.
    restore_scroll: bool,
    reading_options: reading::ReadingOptions,
    grid_return: Option<Zoom>,
    turn_animation: Option<reading::book::Turn>,
    turn_prefetch: Option<reading::LayoutKey>,
    jump_left: Option<f32>,
    back: Vec<((usize, f32), f32)>,
    forward: Vec<((usize, f32), f32)>,
    text: Vec<Option<Arc<PageText>>>,
    search_worker: Option<viewer::SearchWorker>,
    search_at: Option<std::time::Instant>,
    searching: bool,
    jump_to_first_hit: bool,
    query: String,
    search_options: viewer::SearchOptions,
    hits: Vec<SearchHit>,
    hit_limit_reached: bool,
    hit: usize,
    indexed: usize,
    index_done: bool,
    search_limited: bool,
    search_dirty: bool,
    rasters: HashMap<RasterKey, Raster>,
    // Invalidate only when texture membership changes. Scrolling and tab
    // switches update usage timestamps but do not change the memory total.
    raster_bytes: Option<usize>,
    page_cache_changes: Vec<organize::PageCacheChange>,
    /// The previous version's page images, shown until the edited pages are drawn.
    stale: HashMap<usize, Raster>,
    /// The outline and links, read in the background.
    nav: Option<navigate::Nav>,
    /// A protected file waiting for its password.
    locked: Option<protect::Locked>,
    /// Original security handler or an explicitly chosen replacement.
    protection: Option<mypdf_milestone0::security::Protection>,
    /// The next document change only edits page content, so old images may stand in.
    keep_stale: bool,
    pending: HashSet<RasterKey>,
    frame_rasters: Vec<(RasterPriority, RasterKey)>,
    render_errors: HashMap<usize, String>,
}
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum RasterPriority {
    Visible,
    Thumbnail,
    Nearby,
}

// If the sharp page fits its share, render it once. Keep headroom for
// thumbnails, and avoid a large upload on every step through a short list.
// At higher zoom use the smaller preview pool until switching settles.
fn tab_preview_key(key: RasterKey, size: PageSize, tabs: usize) -> RasterKey {
    let tabs = tabs.max(1);
    let pixel_bytes = std::mem::size_of::<Color32>();
    let scale = key.factor();
    let pixels = (size.width * scale).ceil() * (size.height * scale).ceil();
    let share = (CACHE_BUDGET * 7 / 8 / tabs).min(8 * 1024 * 1024);
    if pixels <= (share / pixel_bytes) as f32 {
        return key;
    }
    let pixels = CACHE_BUDGET / 2 / tabs / pixel_bytes;
    let scale = (pixels as f32 / (size.width * size.height)).sqrt();
    RasterKey {
        scale: key.scale.min((scale * 100.).floor().max(1.) as u16),
        ..key
    }
}

impl Tab {
    fn name(&self) -> String {
        self.path
            .file_name()
            .unwrap_or(self.path.as_os_str())
            .to_string_lossy()
            .into_owned()
    }
    fn jump(&mut self, page: usize) {
        if !self.pages.is_empty() {
            if self.page != page.min(self.pages.len() - 1) {
                self.push_history();
            }
            self.page = page.min(self.pages.len() - 1);
            self.page_input = (self.page + 1).to_string();
            self.jump = Some((self.page, None));
        }
    }
    fn select_hit(&mut self, hit: usize) {
        if self.hits.is_empty() {
            return;
        }
        self.hit = hit % self.hits.len();
        let found = &self.hits[self.hit];
        self.jump_to_match(found.page, found.rects.first().map(|r| r[1]));
    }
    fn jump_to_match(&mut self, page: usize, y: Option<f32>) {
        self.push_history();
        self.page = page;
        self.page_input = (self.page + 1).to_string();
        self.jump = Some((self.page, y));
    }
    // The sidebar lays out before the document. Wait until both have
    // supplied their visible pages so thumbnails cannot fill the worker
    // queue before the page under the cursor gets a chance to render.
    fn want_raster(&mut self, key: RasterKey, priority: RasterPriority) {
        // Completed work wakes the UI. Avoid collecting and sorting a viewport
        // of requests that cannot be sent before that next repaint.
        if self.pending.len() < 2
            && !self.rasters.contains_key(&key)
            && !self.render_errors.contains_key(&key.page)
            && !self
                .pending
                .iter()
                .any(|p| p.page == key.page && p.thumbnail == key.thumbnail)
        {
            self.frame_rasters.push((priority, key));
        }
    }

    fn raster_storage(&mut self) -> usize {
        *self.raster_bytes.get_or_insert_with(|| {
            self.rasters
                .values()
                .chain(self.stale.values())
                .map(|r| r.bytes)
                .sum()
        })
    }

    // Keep one previous zoom for fast toggling. Intermediate pinch scales must
    // not evict other open pages from the shared budget. Thumbnails are separate.
    fn retire_old_scales(&mut self, incoming: RasterKey) {
        if incoming.thumbnail || self.rasters.len() < 2 {
            return;
        }
        let mut versions = self
            .rasters
            .iter()
            .filter(|(key, _)| !key.thumbnail && key.page == incoming.page && **key != incoming);
        let Some((first, a)) = versions.next() else {
            return;
        };
        let Some((second, b)) = versions.next() else {
            return;
        };
        // The map starts empty. Each arrival replaces at most one of two
        // entries. On ties keep the nearest fallback for the new scale.
        let rank = |key: &RasterKey, raster: &Raster| {
            (
                raster.used,
                std::cmp::Reverse(key.scale.abs_diff(incoming.scale)),
            )
        };
        let old = if rank(first, a) < rank(second, b) {
            *first
        } else {
            *second
        };
        self.rasters.remove(&old);
        self.raster_bytes = None;
    }

    fn submit_rasters(&mut self) {
        // Match the two result slots. Rebuild unsubmitted work from the
        // next viewport rather than rendering pages skipped on a fast scroll.
        let mut wanted = std::mem::take(&mut self.frame_rasters);
        wanted.sort_by_key(|&(priority, _)| priority);
        for &(priority, key) in &wanted {
            if self.pending.len() >= 2 {
                break;
            }
            // Never put a second full-size speculative page ahead of a new
            // viewport. A completed request already schedules a repaint.
            if (priority == RasterPriority::Nearby && !self.pending.is_empty())
                || (priority == RasterPriority::Thumbnail
                    && self.pending.iter().any(|p| p.thumbnail))
            {
                continue;
            }
            self.request(key);
        }
        wanted.clear();
        self.frame_rasters = wanted;
    }
    fn request(&mut self, key: RasterKey) {
        // While zooming, let one raster finish and request the latest
        // scale on the repaint it triggers. Thumbnails use a separate slot.
        if !self.rasters.contains_key(&key)
            && !self
                .pending
                .iter()
                .any(|p| p.page == key.page && p.thumbnail == key.thumbnail)
            && !self.render_errors.contains_key(&key.page)
            && self.worker.request(key)
        {
            self.pending.insert(key);
        }
    }
    fn search(&mut self, ctx: &egui::Context) {
        // The results channel holds one response. Ignore any response from a
        // query invalidated while the user was still typing.
        if let Some(worker) = &self.search_worker
            && let Ok((generation, hits)) = worker.results.try_recv()
            && generation == worker.generation()
        {
            self.hit_limit_reached = search_results::hit_limit_reached(&hits, |hit| hit.page);
            self.hits = hits;
            self.hit = self.hit.min(self.hits.len().saturating_sub(1));
            self.searching = false;
            if self.jump_to_first_hit && !self.hits.is_empty() {
                self.select_hit(0);
                self.jump_to_first_hit = false;
            }
        }
        if !self.search_dirty {
            return;
        }
        if self.query.trim().is_empty() {
            self.search_worker = None;
            self.search_at = None;
            self.hits.clear();
            self.search_dirty = false;
            self.searching = false;
            return;
        }
        let at = self.search_at.get_or_insert_with(std::time::Instant::now);
        if at.elapsed() < std::time::Duration::from_millis(150) {
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
            return;
        }
        // Most opened tabs are never searched. Start a thread only for a
        // nonempty query that has made it through the debounce interval.
        let worker = self.search_worker.get_or_insert_with(|| {
            let wake = ctx.clone();
            viewer::SearchWorker::new(move || wake.request_repaint())
        });
        if worker.request_with(self.text.clone(), self.query.clone(), self.search_options) {
            self.search_dirty = false;
            self.search_at = None;
            self.searching = true;
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        }
    }
}

/// "1 page", "12 pages".
fn pages_label(count: usize) -> String {
    format!("{count} page{}", if count == 1 { "" } else { "s" })
}

/// A small rounded status label tinted with `color`.
fn pill(ui: &mut egui::Ui, text: &str, color: Color32) -> egui::Response {
    egui::Frame::new()
        .fill(color.gamma_multiply(0.12))
        .corner_radius(9)
        .inner_margin(egui::Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.).color(color))
        })
        .inner
}

struct SaveFailure {
    message: String,
    /// An in-place rename reached disk but couldn't be confirmed. Retain
    /// the new conflict check only when the password policy is unchanged.
    replaced: Option<(u64, Option<mypdf_milestone0::file_save::Fingerprint>)>,
}

impl SaveFailure {
    fn describe(error: anyhow::Error) -> String {
        if error.is::<mypdf_milestone0::file_save::DirectorySyncFailed>() {
            format!("Save unconfirmed. {error:#}")
        } else {
            format!("Could not save: {error:#}. Existing files are preserved.")
        }
    }
}

pub struct Viewer {
    software_renderer: bool,
    productivity: productivity::State,
    workbench: workbench::State,
    home: home::Home,
    content: content::ContentState,
    organizer: organize::Organizer,
    editor: editing::EditorState,
    digital: digital::DigitalState,
    sign_tools: sign_tools::State,
    tabs: Vec<Tab>,
    active: usize,
    tab_revealed: Option<u64>,
    tab_strip_width: f32,
    tab_controls: tabs::State,
    status_context: Option<StatusContext>,
    status_seen: Option<(String, bool)>,
    next_id: u64,
    tick: u64,
    sidebar: bool,
    inspector: bool,
    accessible_text: bool,
    recovery: recovery::Recovery,
    search: bool,
    scoped_search: search_results::Search,
    /// The sidebar shows the document's outline.
    outline: bool,
    focus_search: bool,
    status: Option<(String, bool)>,
    saving_tab: Option<u64>,
    save_batch: Option<save::Batch>,
    #[cfg(target_os = "windows")]
    printing: print::State,
    updates: updates::State,
    #[cfg(target_os = "macos")]
    mac_touch: Option<mac_touch::TouchBridge>,
    #[cfg(target_os = "macos")]
    window_drag: Option<window_drag::MacDrag>,
    /// The file name the next Save suggests.
    save_intent: save::Intent,
    /// A web or mail link waiting for the user to agree to open it.
    link_confirm: Option<String>,
    protect: Option<protect::ProtectDraft>,
    unprotect: bool,
    shrink: Option<shrink::Dialog>,
    sharing: sharing::State,
    share_delivery: sharing::Delivery,
    watermark: Option<watermark::Draft>,
    nup: Option<nup::Draft>,
    ocr_confirm: bool,
    ocr_progress: Option<Arc<recognize::Progress>>,
    ocr_result: Option<recognize::Results>,
    document_properties: Option<properties::Draft>,
    health: Option<health::CheckWindow>,
    file_insert: insert_files::State,
    ocr_draft: Option<recognize::Draft>,
    ocr_error: Option<String>,
    save_events: mpsc::Receiver<Result<save::Completed, SaveFailure>>,
    save_tx: mpsc::Sender<Result<save::Completed, SaveFailure>>,
    close_intent: Option<Option<u64>>,
    close_after_save: Option<Option<u64>>,
    exit_approved: bool,
    _native_menu: Option<menu::NativeMenu>,
    menu_events: mpsc::Receiver<String>,
    shell_menu: shell_menu::State,
    signature_prompt: Option<signatures::Prompt>,
    signature_busy: bool,
    signature_tx: mpsc::Sender<signatures::SignatureJob>,
    signature_rx: mpsc::Receiver<signatures::SignatureJob>,
    header_footer: header_footer::HeaderFooterState,
    redaction: redaction::Redaction,
    forms: form_tools::FormState,
    table: table_tools::State,
    /// Compare Documents: choosing the versions, then the side-by-side view.
    compare_chooser: Option<comparison::Chooser>,
    comparison: Option<comparison::Comparison>,
    /// Zen mode: only the pages, full screen.
    zen: Option<zen::Zen>,
    details: details::DetailsState,
    reading_memory: reading::Memory,
    memory: memory::Activity,
    workspace: workspace::State,
    review: review::State,
    navigation_editor: Option<navigation_editor::Draft>,
    translation: translation::State,
}
impl Viewer {
    pub fn new(cc: &eframe::CreationContext<'_>, paths: Vec<PathBuf>) -> Self {
        #[cfg(target_os = "windows")]
        window_fit::configure(cc);
        // Scan installed fonts now rather than on the first page that needs one.
        std::thread::spawn(mypdf_milestone0::render_fonts::warm_up);
        editing::install_annotation_font(&cc.egui_ctx);
        ui::install_theme(&cc.egui_ctx);
        let (native_menu, menu_events) = menu::install(cc.egui_ctx.clone());
        let (save_tx, save_events) = mpsc::channel();
        let (signature_tx, signature_rx) = mpsc::channel();
        let mut app = Self {
            software_renderer: cfg!(windows)
                && cc.wgpu_render_state.as_ref().is_some_and(|gpu| {
                    !gpu.target_format.is_srgb()
                        && gpu.adapter.get_info().device_type == wgpu::DeviceType::Cpu
                }),
            #[cfg(target_os = "macos")]
            mac_touch: mac_touch::TouchBridge::install(&cc.egui_ctx, cc),
            #[cfg(target_os = "macos")]
            window_drag: window_drag::MacDrag::install(cc),
            productivity: productivity::State::default(),
            workbench: workbench::State::default(),
            home: home::Home::new(&cc.egui_ctx),
            content: content::ContentState::new(),
            organizer: organize::Organizer::new(),
            editor: editing::EditorState::new(),
            digital: digital::DigitalState::new(),
            sign_tools: sign_tools::State::default(),
            tabs: vec![],
            active: 0,
            tab_revealed: None,
            tab_strip_width: 0.,
            tab_controls: tabs::State::default(),
            status_context: None,
            status_seen: None,
            next_id: 0,
            tick: 0,
            sidebar: false,
            inspector: true,
            accessible_text: false,
            recovery: recovery::Recovery::new(&cc.egui_ctx),
            search: false,
            scoped_search: Default::default(),
            outline: false,
            save_intent: save::Intent::Automatic,
            link_confirm: None,
            protect: None,
            unprotect: false,
            shrink: None,
            sharing: sharing::State::default(),
            share_delivery: sharing::Delivery::default(),
            watermark: None,
            nup: None,
            ocr_confirm: false,
            ocr_progress: None,
            ocr_result: None,
            document_properties: None,
            health: None,
            file_insert: insert_files::State::default(),
            ocr_draft: None,
            ocr_error: None,
            focus_search: false,
            status: None,
            saving_tab: None,
            save_batch: None,
            #[cfg(target_os = "windows")]
            printing: print::State::new(cc),
            updates: updates::State::new(cc),
            save_events,
            save_tx,
            close_intent: None,
            close_after_save: None,
            exit_approved: false,
            _native_menu: native_menu,
            menu_events,
            shell_menu: shell_menu::State::new(),
            signature_prompt: None,
            signature_busy: false,
            signature_tx,
            signature_rx,
            header_footer: header_footer::HeaderFooterState::new(),
            redaction: redaction::Redaction::new(),
            forms: form_tools::FormState::new(),
            table: table_tools::State::new(),
            compare_chooser: None,
            comparison: None,
            zen: None,
            details: details::DetailsState::new(),
            reading_memory: Default::default(),
            memory: Default::default(),
            workspace: workspace::State::new(),
            review: review::State::default(),
            navigation_editor: None,
            translation: translation::State::new(),
        };
        app.home.pause_previews = app.workspace.interrupted;
        app.workspace.restore_panels(&cc.egui_ctx);
        app.restore_tab_groups();
        if paths.is_empty() {
            app.restore_workspace(&cc.egui_ctx);
        }
        for path in paths {
            app.open(path, &cc.egui_ctx);
        }
        app
    }
    fn open(&mut self, path: PathBuf, ctx: &egui::Context) {
        self.open_tab(path, None, ctx);
    }
    fn open_memory(&mut self, path: PathBuf, bytes: Vec<u8>, ctx: &egui::Context) {
        self.open_tab(path, Some(bytes), ctx);
    }
    fn open_tab(&mut self, path: PathBuf, memory: Option<Vec<u8>>, ctx: &egui::Context) {
        // A recovered or imported document has a suggested name, not a disk
        // identity. Never redirect its bytes or recovery state into another tab.
        let disk_path = memory.is_none().then(|| path.canonicalize().ok()).flatten();
        // Opening a virtual tab by its name is still allowed at the tab
        // limit. An actual file with that name must open independently.
        let virtual_name = disk_path.is_none();
        let path = disk_path.unwrap_or(path);
        if memory.is_none()
            && let Some(i) = self
                .tabs
                .iter()
                .position(|t| (t.has_destination || virtual_name) && t.path == path)
        {
            self.active = i;
            self.home.visible = false;
            if self.tabs[i].has_destination
                && self.tabs[i].bytes.is_some()
                && self.tabs[i].path.is_file()
            {
                self.home.remember(&self.tabs[i].path);
            }
            return;
        }
        if !self.workspace.can_open(self.tabs.len()) {
            self.status = Some((self.workspace.limit_message(), true));
            return;
        }
        let tab = self.load_tab(path, memory, ctx);
        self.tabs.push(tab);
        self.active = self.tabs.len() - 1;
        self.home.visible = false;
        self.status = None;
    }

    fn load_tab(&mut self, path: PathBuf, memory: Option<Vec<u8>>, ctx: &egui::Context) -> Tab {
        self.next_id += 1;
        let wake = ctx.clone();
        // A new, imported or recovered tab already has bytes. Its display name
        // must not start a second worker reading a possibly unrelated disk file.
        let source: Option<Arc<[u8]>> = memory.map(Into::into);
        let from_disk = source.is_none();
        let worker = match &source {
            Some(bytes) => Worker::from_bytes(bytes.clone(), move || wake.request_repaint()),
            None => Worker::open(path.clone(), move || wake.request_repaint()),
        };
        let saved_view = if from_disk {
            self.reading_memory
                .pending
                .get(&path)
                .map(|s| s.for_reopen())
                .or_else(|| self.home.reading(&path))
        } else {
            None
        };
        let restore_view = saved_view.is_some();
        let view_preferences = saved_view.unwrap_or_default();
        Tab {
            last_used: workspace::timestamp(),
            document_group: self.tab_controls.current_group,
            placement_guides: None,
            id: self.next_id,
            has_destination: from_disk,
            disk_fingerprint: None,
            path,
            worker,
            visibility: Default::default(),
            bytes: source,
            pages: vec![],
            signed: false,
            signed_original: None,
            signatures: Default::default(),
            unsaved_on_load: !from_disk,
            remember_open: from_disk,
            session: None,
            capabilities: None,
            editing_warning: None,
            xfa: None,
            selected_annotation: None,
            group: vec![],
            error: None,
            page: 0,
            page_input: "1".into(),
            thumbnail_page: None,
            document_view: None,
            document_layout: None,
            document_layout_key: None,
            workspace_view: None,
            last_pinch: None,
            page_layout: reading::PageLayout::from_code(view_preferences.layout),
            reading_options: view_preferences.options,
            grid_return: None,
            turn_animation: None,
            turn_prefetch: None,
            jump_left: None,
            restore_view,
            restore_scroll: false,
            view_preferences,
            back: vec![],
            forward: vec![],
            zoom: Zoom::Width,
            width_reference: None,
            scale: 1.0,
            jump: Some((0, None)),
            text: vec![],
            search_worker: None,
            search_at: None,
            searching: false,
            jump_to_first_hit: false,
            query: String::new(),
            search_options: Default::default(),
            hits: vec![],
            hit_limit_reached: false,
            hit: 0,
            indexed: 0,
            index_done: false,
            search_limited: false,
            search_dirty: false,
            rasters: HashMap::new(),
            raster_bytes: None,
            page_cache_changes: vec![],
            stale: HashMap::new(),
            nav: None,
            locked: None,
            protection: None,
            keep_stale: false,
            pending: HashSet::new(),
            frame_rasters: Vec::new(),
            render_errors: HashMap::new(),
        }
    }
    fn native_pick(&self, dialog: rfd::FileDialog) -> Option<PathBuf> {
        menu::with_file_dialog(self._native_menu.as_ref(), || dialog.pick_file())
    }
    fn native_picks(&self, dialog: rfd::FileDialog) -> Option<Vec<PathBuf>> {
        menu::with_file_dialog(self._native_menu.as_ref(), || dialog.pick_files())
    }
    fn native_save(&self, dialog: rfd::FileDialog) -> Option<PathBuf> {
        menu::with_file_dialog(self._native_menu.as_ref(), || dialog.save_file())
    }
    fn text_command(ctx: &egui::Context, key: egui::Key, shift: bool) {
        let modifiers = egui::Modifiers {
            shift,
            ..egui::Modifiers::COMMAND
        };
        ctx.input_mut(|i| {
            i.events.push(egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            })
        });
    }
    fn open_dialog(&mut self, ctx: &egui::Context) {
        if let Some(paths) = self.native_picks(
            rfd::FileDialog::new()
                .set_title("Open PDF")
                .add_filter("PDF documents", &["pdf"]),
        ) {
            for path in paths {
                self.open(path, ctx);
            }
        }
    }
    fn save_dialog(&mut self, ctx: &egui::Context) {
        self.save_with_policy(ctx, None);
    }

    fn save_with_policy(
        &mut self,
        ctx: &egui::Context,
        change: Option<(String, Option<mypdf_milestone0::security::Protection>)>,
    ) {
        if self.table_save(ctx) {
            return;
        }
        if let Some(id) = self.tabs.get(self.active).map(|t| t.id)
            && self.pending_form_edits(id)
        {
            self.focus_pending_form_edits(id);
            self.status = Some((
                "Apply or discard the pending form changes before saving.".into(),
                false,
            ));
            return;
        }
        if let Some(id) = self
            .content
            .pending_text()
            .filter(|id| self.tabs.get(self.active).is_some_and(|t| t.id == *id))
            && !self.content.busy
        {
            self.content.after_text = Some(content::AfterText::Save(id, self.save_intent));
            self.content.new_commit = true;
            self.finish_new_text(ctx);
            return;
        }
        if self.unfinished_edit(self.tabs.get(self.active).map(|t| t.id)) {
            return;
        }
        if self.content.busy || self.organizer.busy {
            self.status = Some((
                "Wait for the current operation before saving.".into(),
                false,
            ));
            return;
        }
        if !self.apply_pending_annotation() {
            return;
        }
        if self.saving_tab.is_some() {
            return;
        }
        self.write_document(self.active, ctx, change);
    }

    // Use the same conflict checks, signature handling and verified write for
    // both single saves and batches. Saving a background PDF never activates it.
    fn write_document(
        &mut self,
        index: usize,
        ctx: &egui::Context,
        change: Option<(String, Option<mypdf_milestone0::security::Protection>)>,
    ) {
        let Some(tab) = self.tabs.get(index) else {
            return;
        };
        let Some(bytes) = tab
            .session
            .as_ref()
            .map(|s| s.source.clone())
            .or_else(|| tab.bytes.clone())
        else {
            return;
        };
        let tab_id = tab.id;
        let revision = tab.session.as_ref().map_or(0, |s| s.revision());
        let annotations = tab
            .session
            .as_ref()
            .map(|s| s.annotations.clone())
            .unwrap_or_default();
        let signed_original = tab.signed_original.clone();
        let changing_protection = change.is_some();
        let (name, protection) = match change {
            Some((name, new_policy)) => (Some(name), new_policy),
            None => (None, tab.protection.clone()),
        };
        let current_path = tab.path.clone();
        let has_destination = tab.has_destination;
        let baseline = tab.disk_fingerprint;
        let direct = self.save_intent.destination(tab);
        // A missing open-time baseline must never turn an ordinary Save
        // into implicit approval to overwrite whatever is on disk now.
        if direct.is_some() && name.is_none() && baseline.is_none() {
            self.status = Some((
                "Cannot verify the original PDF. Use Save As to save a copy.".into(),
                true,
            ));
            self.close_after_save = None;
            return;
        }
        let destination = if let Some(path) = direct.filter(|_| name.is_none()) {
            path
        } else {
            let dialog = rfd::FileDialog::new()
                .set_title("Save As")
                .add_filter("PDF document", &["pdf"])
                .set_file_name(name.unwrap_or_else(|| tab.name()))
                .set_directory(tab.path.parent().unwrap_or(std::path::Path::new(".")));
            let Some(path) = self.native_save(dialog) else {
                self.close_after_save = None;
                self.status = Some(("Save cancelled. Your changes are still open.".into(), false));
                self.save_intent = save::Intent::Automatic;
                return;
            };
            path
        };
        self.save_intent = save::Intent::Automatic;
        if !has_destination || destination != current_path {
            let resolved = destination
                .canonicalize()
                .unwrap_or_else(|_| destination.clone());
            if self
                .tabs
                .iter()
                .any(|other| other.id != tab_id && other.has_destination && other.path == resolved)
            {
                self.close_after_save = None;
                self.status = Some((
                    "That file is already open in another tab. Choose a different name.".into(),
                    true,
                ));
                return;
            }
        }
        self.saving_tab = Some(tab_id);
        self.status = Some((
            format!(
                "Saving {}…",
                destination
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
            ),
            false,
        ));
        let tx = self.save_tx.clone();
        let wake = ctx.clone();
        std::thread::spawn(move || {
            use mypdf_milestone0::file_save;
            let mut replaced = None;
            let result =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> anyhow::Result<_> {
                    // Save As can target another file which the native picker has
                    // confirmed for replacement. Snapshot it before export.
                    let in_place = baseline.is_some()
                        && (destination == current_path
                            || destination
                                .canonicalize()
                                .is_ok_and(|path| path == current_path));
                    let expected = if in_place {
                        baseline
                    } else {
                        file_save::existing(&destination)?
                    };
                    let bytes = if revision == 0 {
                        std::borrow::Cow::Borrowed(bytes.as_ref())
                    } else {
                        std::borrow::Cow::Owned(mypdf_milestone0::annotations::export(
                            &bytes,
                            &annotations,
                        )?)
                    };
                    // Signed bytes stay untouched: edits are appended as a new revision.
                    let bytes = match signed_original {
                        Some(original) => std::borrow::Cow::Owned(
                            mypdf_milestone0::signature_edit::incremental_update(
                                &original, &bytes,
                            )?,
                        ),
                        None => bytes,
                    };
                    // Saving a protected document keeps its password.
                    let bytes = match &protection {
                        Some(policy) => std::borrow::Cow::Owned(policy.save(&bytes)?),
                        None => bytes,
                    };
                    let fingerprint = file_save::write(&destination, &bytes, expected)
                        .inspect_err(|error| {
                            if in_place && error.is::<file_save::DirectorySyncFailed>() {
                                let retry =
                                    (!changing_protection).then(|| file_save::fingerprint(&bytes));
                                replaced = Some((tab_id, retry));
                            }
                        })?;
                    Ok(save::Completed {
                        protection,
                        path: destination,
                        id: tab_id,
                        revision,
                        fingerprint,
                    })
                }))
                .map_err(|_| {
                    "Could not finish saving this PDF. Your edits are still open.".to_owned()
                })
                .and_then(|result| result.map_err(SaveFailure::describe))
                .map_err(|message| SaveFailure { message, replaced });
            let _ = tx.send(result);
            wake.request_repaint();
        });
    }
    fn close(&mut self, index: usize) {
        let remember = self
            .tabs
            .get(index)
            .is_some_and(|t| t.has_destination && t.path.is_absolute() && t.path.is_file());
        self.remove_tab(index, remember);
    }
    fn remove_tab(&mut self, index: usize, remember: bool) {
        if index < self.tabs.len() {
            let t = &self.tabs[index];
            if remember {
                self.workspace.closed.push(workspace::SavedTab {
                    last_used: workspace::timestamp(),
                    document_group: t.document_group,
                    path: t.path.clone(),
                    view: t.view_preferences.clone(),
                });
                if self.workspace.closed.len() > workspace::MAX_TAB_LIMIT {
                    self.workspace.closed.remove(0);
                }
            }
            self.recovery.clear(self.tabs[index].id);
            self.clear_form_drafts(self.tabs[index].id);
            self.content.release_tab(self.tabs[index].id);
            let closed_group = self.tabs[index].document_group;
            let was_active = self.active == index;
            self.tabs.remove(index);
            if self.active > index {
                self.active -= 1;
            }
            self.active = self.active.min(self.tabs.len().saturating_sub(1));
            if was_active {
                self.home.visible = true;
                self.switch_group(closed_group);
            }
            if self.tabs.is_empty() {
                self.home.visible = true;
            }
        }
    }
    fn action(&mut self, action: &str, ctx: &egui::Context) {
        if self.save_batch.is_some() {
            return;
        }
        #[cfg(target_os = "windows")]
        if self.printing.previewing() {
            return;
        }
        let blocked_in_comparison =
            self.comparison.is_some() && !comparison::allows_command(action);
        if blocked_in_comparison && !ctx.wants_keyboard_input() {
            self.status = Some((
                "Choose Done to leave comparison before using this command.".into(),
                true,
            ));
            return;
        }
        if blocked_in_comparison
            || self.content.context.bookmark.is_some()
            || self.workflow_owns_input()
                && !matches!(
                    action,
                    "workflow_settings"
                        | "templates"
                        | "batch"
                        | "sharing_copy"
                        | "video_tutorials"
                )
        {
            match action {
                "copy" => ctx.send_viewport_cmd(egui::ViewportCommand::RequestCopy),
                "cut" => ctx.send_viewport_cmd(egui::ViewportCommand::RequestCut),
                "paste" => ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste),
                "select_all" => Self::text_command(ctx, egui::Key::A, false),
                "edit_undo" | "edit_redo" if ctx.wants_keyboard_input() => {
                    Self::text_command(ctx, egui::Key::Z, action == "edit_redo")
                }
                _ => {}
            }
            return;
        }
        if self.update_action(action, ctx) {
            return;
        }
        if self.productivity_action(action, ctx) {
            return;
        }
        if self.thumbnail_command(action, ctx) {
            return;
        }
        if action == "settings" {
            self.digital.open_settings(false);
            return;
        }
        if action == "paste" && self.editor.signature_open {
            let clip = clipboard::read();
            if matches!(clip, clipboard::Clip::Image(..)) || !ctx.wants_keyboard_input() {
                self.import_signature_clipboard(clip);
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            }
            return;
        }
        if action == "paste"
            && self
                .tabs
                .get(self.active)
                .is_some_and(|t| self.table.has_editor(t.id))
            && !self.table.chooser
            && !self.digital.open
            && !self.workbench_owns_shortcuts()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            return;
        }
        if action == "paste" && self.live_text_has_focus(ctx) {
            if let clip @ clipboard::Clip::Image(..) = clipboard::read() {
                self.paste_image_over_text(ctx, clip);
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            }
            return;
        }
        if ctx.wants_keyboard_input() {
            match action {
                "copy" => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::RequestCopy);
                    return;
                }
                "cut" => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::RequestCut);
                    return;
                }
                "paste" => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
                    return;
                }
                "select_all" => {
                    Self::text_command(ctx, egui::Key::A, false);
                    return;
                }
                _ => {}
            }
        }
        if self.context_native_action(action, ctx) {
            return;
        }
        if self.workbench_action(action, ctx) {
            return;
        }
        if self.home.visible
            && matches!(
                action,
                "save"
                    | "save_as"
                    | "print"
                    | "protect"
                    | "unprotect"
                    | "shrink"
                    | "ocr"
                    | "watermark"
                    | "close"
                    | "undo"
                    | "redo"
                    | "zoom_in"
                    | "zoom_out"
                    | "actual"
                    | "fit_width"
                    | "fit_page"
                    | "edit_text"
                    | "edit_images"
                    | "hf_page_numbers"
                    | "hf_bates"
                    | "hf_text"
                    | "hf_remove_numbers"
                    | "hf_remove_all"
                    | "redact"
                    | "flatten"
            )
        {
            return;
        }
        match action {
            "window_minimize" => ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)),
            "window_maximize" => ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(
                !ctx.input(|i| i.viewport().maximized.unwrap_or(false)),
            )),
            "annotate_highlight" | "annotate_underline" | "annotate_squiggly"
            | "annotate_strikeout" | "annotate_note" | "annotate_text" | "annotate_pen"
            | "annotate_callout" | "annotate_rectangle" | "annotate_ellipse" | "annotate_arrow" => {
                if !self.home.visible && self.apply_pending_annotation() {
                    self.editor.mode = editing::Mode::Annotate;
                    self.editor.select_tool(match action {
                        "annotate_highlight" => editing::Tool::Highlight,
                        "annotate_underline" => editing::Tool::Underline,
                        "annotate_squiggly" => editing::Tool::Squiggly,
                        "annotate_strikeout" => editing::Tool::Strikeout,
                        "annotate_note" => editing::Tool::Note,
                        "annotate_callout" => editing::Tool::Callout,
                        "annotate_text" => editing::Tool::Text,
                        "annotate_pen" => editing::Tool::Pen,
                        "annotate_rectangle" => editing::Tool::Rectangle,
                        "annotate_ellipse" => editing::Tool::Ellipse,
                        _ => editing::Tool::Arrow,
                    });
                    if let Some(tab) = self.tabs.get_mut(self.active) {
                        tab.signatures.panel = false;
                    }
                }
            }
            "translation" => self.open_translation_panel(),
            "translate_selection" => self.translate_selection(ctx),
            "translate_page" => self.translate_page(ctx),
            "translation_languages" => self.translation_languages(ctx),
            "home" => self.show_home(),
            "new" => self.new_blank(ctx),
            "open" => self.open_dialog(ctx),
            "save_all" => self.begin_save_batch(save::Purpose::All, ctx),
            "save" | "save_as" => {
                if self.content.busy || self.organizer.busy {
                    self.status = Some((
                        "Wait for the current operation before saving.".into(),
                        false,
                    ));
                } else if self.saving_tab.is_none() {
                    self.save_intent = match action {
                        "save_as" => save::Intent::As,
                        _ => save::Intent::Automatic,
                    };
                    self.save_dialog(ctx);
                }
            }
            "nup" => self.open_nup(),
            "close" => self.request_close(self.tabs.get(self.active).map(|t| t.id), ctx),
            "quit" => self.request_close(None, ctx),
            "identities" => {
                self.digital.open = true;
                self.digital.panel = digital::Panel::Identities;
            }
            "sign_manage" if !self.digital.busy => {
                if self.editor.mode == editing::Mode::Sign || self.editor.signature_open {
                    self.cancel_signing_tool();
                }
                self.digital.open_settings(true);
            }
            "sign_ink" | "sign_digital" | "sign_quick" => self.signing_ribbon_action(action),
            "request_signature" => self.request_signature_field(ctx),
            "quick_sign" => self.quick_sign(),
            "edit_table" => {
                self.automatic_edit(ctx);
                self.table.chooser = true;
            }
            "edit_text" | "edit_images" => {
                self.automatic_edit(ctx);
            }
            "hf_page_numbers" => {
                self.open_header_footer(mypdf_milestone0::header_footer::Kind::PageNumber)
            }
            "hf_bates" => self.open_header_footer(mypdf_milestone0::header_footer::Kind::Bates),
            "hf_text" => self.open_header_footer(mypdf_milestone0::header_footer::Kind::Text),
            "hf_remove_numbers" => self.request_remove_page_numbers(),
            "redact" => self.start_redaction(),
            "flatten" => self.request_flatten(),
            "print" => self.print_document(ctx),
            "compare" => self.request_compare(),
            "compare_saved" => self.compare_last_saved(ctx),
            "zen" => self.toggle_zen(ctx),
            "form_fill_details" => {
                self.inspector = true;
                self.fill_with_details();
            }
            "my_details" => self.edit_details(false),
            "protect" => self.request_protect(),
            "unprotect" => self.request_unprotect(),
            "shrink" => self.request_shrink(),
            "ocr" => self.request_ocr(),
            "watermark" => {
                self.editor.mode = editing::Mode::Edit;
                self.open_watermark();
            }
            "form_detect" | "form_clear" | "form_tab_rows" | "form_tab_columns"
            | "form_flatten" | "form_import" | "form_export" => {
                self.inspector = true;
                self.form_command(action, ctx);
            }
            "hf_remove_all" => {
                self.remove_header_footer(ctx, mypdf_milestone0::header_footer::Kind::ALL.to_vec())
            }
            #[cfg(any(not(target_os = "macos"), test))]
            "toggle_menu_bar" => {
                if let Err(e) = theme::set_menu_bar(!theme::menu_bar()) {
                    self.status = Some((format!("Could not save the menu bar setting: {e}"), true));
                }
                ctx.request_repaint();
            }
            "appearance" => {
                self.digital.open = true;
                self.digital.panel = digital::Panel::Signatures;
            }
            "sign" => {
                self.digital.open = true;
                self.digital.panel = digital::Panel::Sign;
                self.digital.use_document(self.tabs.get(self.active));
            }
            "validate" => {
                self.digital.open = true;
                self.digital.panel = digital::Panel::Validate;
            }
            "copy" if self.pages_clipboard_keys(ctx) => self.copy_pages(ctx),
            "copy" if self.page_text_selection(ctx).is_some() => self.copy_page_text(ctx),
            "copy" | "cut" if self.marks_keys(ctx) && self.copy_marks(ctx, action == "cut") => {}
            "paste" if self.paste_keys(ctx) => self.paste(ctx),
            "add_image" => {
                self.editor.mode = editing::Mode::Edit;
                self.add_image_file(ctx);
            }
            "select_all"
                if self.editor.mode == editing::Mode::Read
                    && !ctx.wants_keyboard_input()
                    && !self.editor.text_editing =>
            {
                self.editor.text_selection = self
                    .tabs
                    .get(self.active)
                    .and_then(|t| text_selection::TextSelection::all(t, t.page));
            }
            "paste" if self.pages_clipboard_keys(ctx) => self.paste_pages(ctx),
            "cut" => ctx.send_viewport_cmd(egui::ViewportCommand::RequestCut),
            "copy" => ctx.send_viewport_cmd(egui::ViewportCommand::RequestCopy),
            "paste" => ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste),
            "select_all" => Self::text_command(ctx, egui::Key::A, false),
            "edit_undo" | "edit_redo" => {
                if self
                    .tabs
                    .get(self.active)
                    .is_some_and(|tab| self.content.placement_undo_owns_input(ctx, tab.id))
                {
                    self.editor_undo(action == "edit_redo");
                } else if ctx.wants_keyboard_input() {
                    Self::text_command(ctx, egui::Key::Z, action == "edit_redo");
                } else if !self.home.visible {
                    self.editor_undo(action == "edit_redo");
                }
            }
            "undo" => self.editor_undo(false),
            "redo" => self.editor_undo(true),
            "find" if self.home.visible => self.home.focus_search = true,
            "find" => {
                self.editor.annotation_sidebar = false;
                self.search = true;
                self.sidebar = true;
                self.focus_search = true;
            }
            "sidebar" => self.sidebar = !self.sidebar,
            "inspector" => self.inspector = !self.inspector,
            "recovery" => self.recovery.show_all(),
            "page_text" => self.accessible_text = !self.accessible_text,
            "zoom_in" | "zoom_out" | "actual" | "fit_width" | "fit_page" => {
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    let zoom = match action {
                        "actual" => Zoom::Scale(1.0),
                        "fit_width" => Zoom::Width,
                        "fit_page" => Zoom::Page,
                        "zoom_in" => Zoom::Scale((tab.scale * 1.2).min(6.0)),
                        _ => Zoom::Scale((tab.scale / 1.2).max(0.1)),
                    };
                    tab.choose_zoom(zoom);
                }
            }
            _ => {}
        }
    }
    fn events(&mut self, ctx: &egui::Context) {
        #[cfg(target_os = "windows")]
        if let Some(status) = self.printing.poll() {
            self.status = Some(status);
        }
        let mut opened = Vec::new();
        let snapshot = self
            .comparison
            .as_mut()
            .and_then(|c| c.saved.as_deref_mut());
        for tab in self.tabs.iter_mut().chain(snapshot) {
            for _ in 0..16 {
                let Ok(event) = tab.worker.events.try_recv() else {
                    break;
                };
                match event {
                    Event::Loaded {
                        bytes,
                        pages,
                        signed,
                        annotations,
                        capabilities,
                        editing_warning,
                        xfa,
                        recovered,
                    } => {
                        if recovered {
                            tab.has_destination = false;
                            tab.disk_fingerprint = None;
                            self.status = Some((
                                "Recovered a damaged PDF • Save As to keep a repaired copy".into(),
                                false,
                            ));
                        }
                        if tab.has_destination && tab.disk_fingerprint.is_none() {
                            tab.disk_fingerprint = tab.worker.disk_fingerprint();
                        }
                        if std::mem::take(&mut tab.remember_open) && !tab.unsaved_on_load {
                            opened.push(tab.path.clone());
                        }
                        let continuing_view =
                            tab.document_layout.is_some() && tab.pages.len() == pages.len();
                        if tab.pages != pages {
                            tab.document_layout_key = None;
                            tab.workspace_view = None;
                        }
                        tab.visibility = Default::default();
                        tab.text.resize_with(pages.len(), || None);
                        tab.pages = pages;
                        if tab.session.is_none() && !capabilities.encrypted {
                            tab.session = Some(mypdf_milestone0::annotations::Session::new(
                                bytes.clone(),
                                annotations,
                                capabilities.rewritable() && editing_warning.is_none(),
                            ));
                        }
                        if tab.unsaved_on_load {
                            if let Some(s) = &mut tab.session {
                                s.mark_unsaved();
                            }
                            tab.unsaved_on_load = false;
                        }
                        if std::mem::take(&mut tab.restore_view) {
                            let v = &tab.view_preferences;
                            let zoom = v
                                .scale
                                .filter(|v| v.is_finite())
                                .map(|v| Zoom::Scale(v.clamp(0.1, 6.)))
                                .unwrap_or(if v.fit_page { Zoom::Page } else { Zoom::Width });
                            tab.page = v.page.min(tab.pages.len().saturating_sub(1));
                            tab.page_input = (tab.page + 1).to_string();
                            tab.jump = Some((
                                tab.page,
                                Some(v.top.max(0.).min(tab.pages[tab.page].height)),
                            ));
                            tab.jump_left = Some(v.left);
                            tab.set_zoom(zoom);
                        } else if !continuing_view {
                            tab.jump(tab.page.min(tab.pages.len().saturating_sub(1)));
                        }
                        tab.bytes = Some(bytes);
                        if let Some(session) = &mut tab.session {
                            session.editable =
                                capabilities.rewritable() && editing_warning.is_none();
                        }
                        tab.xfa = xfa.map(xfa::View::new);
                        tab.capabilities = Some(capabilities);
                        tab.editing_warning = editing_warning;
                        tab.signed = signed;
                        if self.recovery.restoring(tab.id)
                            && !tab
                                .session
                                .as_ref()
                                .is_some_and(|s| s.editable && s.dirty())
                        {
                            self.recovery
                                .failed(tab.id, "The copy could not be opened for editing.");
                        } else if self.recovery.loaded(tab.id) {
                            self.status =
                                Some(("Recovered your changes • Save when ready".into(), false));
                        }
                    }
                    Event::Indexed { page, text } => {
                        tab.text[page] = Some(Arc::new(text));
                        tab.indexed += 1;
                        tab.search_dirty = true;
                    }
                    Event::IndexedBatch { first, pages } => {
                        tab.indexed += pages.len();
                        for (page, text) in (first..).zip(pages) {
                            tab.text[page] = Some(Arc::new(text));
                        }
                        tab.search_dirty = true;
                    }
                    Event::IndexFinished { limited } => {
                        tab.index_done = true;
                        tab.search_limited = limited;
                    }
                    Event::Raster { key, image } => {
                        tab.raster_bytes = None;
                        tab.pending.remove(&key);
                        if !key.thumbnail {
                            tab.retire_old_scales(key);
                            tab.stale.remove(&key.page);
                        }
                        let bytes = image.pixels.len() * std::mem::size_of::<Color32>();
                        let texture = ctx.load_texture(
                            format!("{}-{}-{}-{}", tab.id, key.page, key.scale, key.thumbnail),
                            image,
                            egui::TextureOptions::LINEAR,
                        );
                        tab.rasters.insert(
                            key,
                            Raster {
                                texture,
                                bytes,
                                used: self.tick,
                            },
                        );
                        if !key.thumbnail {
                            // Large texture uploads can stall presentation. Spread
                            // each tab's queued full-page uploads over frames.
                            ctx.request_repaint();
                            break;
                        }
                    }
                    Event::RasterFailed { key, error } => {
                        tab.pending.remove(&key);
                        tab.render_errors.insert(key.page, error);
                    }
                    Event::PasswordNeeded(encrypted) => {
                        if tab.has_destination && tab.disk_fingerprint.is_none() {
                            tab.disk_fingerprint = tab.worker.disk_fingerprint();
                        }
                        tab.locked = Some(protect::Locked::new(encrypted));
                    }
                    Event::Failed(error) => {
                        tab.pending.clear();
                        self.recovery.failed(tab.id, &error);
                        tab.error = Some(error);
                    }
                }
            }
            tab.search(ctx);
            // A password prompt has no indexing worker to poll. Unlocking
            // sends its own repaint, even if the prompt is on a hidden tab.
            if tab.error.is_none()
                && tab.locked.is_none()
                && (!tab.pending.is_empty() || tab.bytes.is_none() || !tab.index_done)
            {
                ctx.request_repaint_after(std::time::Duration::from_millis(80));
            }
        }
        self.home.remember_loaded(&opened);
        let saved: Vec<_> = self.save_events.try_iter().collect();
        for saved in saved {
            self.saving_tab = None;
            self.status = Some(match saved {
                Ok(saved) => {
                    let path = saved.path.clone();
                    let preserves_signed_revisions = self
                        .tabs
                        .iter()
                        .any(|tab| tab.id == saved.id && tab.signed_original.is_some());
                    self.finish_save(saved);
                    if let Some(intent) = self.close_after_save.take() {
                        self.request_close(intent, ctx);
                    }
                    (
                        format!(
                            "Saved {}{}",
                            path.display(),
                            if preserves_signed_revisions {
                                " • earlier signed revisions preserved"
                            } else {
                                ""
                            }
                        ),
                        false,
                    )
                }
                Err(e) => {
                    self.close_after_save = None;
                    self.save_batch = None;
                    if let Some((id, baseline)) = e.replaced
                        && let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id)
                    {
                        // Undoing to the old baseline no longer matches disk.
                        // Keep recovery. A password change needs Save As again.
                        tab.disk_fingerprint = baseline;
                        if let Some(session) = &mut tab.session {
                            session.mark_unsaved();
                        }
                    }
                    (e.message, true)
                }
            });
            // The batch dialog processes this frame's Cancel, X and Escape
            // before continuing a successful write or discarding any edits.
        }
        let actions: Vec<_> = self.menu_events.try_iter().collect();
        for action in actions {
            self.action(&action, ctx);
        }
        let dropped = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect::<Vec<_>>()
        });
        if !dropped.is_empty() && self.comparison.is_none() {
            self.prepare_file_insert(dropped, None, ctx);
        }
    }
    /// In Pages, Copy and Paste act on whole pages unless a text field has focus.
    fn pages_clipboard_keys(&self, ctx: &egui::Context) -> bool {
        !self.home.visible
            && self.editor.mode == editing::Mode::Pages
            && !ctx.wants_keyboard_input()
            && !self.editor.text_editing
    }
    fn shortcuts(&mut self, ctx: &egui::Context) {
        #[cfg(target_os = "windows")]
        if self.printing.previewing() {
            return;
        }
        if self.updates.is_open()
            || ctx.memory(|m| m.top_modal_layer().is_some())
            || self.workflow_owns_input()
            || self.content.context.bookmark.is_some()
        {
            return;
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Comma)) {
            self.action("settings", ctx);
            return;
        }
        if self.comparison.is_some() {
            self.navigation_shortcuts(ctx);
            return;
        }
        if self.editor.signature_open {
            if content::context::paste_requested(ctx) {
                let clip = clipboard::read();
                if matches!(clip, clipboard::Clip::Image(..))
                    || self.signature_image_paste_active(ctx)
                {
                    content::context::consume_action(ctx, "paste");
                    self.import_signature_clipboard(clip);
                }
            }
            return;
        }
        if self.live_text_has_focus(ctx)
            && content::context::paste_requested(ctx)
            && let clip @ clipboard::Clip::Image(..) = clipboard::read()
        {
            content::context::consume_action(ctx, "paste");
            self.paste_image_over_text(ctx, clip);
            return;
        }
        if self.thumbnail_shortcuts(ctx) {
            return;
        }
        self.table_keys(ctx);
        self.selection_keys(ctx);
        if self.context_shortcuts(ctx) {
            return;
        }
        if self.workbench_keys(ctx) {
            return;
        }
        if self.pages_clipboard_keys(ctx) {
            let (copy, paste) = ctx.input_mut(|i| {
                let copy = i.events.iter().any(|e| matches!(e, egui::Event::Copy));
                let paste = i.events.iter().any(|e| matches!(e, egui::Event::Paste(_)));
                i.events
                    .retain(|e| !matches!(e, egui::Event::Copy | egui::Event::Paste(_)));
                (copy, paste)
            });
            if copy {
                self.copy_pages(ctx);
            }
            if paste {
                self.paste_pages(ctx);
            }
        } else if self.page_text_selection(ctx).is_some()
            && ctx.input_mut(|i| {
                let copy = i.events.iter().any(|e| matches!(e, egui::Event::Copy));
                i.events.retain(|e| !matches!(e, egui::Event::Copy));
                copy
            })
        {
            self.copy_page_text(ctx);
        } else if self.marks_keys(ctx) || self.paste_keys(ctx) {
            // Image-only clipboards may emit Command/Ctrl-V without a Paste
            // event (the window backend can only provide pasted text).
            let paste = self.paste_keys(ctx) && content::context::consume_action(ctx, "paste");
            let (copy, cut) = ctx.input(|i| {
                (
                    i.events.iter().any(|e| matches!(e, egui::Event::Copy)),
                    i.events.iter().any(|e| matches!(e, egui::Event::Cut)),
                )
            });
            if (copy || cut) && self.marks_keys(ctx) {
                self.copy_marks(ctx, cut);
            }
            if paste && self.paste_keys(ctx) {
                self.paste(ctx);
            }
        }
        if !self.home.visible
            && !self.digital.open
            && !self.editor.signature_open
            && !self.editor.library_open
            && self
                .tabs
                .get(self.active)
                .is_some_and(|tab| self.content.placement_undo_owns_input(ctx, tab.id))
        {
            if ctx.input_mut(|i| {
                i.consume_key(
                    egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                    egui::Key::Z,
                )
            }) {
                self.editor_undo(true);
            } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z)) {
                self.editor_undo(false);
            }
        }
        if !self.home.visible
            && !ctx.wants_keyboard_input()
            && !self.editor.text_editing
            && !self.digital.open
            && !self.editor.signature_open
            && !self.editor.library_open
        {
            if ctx.input_mut(|i| {
                i.consume_key(
                    egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                    egui::Key::Z,
                )
            }) {
                self.editor_undo(true);
            } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z)) {
                self.editor_undo(false);
            }
        }
        // Before ⌘F, which would also match ⇧⌘F.
        if ctx.input_mut(|i| {
            i.consume_key(
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                egui::Key::F,
            )
        }) {
            self.toggle_zen(ctx);
        }
        self.navigation_shortcuts(ctx);
    }
    fn navigation_shortcuts(&mut self, ctx: &egui::Context) {
        // macOS menu accelerators own these shortcuts to prevent duplicate dialogs.
        if !cfg!(target_os = "macos") || self._native_menu.is_none() {
            if ctx.input_mut(|i| {
                i.consume_key(
                    egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                    egui::Key::S,
                )
            }) {
                self.action("save_as", ctx);
            }
            for (key, action) in [
                (egui::Key::N, "new"),
                (egui::Key::O, "open"),
                (egui::Key::S, "save"),
                (egui::Key::P, "print"),
                (egui::Key::W, "close"),
                (egui::Key::F, "find"),
                (egui::Key::Equals, "zoom_in"),
                (egui::Key::Minus, "zoom_out"),
                (egui::Key::Num0, "actual"),
            ] {
                if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, key)) {
                    self.action(action, ctx);
                }
            }
        }
        for (key, action) in [
            (egui::Key::L, "sidebar"),
            (egui::Key::R, "inspector"),
            (egui::Key::H, "home"),
        ] {
            if ctx.input_mut(|i| {
                i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, key)
            }) {
                self.action(action, ctx);
            }
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::Tab))
            && !self.tabs.is_empty()
        {
            self.cycle_group_tab(false);
        }
        if ctx.input_mut(|i| {
            i.consume_key(
                egui::Modifiers::CTRL | egui::Modifiers::SHIFT,
                egui::Key::Tab,
            )
        }) && !self.tabs.is_empty()
        {
            self.cycle_group_tab(true);
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.search = false;
        }
        self.reading_keys(ctx);
    }

    fn toolbar(&mut self, ctx: &egui::Context) -> Option<sharing::Action> {
        self.tab_group_dialog(ctx);
        if self.zen.is_some() {
            return None;
        }
        let mut action = None;
        let mut file_action = None;
        let recent = self.home.menu_items();
        #[cfg(any(not(target_os = "macos"), test))]
        let (windows_menu, show_menu_bar) = portable_menu::layout(ctx);
        #[cfg(any(not(target_os = "macos"), test))]
        let menu_document = !self.home.visible
            && self
                .tabs
                .get(self.active)
                .is_some_and(|t| t.bytes.is_some());
        #[cfg(any(not(target_os = "macos"), test))]
        if show_menu_bar {
            egui::TopBottomPanel::top("application_menus")
                .frame(
                    egui::Frame::new()
                        .fill(theme::chrome())
                        .inner_margin(egui::Margin::symmetric(8, 2)),
                )
                .show(ctx, |ui| {
                    file_action = ui::chrome_scope(ui, |ui| {
                        portable_menu::bar(
                            ui,
                            menu_document,
                            self.saving_tab.is_some(),
                            &recent,
                            self.productivity.script_menu(),
                        )
                    });
                });
        }
        egui::TopBottomPanel::top("document_tabs")
            .frame(
                egui::Frame::new()
                    .fill(theme::chrome())
                    .inner_margin(egui::Margin::symmetric(12, 6)),
            )
            .show(ctx, |ui| {
                let row = ui.max_rect();
                ui::chrome_scope(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.;
                        #[cfg(target_os = "macos")]
                        if !ctx.input(|input| input.viewport().fullscreen.unwrap_or(false)) {
                            ui.add_space(70.);
                        }
                        if window_drag::margins(ui, row) {
                            self.tab_controls.request_window_drag();
                        }
                        #[cfg(any(not(target_os = "macos"), test))]
                        if windows_menu
                            && let Some(choice) = portable_menu::hamburger(
                                ui,
                                menu_document,
                                self.saving_tab.is_some(),
                                &recent,
                                self.productivity.script_menu(),
                            )
                        {
                            file_action = Some(choice);
                        }
                        let home = ui.add(
                            ActionButton::new(Icon::Home, "Home")
                                .mode_tab(false)
                                .compact()
                                .tooltip(&ui::command_hint("Home", "home"))
                                .selected(self.home.visible),
                        );
                        if window_drag::from_button(&home) {
                            self.tab_controls.request_window_drag();
                        } else if home.clicked() {
                            action = Some("home");
                        }
                        // Leave a drag target even when documents fill the tab strip.
                        let (divider, handle) = ui.allocate_exact_size(
                            vec2(20., ui::target_size(32.)),
                            egui::Sense::click_and_drag(),
                        );
                        ui.painter().vline(
                            divider.center().x,
                            divider.center().y - 9.0..=divider.center().y + 9.0,
                            egui::Stroke::new(1., theme::line()),
                        );
                        if window_drag::handle(&handle, |_| true) {
                            self.tab_controls.request_window_drag();
                        }
                        self.document_tabs(ui, ctx);
                    });
                })
            });
        if let Some(choice) = file_action.take() {
            self.recent_menu_action(choice, ctx);
        }
        if let Some(a) = action.take() {
            self.action(a, ctx);
        }
        if self.home.visible || self.comparison.is_some() {
            return None;
        }
        let mut share = None;
        egui::TopBottomPanel::top("main_toolbar")
            .frame(
                egui::Frame::new()
                    .fill(theme::toolbar())
                    .inner_margin(egui::Margin::symmetric(
                        if ctx.content_rect().width() <= 1060. {
                            6
                        } else {
                            12
                        },
                        6,
                    )),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                const MODES: [(editing::Mode, Icon, &str); 8] = [
                    (editing::Mode::Read, Icon::Read, "Read"),
                    (editing::Mode::Annotate, Icon::Pen, "Annotate"),
                    (editing::Mode::Edit, Icon::Text, "Edit"),
                    (editing::Mode::Draw, Icon::Shapes, "Draw"),
                    (editing::Mode::Forms, Icon::Form, "Forms"),
                    (editing::Mode::Sign, Icon::Sign, "Sign"),
                    (editing::Mode::Pages, Icon::Library, "Pages"),
                    (editing::Mode::Convert, Icon::Export, "Export"),
                ];
                let track_width = |ui: &egui::Ui, compact: bool, tight: bool| {
                    MODES
                        .iter()
                        .map(|(_, icon, label)| {
                            let mut b = ActionButton::new(*icon, label).mode_tab(tight);
                            if compact {
                                b = b.compact();
                            }
                            b.width(ui)
                        })
                        .sum::<f32>()
                        + ui::control_gap(2.) * (MODES.len() - 1) as f32
                        + 6.
                };
                let full = ui.available_width();
                // Reserve the wider right group's space on both sides so
                // the mode controls stay centered.
                let control = ui::target_size(32.);
                let gap = ui::control_gap(4.);
                let side_width = 4. * control + 3. * gap;
                const GROUP_GAP: f32 = 8.;
                // Reclaim padding before dropping labels or adding a touch row.
                // Measure all states with the same font so switching mode can't move a button.
                let room = full - 2. * (side_width + GROUP_GAP);
                let normal = track_width(ui, false, false);
                let narrow = if normal > room {
                    track_width(ui, false, true)
                } else {
                    normal
                };
                let stacked = theme::comfortable() && narrow > room;
                let available = if stacked { full } else { room };
                let compact = narrow > available;
                let tight = !compact && normal > available;
                let track = if compact {
                    track_width(ui, true, false)
                } else if tight {
                    narrow
                } else {
                    normal
                };
                let mode_controls = |viewer: &mut Self, ui: &mut egui::Ui, compact: bool| {
                    ui::segment_track(ui, |ui| {
                        for (mode, icon, label) in MODES {
                            let button = ActionButton::new(icon, label)
                                .mode_tab(tight)
                                .selected(viewer.editor.mode == mode);
                            if ui
                                .add(if compact { button.compact() } else { button })
                                .clicked()
                                && viewer.apply_pending_annotation()
                            {
                                if mode != editing::Mode::Edit
                                    && viewer.content.pending_text().is_some()
                                {
                                    viewer.content.new_commit = true;
                                    viewer.content.exit_text_tool = true;
                                }
                                viewer.editor.mode = mode;
                                if mode == editing::Mode::Edit {
                                    viewer.automatic_edit(ctx);
                                }
                                viewer.editor.library_open = false;
                                if let Some(tab) = viewer.tabs.get_mut(viewer.active) {
                                    tab.signatures.panel = false;
                                }
                            }
                        }
                    });
                };
                ui.horizontal(|ui| {
                    let can_save = self.can_save_document();
                    if let Some(choice) = toolbar_file_button(ui, can_save, &recent) {
                        file_action = Some(choice);
                    }
                    if ui
                        .add_enabled(
                            self.active_document_ready(),
                            ActionButton::new(
                                Icon::Search,
                                &format!(
                                    "Find in PDF ({})",
                                    ui::shortcut_label(egui::KeyboardShortcut::new(
                                        egui::Modifiers::COMMAND,
                                        egui::Key::F
                                    ))
                                ),
                            )
                            .compact()
                            .selected(
                                self.sidebar && self.search && !self.editor.annotation_sidebar,
                            ),
                        )
                        .clicked()
                    {
                        action = Some("find");
                    }
                    if panels::Side::Left.toggle(ui, self.sidebar, || {
                        (self.active_document_ready() && self.editor.mode != editing::Mode::Pages)
                            .then(|| Self::SIDEBAR_TABS[self.navigation_tab()])
                    }) {
                        action = Some("sidebar");
                    }
                    if !stacked {
                        let used = ui.min_rect().width();
                        let centered = (full - track) / 2. - used;
                        let room = full - track - used - side_width - GROUP_GAP;
                        ui.add_space(centered.min(room).max(GROUP_GAP));
                        mode_controls(self, ui, compact);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if panels::Side::Right
                            .toggle(ui, self.inspector, || self.inspector_content(ctx))
                        {
                            action = Some("inspector");
                        }
                        if ui
                            .add(
                                ActionButton::new(
                                    Icon::Zen,
                                    &format!(
                                        "Zen mode · {}",
                                        ui::shortcut_label(egui::KeyboardShortcut::new(
                                            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                                            egui::Key::F
                                        ))
                                    ),
                                )
                                .compact(),
                            )
                            .clicked()
                        {
                            action = Some("zen");
                        }
                        if ui
                            .add(
                                ActionButton::new(Icon::Translate, "Translate")
                                    .compact()
                                    .tooltip("Translate text or the current page on this device")
                                    .selected(
                                        self.translation.open
                                            && self.inspector
                                            && !self.digital_docked(),
                                    ),
                            )
                            .clicked()
                        {
                            action = Some("translation");
                        }
                        share = self.share_button(ui);
                    });
                });
                if stacked {
                    ui.horizontal(|ui| {
                        ui.add_space(((full - track) / 2.).max(0.));
                        mode_controls(self, ui, compact);
                    });
                }
            });
        if let Some(choice) = file_action.take() {
            self.recent_menu_action(choice, ctx);
        }
        // A command can also switch modes. Disarm the brush before drawing
        // the guidance, inspector and canvas for the new mode.
        if self.editor.mode != editing::Mode::Draw && self.editor.tool == editing::Tool::Eraser {
            self.editor.select_tool(editing::Tool::Select);
        }
        egui::TopBottomPanel::bottom("document_navigation")
            .frame(
                egui::Frame::new()
                    .fill(theme::toolbar())
                    .inner_margin(egui::Margin::symmetric(12, 4)),
            )
            .show(ctx, |ui| {
                // Keep reading navigation together in narrow windows, then expose
                // editing tools and save status below it. Comfortable needs more
                // room for its touch targets; long labels can wrap at any width.
                let stacked = ui.available_width() < if theme::comfortable() { 960. } else { 760. };
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), ui.spacing().interact_size.y),
                    egui::Layout::left_to_right(egui::Align::Center)
                        .with_main_wrap(true),
                    |ui| {
                    ui.spacing_mut().item_spacing.x = 5.;
                    if let Some(tab) = self.tabs.get_mut(self.active).filter(|t| !t.pages.is_empty() && t.error.is_none()) {
                        if ui
                            .add(ActionButton::new(Icon::Minus, "Zoom out").compact())
                            .clicked()
                        {
                            action = Some("zoom_out");
                        }
                        // Show the full list when it fits above the footer. A short,
                        // scrolled popup can otherwise reopen with Fit width hidden.
                        let menu_margin = egui::Frame::menu(ui.style()).total_margin().sum().y;
                        let room_above = ui.cursor().top() - ctx.content_rect().top() - menu_margin;
                        egui::ComboBox::from_id_salt("zoom")
                            .width(82.0)
                            .height(room_above.max(ui.spacing().interact_size.y))
                            .selected_text(match tab.zoom {
                                Zoom::Width => "Fit width".into(),
                                Zoom::Page => "Fit page".into(),
                                Zoom::Scale(s) => format!("{}%", (s * 100.0).round() as i32),
                            })
                            .show_ui(ui, |ui| {
                                for (label, mode) in [
                                    ("Fit width", Zoom::Width),
                                    ("Fit page", Zoom::Page),
                                    ("50%", Zoom::Scale(0.5)),
                                    ("75%", Zoom::Scale(0.75)),
                                    ("100%", Zoom::Scale(1.0)),
                                    ("150%", Zoom::Scale(1.5)),
                                    ("200%", Zoom::Scale(2.0)),
                                    ("400%", Zoom::Scale(4.0)),
                                ] {
                                    if ui.selectable_label(tab.zoom == mode, label).clicked() {
                                        tab.choose_zoom(mode);
                                        ui.close();
                                    }
                                }
                            });
                        if ui
                            .add(ActionButton::new(Icon::Plus, "Zoom in").compact())
                            .clicked()
                        {
                            action = Some("zoom_in");
                        }
                        if tab.layout_picker(ui) {action=Some("zen");}
                        ui.separator();
                        if ui.add_enabled(!tab.back.is_empty(), ActionButton::new(Icon::Back, "Back to previous view").compact()).clicked() { tab.history_step(false); }
                        if ui.add_enabled(!tab.forward.is_empty(), ActionButton::new(Icon::Forward, "Forward to next view").compact()).clicked() { tab.history_step(true); }
                        ui.separator();
                        if ui
                            .add_enabled(
                                tab.adjacent(tab.rtl_book()).is_some(),
                                ActionButton::new(Icon::Left, if tab.rtl_book() {"Next page"} else {"Previous page"}).compact(),
                            )
                            .clicked()
                        {
                            tab.turn(tab.rtl_book());
                        }
                        let r = ui.add(
                            egui::TextEdit::singleline(&mut tab.page_input).margin(ui::FIELD_MARGIN)
                                .min_size(vec2(0., ui::target_size(28.)))
                                .vertical_align(egui::Align::Center)
                                .desired_width(30.0)
                                .horizontal_align(egui::Align::Center),
                        );
                        r.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::WidgetType::TextEdit,
                                true,
                                "Page number",
                            )
                        });
                        self.editor.text_editing |= r.has_focus();
                        if r.lost_focus()
                            && ui.input(|i| i.key_pressed(egui::Key::Enter))
                            && let Ok(n) = tab.page_input.parse::<usize>()
                        {
                            tab.jump(n.saturating_sub(1));
                        }
                        ui.label(format!("/ {}", tab.pages.len()));
                        if let Some(label)=tab.nav.as_ref().and_then(|n|n.label(tab.page)) && label!=(tab.page+1).to_string() {ui.label(RichText::new(label).color(theme::accent())).on_hover_text("Page label");}
                        if ui
                            .add_enabled(
                                tab.adjacent(!tab.rtl_book()).is_some(),
                                ActionButton::new(Icon::Right, if tab.rtl_book() {"Previous page"} else {"Next page"}).compact(),
                            )
                            .clicked()
                        {
                            tab.turn(!tab.rtl_book());
                        }
                    }

                    if stacked {
                        ui.end_row();
                    } else {
                        ui.separator();
                    }
                    let session = self.tabs.get(self.active).and_then(|t| t.session.as_ref());
                    let pending_text = self.tabs.get(self.active).is_some_and(|tab| self.content.has_pending_text_change(tab.id));
                    if ui
                        .add_enabled(
                            !self.content.busy && !self.organizer.busy && (pending_text || session.is_some_and(|s| s.can_undo())),
                            ActionButton::new(Icon::Undo, &if pending_text { "Undo text edit".into() } else { session.and_then(|s| s.undo_label()).map(|s| format!("Undo {s}")).unwrap_or_else(|| "Undo".into()) }).compact(),
                        )
                        .clicked()
                    {
                        action = Some("undo");
                    }
                    if ui
                        .add_enabled(
                            !pending_text && !self.content.busy && !self.organizer.busy && session.is_some_and(|s| s.can_redo()),
                            ActionButton::new(Icon::Redo, &session.and_then(|s| s.redo_label()).map(|s| format!("Redo {s}")).unwrap_or_else(|| "Redo".into())).compact(),
                        )
                        .clicked()
                    {
                        action = Some("redo");
                    }
                    if ui.add(ActionButton::new(Icon::ToolSearch, &format!("Find a tool ({})", ui::shortcut_label(egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::K)))).compact()).clicked() { action = Some("tool_search"); }
                    if ui.add(ActionButton::new(Icon::History, "Document history").compact()).clicked() { action = Some("history"); }
                    if ui.add(ActionButton::new(Icon::Guides, if self.editor.hide_guides { "Show editing guides" } else { "Hide editing guides" }).compact().selected(!self.editor.hide_guides)).clicked() { action = Some("guides"); }
                    if self.save_control(ui) {
                        action = Some("save");
                    }
                    if let Some(tab) = self.tabs.get_mut(self.active) {
                        if tab.signed_original.is_some() && !tab.signatures.no_active_signatures() {
                            let pill = pill(ui, "Signed · editing", theme::warning())
                                .on_hover_text("Edits are saved after the signed version, so signatures stay valid for what they signed. Click for signature details.");
                            if pill.interact(egui::Sense::click()).clicked() {
                                tab.signatures.show_panel(true);
                            }
                        } else if tab.signed && !tab.signatures.no_active_signatures() {
                            let pill = pill(ui, "Signed PDF", theme::success())
                                .on_hover_text("Existing digital signatures are preserved. Use “Enable editing…” in the signature bar to edit. Click for signature details.");
                            if pill.interact(egui::Sense::click()).clicked() {
                                tab.signatures.show_panel(true);
                            }
                        } else if let Some(warning) = &tab.editing_warning {
                            pill(ui, "Read-only", theme::muted()).on_hover_text(warning);
                        }
                        if let Some(policy) = &tab.protection {
                            if !policy.restricted() && !policy.supports_recovery() {
                                pill(ui, "Recovery off • Save manually", theme::accent())
                                    .on_hover_text("Ashina can’t safely autosave this protected PDF. Save regularly to keep your changes.");
                            } else {
                                pill(ui, "Protected", theme::accent()).on_hover_text(if policy.restricted() {
                                    "Read-only. Save As keeps the original protected file unchanged."
                                } else {
                                    "Saved files and recovery copies keep this PDF’s protection."
                                });
                            }
                        }
                    }
                    if let Some(e) = self.recovery.issue(self.tabs.get(self.active).map(|t| t.id)) {
                        if ui.small_button("Autosave issue").on_hover_text(e).clicked() {
                            self.recovery.show_all();
                        }
                    } else if ui.available_width() > 220. {
                        let message = if let Some((status, _)) = &self.status {
                            status.clone()
                        } else if self.active_document_ready() && self.workspace.show_group_tip(self.tabs.len(), ctx.input(|i| i.time)) {
                            ctx.request_repaint_after(std::time::Duration::from_secs(12));
                            "Organize your tabs by right-clicking a tab and choosing New Group…".into()
                        } else {
                            self.tool_guidance().into()
                        };
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add(
                                egui::Label::new(RichText::new(message).size(11.5).color(theme::muted()))
                                    .truncate(),
                            );
                        });
                    }
                });
            });
        if let Some(action) = action {
            self.action(action, ctx);
        }
        share
    }
    const SIDEBAR_TABS: [(Icon, &'static str); 4] = [
        (Icon::Library, "Pages"),
        (Icon::Outline, "Outline"),
        (Icon::Search, "Search"),
        (Icon::Note, "Marks"),
    ];
    fn navigation_tab(&self) -> usize {
        if self.editor.annotation_sidebar {
            3
        } else if self.search {
            2
        } else {
            usize::from(self.outline)
        }
    }
    fn sidebar(&mut self, ctx: &egui::Context) {
        if !self.sidebar || self.tabs.is_empty() {
            return;
        }
        let current = self.navigation_tab();
        if self.editor.annotation_sidebar {
            panels::left(240.).show(ctx, |ui| {
                match panels::navigation(ui, &Self::SIDEBAR_TABS, current) {
                    Some(0) => {
                        self.editor.annotation_sidebar = false;
                        self.search = false;
                        self.outline = false;
                    }
                    Some(1) => {
                        self.editor.annotation_sidebar = false;
                        self.search = false;
                        self.outline = true;
                    }
                    Some(2) => {
                        self.editor.annotation_sidebar = false;
                        self.search = true;
                        self.outline = false;
                        self.focus_search = true;
                    }
                    _ => {}
                }
                ui.add_space(4.);
                self.annotation_list(ui);
            });
            return;
        }
        let mut thumbnail_action = None;
        let thumbnail_blocked = self.organizer.busy || self.content.busy;
        let tick = self.tick;
        panels::left(220.).show(ctx, |ui| {
            match panels::navigation(ui, &Self::SIDEBAR_TABS, current) {
                Some(0) => { self.search = false; self.outline = false; }
                Some(1) => { self.search = false; self.outline = true; }
                Some(2) => { self.search = true; self.outline = false; self.focus_search = true; }
                Some(_) => self.editor.annotation_sidebar = true,
                None => {}
            }
            ui.add_space(4.);
            if self.search {
                self.search_sidebar(ui);
            } else if self.outline {
                let tab = &mut self.tabs[self.active];
                if ui.add(ActionButton::new(Icon::Outline,"Edit bookmarks & labels…")).clicked(){self.workbench.request=Some("edit_navigation".into());}
                    navigate::outline_list(tab, ui, ctx);
            } else {
                let tab = &mut self.tabs[self.active];
                self.organizer.use_tab(tab);
                thumbnails::header(ui, tab, &mut self.organizer).on_hover_text("↑/↓ or Page Up/Down to browse · ⌘/Ctrl-click to select pages · Shift-click for a range · right-click for page actions");
                self.organizer.thumbnail_area(tab.id, ui.available_rect_before_wrap().intersect(ui.clip_rect()));
                thumbnails::scroll_area(ui, tab, &mut self.organizer).show_rows(ui, thumbnails::ROW_HEIGHT, tab.pages.len(), |ui, range| {
                    for page in range { let size = tab.pages[page]; let factor = (132.0 / size.width).min(146.0 / size.height); let display = vec2(size.width * factor, size.height * factor); let key = viewer::raster_key(page, size, factor * ctx.pixels_per_point(), true); tab.want_raster(key, RasterPriority::Thumbnail);
                        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), thumbnails::ROW_HEIGHT), egui::Sense::click());
                        response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, self.organizer.selected.contains(&page), format!("Go to page {}", page + 1)));
                        let image = Rect::from_center_size(pos2(rect.center().x, rect.top() + 77.0), display);
                        let selected = self.organizer.selected.contains(&page);
                        let current = tab.page == page;
                        ui.ctx().accesskit_node_builder(response.id, |node| {
                            if current { node.set_aria_current(egui::accesskit::AriaCurrent::Page); }
                        });
                        ui::shadow(ui.painter(), image, 2, 1);
                        if selected {
                            ui.painter().rect_stroke(image.expand(4.0), 6, Stroke::new(2.5, theme::accent()), egui::StrokeKind::Middle);
                        } else if response.hovered() {
                            ui.painter().rect_stroke(image.expand(4.0), 6, Stroke::new(2.0, theme::accent_line()), egui::StrokeKind::Middle);
                        }
                        ui.painter().rect_filled(image, 2.0, Color32::WHITE);
                        if let Some(raster) = tab.rasters.get_mut(&key).or_else(|| tab.stale.get_mut(&page)) { raster.used = tick; ui.painter().image(raster.texture.id(), image, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE); }
                        if let Some(session) = &tab.session && session.editable {
                            for a in session.annotations.iter().filter(|a| a.page == page) {
                                editing::paint_annotation(&mut self.editor, ctx, ui.painter(), image, factor, a);
                            }
                        }
                        let number = pos2(rect.center().x, rect.bottom() - 11.0);
                        if current {
                            ui.painter().rect_filled(Rect::from_center_size(number, vec2(26. + 6. * (page + 1).to_string().len() as f32, 18.)), 9, theme::accent());
                        }
                        ui.painter().text(number, egui::Align2::CENTER_CENTER, (page + 1).to_string(), ui::strong(ui, 11.5), if current { theme::on_accent() } else { theme::muted() });
                        if let Some(action) = organize::thumbnail_context_menu(ui, &response, &mut self.organizer, tab, page, thumbnail_blocked) { thumbnail_action = Some(action); }
                        if response.on_hover_text(format!("Page {} · right-click for page actions", page + 1)).clicked() { tab.jump(page); }
                    }
                });
            }
        });
        if let Some(action) = thumbnail_action {
            self.thumbnail_action(ctx, action);
        }
    }
    fn document(&mut self, ctx: &egui::Context) {
        let switching = self.reading_memory.switching(ctx);
        let tab_count = self.tabs.len();
        let mut preview = self.signature_overlay(ctx);
        let offer_signature_fields = self.signature_fields_visible();
        let mut signature_field = None;
        let mut form_button = None;
        let mut error_action = None;
        // A software adapter can clear to the canvas color directly.
        let background = if self.software_renderer {
            Color32::TRANSPARENT
        } else {
            theme::canvas()
        };
        egui::CentralPanel::default()
            // Keep scrollbars and canvas hit testing clear of side-panel resize handles.
            // The handles extend 5 pt into the canvas; scroll contents also have a clip margin.
            .frame(egui::Frame::new().fill(background).inner_margin(egui::Margin::symmetric(8, 0)))
            .show(ctx, |ui| {
                let Some(tab) = self.tabs.get_mut(self.active) else {
                    ui.vertical_centered(|ui| {
                        ui.add_space((ui.available_height() * 0.2).max(30.0));
                        let (mark, _) = ui.allocate_exact_size(vec2(72., 72.), egui::Sense::hover());
                        ui::shadow(ui.painter(), mark, 18, 2);
                        ui::logo(ui.painter(), mark);
                        ui.add_space(18.0);
                        ui.label(RichText::new("Welcome to Ashina").font(ui::bold(ui, 32.)).color(theme::ink()));
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new(
                                "Read, edit, annotate and sign. Your documents stay on your desktop.",
                            )
                            .size(16.0)
                            .color(theme::muted()),
                        );
                        ui.add_space(20.0);
                        if ui.add(ActionButton::new(Icon::Plus,"New Blank PDF")).clicked() { self.new_blank(ctx); }
                        if ui
                            .add(ActionButton::new(Icon::Open, "Open PDF…").primary())
                            .clicked()
                        {
                            self.open_dialog(ctx);
                        }
                        ui.add_space(20.0);
                        ui.label(
                            RichText::new("Drop files here  •  ⌘O on Mac  /  Ctrl+O on Windows")
                                .size(12.0)
                                .color(theme::muted()),
                        );
                    });
                    return;
                };
                if let Some(error) = &tab.error {
                    ui.centered_and_justified(|ui| {
                        ui.vertical_centered(|ui| {
                            ui.heading("Could not open this PDF");
                            ui.label(error);
                            ui.add_space(16.);
                            ui.horizontal(|ui| {
                                if ui.add(ActionButton::new(Icon::Open, "Open another PDF…").primary()).clicked() { error_action = Some("open"); }
                                if ui.add(ActionButton::new(Icon::Redo, "Retry")).clicked() { error_action = Some("retry"); }
                                if ui.add(ActionButton::new(Icon::Close, "Close")).clicked() { error_action = Some("close"); }
                            });
                            ui.label(
                                RichText::new(tab.path.display().to_string())
                                    .small()
                                    .color(theme::muted()),
                            );
                        });
                    });
                    return;
                }
                if tab.locked.is_some() {
                    return;
                }
                if tab.pages.is_empty() {
                    ui.centered_and_justified(|ui| {
                        ui.spinner();
                        ui.label("Opening PDF…");
                    });
                    return;
                }
                // Reserve only the scrollbar's actual layout width. The old
                // canvas was wider than the viewport even in Fit Width.
                let available = ui.available_size() - vec2(ui.spacing().scroll.allocated_width(), 0.);
                let text_editing = self.editor.mode == editing::Mode::Edit
                    && (self.content.pending_text() == Some(tab.id)
                        || self.content.add_target.is_some_and(|target| target.0 == tab.id));
                let (mut kept_view, vertical_shift) = tab.keep_workspace_view(
                    &self.editor, text_editing, ctx.content_rect().size(),
                    panels::docked_visibility(ctx, self.sidebar, self.inspector), ui.available_rect_before_wrap(),
                );
                let zoom = kept_view.map_or(tab.zoom, |kept| Zoom::Scale(kept.scale));
                let (mut layout_key, mut layout) = tab.layout_for(available, zoom);
                let touch = touch_navigation::update(
                    ctx, tab, &mut self.editor,
                    tab.document_view.map_or(ui.available_rect_before_wrap(), |(view, _, _)| view), ui.layer_id(), tab.jump.is_some(),
                );
                let read = self.editor.mode == editing::Mode::Read;
                let view = ui.available_rect_before_wrap();
                let grouped=matches!(tab.page_layout,reading::PageLayout::Book | reading::PageLayout::Grid);
                let navigation=read && reading::book::paged_input(tab, &layout, available);
                let turn=if read {
                    reading::book::input(ui,tab,view,&touch,navigation,layout.size.y<=available.y+1.)
                } else {None};
                let mut anchor_offset = None;
                let delta = ctx.input(|i| {
                    // A finger over the sidebar or toolbar must not become
                    // part of a document pinch through global touch state.
                    if !touch.apply_motion || i.any_touches() && !i.multi_touch().is_some_and(|multi| touch.contacts >= 2 && multi.num_touches == touch.contacts) {
                        1.
                    } else { i.zoom_delta() }
                });
                if delta.is_finite() && (delta - 1.).abs() > 0.0001
                    && let Some((view, offset, _)) = tab.document_view
                    && let Some(old) = &tab.document_layout
                    && let Some(pointer) = touch.center.or_else(|| ctx.pointer_hover_pos())
                    && view.contains(pointer) && ctx.layer_id_at(pointer) == Some(ui.layer_id())
                {
                    let pointer = pointer - view.min - touch.delta;
                    let zoom = Zoom::Scale((old.scale * delta).clamp(0.1, 6.));
                    (layout_key, layout) = tab.layout_for(available, zoom);
                    anchor_offset = Some(old.anchored_offset(&layout, offset, pointer));
                    tab.set_zoom(zoom);
                    kept_view = None;
                    tab.last_pinch=Some(std::time::Instant::now());
                    tab.jump = None;
                }
                // Resizing the window or toggling panels keeps your reading
                // position instead of jumping back to the top of the page.
                if anchor_offset.is_none() && tab.jump.is_none()
                    && let Some((view, offset, _)) = tab.document_view
                    && let Some(old) = &tab.document_layout
                    && old.rects.len() == layout.rects.len()
                    && ((!Arc::ptr_eq(old, &layout) && *old != layout) || tab.restore_scroll)
                {
                    let mut next = old.anchored_offset(&layout, offset, vec2(view.width() / 2., 0.));
                    next.x = if zoom == Zoom::Width {
                        layout.centered_scroll_x(tab.page, available.x)
                    } else {
                        (next.x + (view.width() - available.x) / 2.).max(0.)
                    };
                    anchor_offset = Some(next);
                }
                tab.restore_scroll = false;
                if vertical_shift != 0. && let Some((_, offset, _)) = tab.document_view {
                    let mut next = anchor_offset.unwrap_or(offset);
                    next.y = (next.y + vertical_shift).max(0.);
                    anchor_offset = Some(next);
                }
                if !navigation && touch.delta != egui::Vec2::ZERO && let Some((_, offset, _)) = tab.document_view {
                    anchor_offset = Some((anchor_offset.unwrap_or(offset) - touch.delta).max(egui::Vec2::ZERO));
                    tab.jump = None;
                }
                let max_width = layout.size.x;
                let mut canvas_size = layout.size;
                if let Some(kept) = kept_view {
                    // A taller viewport can otherwise clamp the last page's scroll offset.
                    canvas_size.y = canvas_size.y.max(kept.top + available.y);
                }
                let mut scroll = egui::ScrollArea::both()
                    .scroll_source(egui::scroll_area::ScrollSource {
                        drag: read && !touch.tracking && !navigation,
                        ..Default::default()
                    })
                    .id_salt((tab.id, "document"))
                    .auto_shrink([false, false]);
                if let Some(offset) = anchor_offset {
                    scroll = scroll.scroll_offset(offset);
                }
                let page_step = matches!(tab.jump, Some((_, None)));
                if let Some((page, y)) = tab.jump.take()
                    && let Some(r)=layout.rects.get(page).filter(|r|r.is_positive()) {
                    let top=(r.top()+y.unwrap_or(0.)*layout.scale-reading::GAP).max(0.);
                    let x=if let Some(left)=tab.jump_left.take(){
                        r.center().x+left*layout.scale-available.x/2.
                    }else if grouped || tab.page_layout==reading::PageLayout::Horizontal {
                        r.center().x-available.x/2.
                    }else if matches!(tab.zoom,Zoom::Width|Zoom::Page){
                        (max_width-available.x)/2.
                    }else{tab.document_view.map_or(0.,|(_,offset,_)|offset.x)};
                    scroll=scroll.scroll_offset(vec2(x,top).clamp(egui::Vec2::ZERO,(canvas_size-available).max(egui::Vec2::ZERO)));
                }
                let mut enlarge=None;
                let mut visible_page = tab.page;
                let mut follow = None;
                tab.navigation(ctx);
                let output = scroll.show_viewport(ui, |ui, viewport| {
                    let (canvas, canvas_response) =
                        ui.allocate_exact_size(canvas_size, egui::Sense::click());
                    self.content.track_text_pointer(ui, tab.id, &layout, canvas);
                    if canvas_response.clicked()
                        && matches!(self.editor.mode, editing::Mode::Read | editing::Mode::Draw | editing::Mode::Annotate)
                        && let Some(pointer) = canvas_response.interact_pointer_pos()
                        && !layout.rects.iter().any(|rect| rect.translate(canvas.min.to_vec2()).contains(pointer))
                    {
                        tab.selected_annotation = None;
                        tab.group.clear();
                        self.editor.draft = None;
                    }
                    // In Edit, a click on the gray surround ends the open text editor too.
                    if canvas_response.clicked() && self.editor.mode == editing::Mode::Edit {
                        self.content.click_outside(tab.id);
                    }
                    visible_page = layout.visible_page(viewport,tab.page,tab.page_layout);
                    if read && tab.page_layout==reading::PageLayout::Grid &&
                        let Some(pos)=ctx.input(|i|i.pointer.button_double_clicked(egui::PointerButton::Primary).then(||i.pointer.interact_pos()).flatten())
                        && view.contains(pos) && ctx.layer_id_at(pos)==Some(ui.layer_id()){
                        enlarge=layout.shown.clone().find(|&page|layout.rects[page].contains(pos-canvas.min.to_vec2()));
                    }
                    let nearby=viewport.expand(if grouped || switching || self.memory.idle {0.}else{300.});
                    let settling = tab.last_pinch.is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(120));
                    if settling { ctx.request_repaint_after(std::time::Duration::from_millis(120)); }
                    let pixels_per_point = ctx.pixels_per_point();
                    let prefetch_only = read && !touch.navigating && !ctx.input(|i| i.pointer.any_down() || i.pointer.any_released());
                    for (page, rect) in layout.intersecting(nearby) {
                        let size = tab.pages[page];
                        let scale = layout.scale;
                        let page_rect = rect.translate(canvas.min.to_vec2());
                        let key =
                            viewer::raster_key(page, size, scale * pixels_per_point, false);
                        // A nearby page in Read mode only needs a queued render.
                        // Keep the shadow and any ongoing pointer interactions live.
                        if prefetch_only && !ui.is_rect_visible(page_rect.expand(24.)) {
                            if !settling && !switching {
                                tab.want_raster(key, RasterPriority::Nearby);
                            }
                            continue;
                        }
                        let fallback = if tab.rasters.contains_key(&key) { Some(key) } else { tab
                            .rasters
                            .keys()
                            .filter(|k| k.page == page && !k.thumbnail)
                            .min_by_key(|k| k.scale.abs_diff(key.scale))
                            .copied() };
                        if switching {
                            if fallback.is_none() && rect.intersects(viewport) {
                                tab.want_raster(tab_preview_key(key, size, tab_count), RasterPriority::Visible);
                            }
                        } else if !settling || (fallback.is_none() && !tab.pending.iter().any(|k|k.page==page && !k.thumbnail)) {
                            tab.want_raster(key, if rect.intersects(viewport) { RasterPriority::Visible } else { RasterPriority::Nearby });
                        }
                        // Use the nearest scale, or the previous page while an edit renders.
                        let raster = fallback.and_then(|key| tab.rasters.get_mut(&key))
                            .map(|raster| {
                                raster.used = self.tick;
                                &*raster
                            })
                            .or_else(|| tab.stale.get(&page));
                        ui::page_backdrop(ui.painter(), page_rect, self.software_renderer && raster.is_some());
                        if let Some(raster) = raster {
                            ui.painter().image(
                                raster.texture.id(),
                                page_rect,
                                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                                Color32::WHITE,
                            );
                        } else {
                            ui.painter().text(
                                page_rect.center(),
                                egui::Align2::CENTER_CENTER,
                                tab.render_errors
                                    .get(&page)
                                    .map(String::as_str)
                                    .unwrap_or("Rendering page…"),
                                FontId::proportional(14.0),
                                theme::muted(),
                            );
                        }
                        let image_layer = (self.editor.mode == editing::Mode::Edit)
                            .then(|| content::ImageLayer::reserve(ui, page_rect, scale));
                        if self.search {
                            self.scoped_search.paint_matches(ui.painter(), tab, page, page_rect, scale);
                        }
                        if tab.page_layout==reading::PageLayout::Book {
                            reading::book::binding(ui.painter(),page_rect,page_rect.center().x>canvas.center().x);
                        }
                        if let Some(link) = &mut self.content.link {
                            // Keep existing artwork visible, but give the link tool exclusive
                            // ownership of the gesture, even over text, images and tables.
                            if let Some(session) = &tab.session {
                                for a in session.annotations.iter().filter(|a| a.page == page && !a.object.hidden) {
                                    editing::paint_annotation(&mut self.editor,ctx,ui.painter(),page_rect,scale,a);
                                }
                            }
                            if touch.navigating {
                                link.cancel_drag();
                            } else {
                                link.overlay(tab, ui, page, page_rect, scale);
                            }
                            continue;
                        }
                        if touch.navigating {
                            // Panning must not trigger page links, selection,
                            // annotation handles or other overlaid tools.
                            editing::page_interaction(&mut self.editor, tab, ui, page, page_rect, scale, &mut self.status);
                            if !self.organizer.busy { content::page_menu(&mut self.content, &mut self.editor, tab, ui, page, page_rect, scale); }
                            if let Some(preview) = &mut preview {
                                preview.show(&mut self.digital, ui, tab, page, page_rect, scale);
                            }
                            continue;
                        }
                        if matches!(self.editor.mode, editing::Mode::Edit|editing::Mode::Annotate) && self.table.owns_page(tab.id, page) && let Some(session) = &tab.session {
                            for a in session.annotations.iter().filter(|a| a.page == page && !a.object.hidden && Some(a.id.as_str()) != self.table.editing_layer()) {
                                editing::paint_annotation(&mut self.editor,ctx,ui.painter(),page_rect,scale,a);
                            }
                        }
                        let table_owns = (self.editor.mode == editing::Mode::Edit || self.editor.mode == editing::Mode::Annotate && (self.editor.tool == editing::Tool::Select || self.table.owns_page(tab.id,page))) && !self.redaction.active && ((self.content.pending_text().is_none() && self.content.add_target.is_none() && !self.content.area_mode) || self.table.owns_page(tab.id,page)) && table_tools::overlay(&mut self.table,tab,ui,page,page_rect,scale);
                        if std::mem::take(&mut self.table.show_panel) { self.inspector=true; }
                        if !table_owns && !self.table.deferring_input() && self.workbench.paste.is_none() && self.workbench.crop.is_none() && !self.organizer.busy && !self.redaction.active {
                            content::smart_select(&mut self.content,&mut self.editor,tab,ui,page,page_rect,scale,&mut self.inspector);
                        }
                        let placing = !self.table.deferring_input() && (workbench::crop_overlay(&mut self.workbench, &mut self.editor, tab, ui, page, page_rect, scale) || workbench::paste_overlay(&mut self.workbench, &mut self.editor, tab, ui, page, page_rect, scale, &mut self.status));
                        let artwork_owns = !placing && !table_owns && !self.table.deferring_input() && !self.organizer.busy && !self.redaction.active && content::artwork_overlay(&self.content, &mut self.editor, tab, ui, page, page_rect, scale, &mut self.status);
                        let text_paint = if !placing && !table_owns && !self.table.deferring_input() && !artwork_owns {
                            let text_paint = editing::page_interaction(&mut self.editor, tab, ui, page, page_rect, scale, &mut self.status);
                            annotation_text::overlay(&mut self.editor, tab, ui, page, page_rect, scale, &mut self.status);
                            text_paint
                        } else {
                            editing::EditTextPaint::default()
                        };
                        self.content.hide_guides = self.editor.hide_guides;
                        self.content.paused = artwork_owns || table_owns || self.table.deferring_input() || self.productivity.owns_input() || self.sharing.is_open() || self.review.owns_input() || self.editor.collections.is_open() || placing || self.redaction.active && self.editor.mode == editing::Mode::Edit;
                        if self.editor.mode == editing::Mode::Forms {
                            let editable = !self.content.busy
                                && !self.organizer.busy
                                && tab.session.as_ref().is_some_and(|s| s.editable);
                            form_tools::overlay(&mut self.forms, self.content.inspection.as_ref(), tab, editable, ui, page, page_rect, scale);
                        } else {
                            content::overlay(&mut self.content,self.editor.mode,tab,ui,page,page_rect,scale);
                            if let Some(layer) = image_layer && !self.content.paused {
                                layer.paint(&mut self.content, tab, page);
                            }
                            text_paint.hide_original(ui, self.content.active_text_layer(tab, page));
                        }
                        if !placing && (!self.content.paused || artwork_owns) && !self.organizer.busy {
                            content::page_menu(&mut self.content, &mut self.editor, tab, ui, page, page_rect, scale);
                        }
                        if self.redaction.active && self.editor.mode == editing::Mode::Edit && !placing {
                            redaction::overlay(&mut self.redaction, tab, ui, page, page_rect, scale);
                        }
                        if matches!(self.editor.mode, editing::Mode::Read | editing::Mode::Sign)
                            || tab.signed_original.is_none()
                        {
                            signatures::page_overlay(tab, ui, page, page_rect, scale);
                        }
                        if offer_signature_fields
                            && let Some(field) = sign_tools::empty_fields_overlay(tab, ui, page, page_rect, scale)
                        {
                            signature_field = Some((tab.id, field));
                        }
                        if let Some(preview) = &mut preview {
                            preview.show(&mut self.digital, ui, tab, page, page_rect, scale);
                        }
                        workbench::reveal_overlay(&self.workbench,tab,ui,page,page_rect,scale);
                        if let Some(target) = navigate::link_overlay(tab, self.editor.mode, ui, page, page_rect, scale) {
                            follow = Some(target);
                        }
                        if self.editor.mode == editing::Mode::Read
                            && !self.content.paused
                            && let Some(action) = navigate::form_button_overlay(tab, ui, page, page_rect, scale)
                        {
                            form_button = Some(action);
                        }
                        ui.painter().rect_stroke(
                            page_rect,
                            0.0,
                            Stroke::new(1.0, Color32::from_black_alpha(12)),
                            egui::StrokeKind::Outside,
                        );
                    }
                });
                reading::book::animate(ui,tab,(&layout,layout_key),output.inner_rect,output.state.offset,read,page_step);
                tab.document_view = Some((output.inner_rect, output.state.offset, max_width));
                tab.scale = layout.scale;
                tab.document_layout = Some(layout);
                tab.document_layout_key = Some(layout_key);
                match follow {
                    Some(navigation::Target::Page(page)) => tab.jump(page),
                    Some(navigation::Target::Uri(uri)) => self.link_confirm = Some(uri),
                    None => {}
                }
                if self.editor.mode == editing::Mode::Edit
                    && let Some(page) = self.content.interaction_page(tab.id)
                    && let Some(rect) = tab.document_layout.as_ref().and_then(|l| l.rects.get(page))
                    && rect.translate(output.inner_rect.min.to_vec2() - output.state.offset).intersects(output.inner_rect)
                {
                    visible_page = page;
                }
                if let Some(page)=enlarge {
                    tab.enlarge_grid_page(page);
                    ctx.request_repaint();
                } else if let Some(forward)=turn {
                    tab.turn(forward);
                    ctx.request_repaint();
                } else if tab.jump.is_none() && visible_page != tab.page {
                    tab.page = visible_page;
                    tab.page_input = (visible_page + 1).to_string();
                }
            });
        if let Some(preview) = preview {
            preview.finish(self, ctx);
        }
        if let Some((tab, field)) = signature_field {
            self.place_in_signature_field(tab, field);
        }
        if let Some(action) = form_button {
            self.activate_form_button(action, ctx);
        }
        match error_action {
            Some("retry") => self.retry_document(ctx),
            Some(action) => self.action(action, ctx),
            None => {}
        }
    }
    fn trim_cache(&mut self) {
        // Derived pages (including transitional rasters) and image textures have
        // separate caps; together with history the managed estimate is 704 MiB
        // (not a process-footprint cap: decoder/driver allocations are separate).
        // Current documents are never discarded, even when they exceed it.
        self.editor.trim_image_cache_to(if self.tabs.is_empty() {
            0
        } else {
            64 * 1024 * 1024
        });
        // Last Saved owns a read-only, temporary view within the same raster budget.
        let mut snapshot = self
            .comparison
            .as_mut()
            .and_then(|c| c.saved.as_deref_mut());
        let mut total: usize = self
            .tabs
            .iter_mut()
            .chain(snapshot.as_deref_mut())
            .map(Tab::raster_storage)
            .sum();
        if total > CACHE_BUDGET {
            let mut candidates: Vec<_> = self
                .tabs
                .iter()
                .chain(snapshot.as_deref())
                .enumerate()
                .flat_map(|(i, t)| {
                    t.rasters
                        .iter()
                        .map(move |(k, r)| (r.used, i, Some(*k), k.page, r.bytes))
                        .chain(
                            t.stale
                                .iter()
                                .map(move |(page, r)| (r.used, i, None, *page, r.bytes)),
                        )
                })
                .collect();
            candidates.sort_by_key(|r| r.0);
            for (_, tab, key, page, bytes) in candidates {
                if total <= CACHE_BUDGET {
                    break;
                }
                let Some(tab) = self.tabs.get_mut(tab).or(snapshot.as_deref_mut()) else {
                    continue;
                };
                tab.raster_bytes = None;
                if let Some(key) = key {
                    tab.rasters.remove(&key);
                } else {
                    tab.stale.remove(&page);
                }
                total -= bytes;
            }
        }
        let mut retained: usize = self
            .tabs
            .iter()
            .filter_map(|t| t.session.as_ref())
            .map(|s| s.retained_bytes())
            .sum();
        if retained <= HISTORY_BUDGET {
            return;
        }
        // Retain the active document's most recent undo steps for as long as possible.
        let order = (0..self.tabs.len())
            .filter(|i| *i != self.active)
            .chain((self.active < self.tabs.len()).then_some(self.active));
        for i in order {
            if retained <= HISTORY_BUDGET {
                break;
            }
            if let Some(session) = &mut self.tabs[i].session {
                if !session.can_undo() && !session.can_redo() {
                    continue;
                }
                let before = session.retained_bytes();
                if before <= session.current_retained_bytes() {
                    continue;
                }
                session.trim_history_to_budget(before.saturating_sub(retained - HISTORY_BUDGET));
                retained = retained.saturating_sub(before - session.retained_bytes());
            }
        }
    }
}

// Always return the worker's completion event, even when a PDF or an
// artwork decoder panics. Otherwise the editor stays busy indefinitely.
fn background_result<T>(job: impl FnOnce() -> anyhow::Result<T>) -> anyhow::Result<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)).unwrap_or_else(|_| {
        Err(anyhow::anyhow!(
            "Processing stopped unexpectedly. Please try again."
        ))
    })
}

#[test]
fn worker_panics_become_normal_completion_errors() {
    assert!(background_result::<()>(|| panic!("worker test")).is_err());
    assert!(background_result::<()>(|| anyhow::bail!("failure")).is_err());
    assert_eq!(background_result(|| Ok(42)).unwrap(), 42);
}

impl eframe::App for Viewer {
    fn on_exit(&mut self, #[cfg(windows)] _gl: Option<&eframe::glow::Context>) {
        if std::thread::panicking() {
            return;
        }
        if self.exit_approved {
            for tab in &self.tabs {
                self.recovery.clear(tab.id);
            }
        }
        self.workspace.finish_launch();
    }

    #[cfg(windows)]
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        if self.software_renderer {
            theme::canvas().to_normalized_gamma_f32()
        } else {
            // Preserve the eframe 0.33 default on hardware adapters.
            Color32::from_rgba_unmultiplied(12, 12, 12, 180).to_normalized_gamma_f32()
        }
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        let mut timing = memory::FrameTiming::start();
        self.voice_tick(ctx);
        theme::sync(ctx.theme());
        touch_tools::observe(ctx);
        // An approval applies to the close we just requested. If the updater
        // or OS leaves us running, any later quit must prompt again.
        if !ctx.input(|i| i.viewport().close_requested()) {
            self.exit_approved = false;
        }
        self.tick += 1;
        #[cfg(target_os = "macos")]
        if let Some(menu) = self._native_menu.as_mut() {
            menu.recent_files(self.home.menu_items());
            menu.scripts(self.productivity.script_menu());
        }
        if let Some(menu) = &mut self._native_menu {
            let tab = self.tabs.get(self.active);
            let session = tab.and_then(|t| t.session.as_ref());
            let pending_text = tab.is_some_and(|tab| self.content.has_pending_text_change(tab.id));
            let placement =
                tab.is_some_and(|tab| self.content.placement_undo_owns_input(ctx, tab.id));
            menu.history_labels(
                if pending_text {
                    Some("text edit".into())
                } else {
                    session.and_then(|s| s.undo_label())
                },
                if pending_text {
                    None
                } else {
                    session.and_then(|s| s.redo_label())
                },
                ctx.wants_keyboard_input() && !placement,
            );
        }
        let arrivals = open_with::take(ctx);
        arrivals.activate(ctx);
        for path in arrivals.paths {
            self.open(path, ctx);
        }
        for action in arrivals.actions {
            self.shell_action(action, ctx);
        }
        self.content_events(ctx);
        self.table_tick(ctx);
        self.page_events(ctx);
        self.events(ctx);
        if !self.search || self.tabs.is_empty() {
            self.scoped_search.reset();
        }
        self.content
            .check_text_commit(self.tabs.get(self.active), self.editor.mode);
        self.content
            .check_image_drag(self.tabs.get(self.active), self.editor.mode);
        self.translation_tick(ctx);
        self.editor_events();
        self.digital_events(ctx);
        self.signature_events(ctx);
        self.shortcuts(ctx);
        self.zen_keys(ctx);
        self.compare_tick(ctx);
        if !self.home.visible
            && matches!(
                self.editor.mode,
                editing::Mode::Edit | editing::Mode::Draw | editing::Mode::Annotate
            )
        {
            self.inspect_content(ctx);
        }
        timing.end_stage("Input and events");
        self.editor.text_editing = false;
        self.sync_status_context();
        if let Some(action) = self.toolbar(ctx) {
            self.share_action(action, ctx, frame);
        }
        self.updates_window(ctx);
        let move_window = self.tab_controls.take_window_drag();
        #[cfg(target_os = "macos")]
        if let Some(drag) = &mut self.window_drag {
            drag.update(ctx, move_window);
        }
        #[cfg(not(target_os = "macos"))]
        if move_window {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        self.restore_reading_panels();
        let became_idle = self.prepare_memory(ctx, std::time::Instant::now());
        if !self.home.visible
            && self.comparison.is_none()
            && self.zen.is_none()
            && self.active_document_ready()
        {
            self.editor_tools(ctx);
            self.page_tools(ctx);
            self.content_tools(ctx);
            if !self.xfa_bar(ctx) {
                self.form_ribbon(ctx);
            }
            self.signature_bar(ctx);
            self.workbench_bar(ctx);
        }
        self.table_handoff(ctx);
        self.check_link_tool(ctx);
        self.sync_signature_panel();
        self.sync_status_context();
        self.recorder_bar(ctx);
        if let Some((status, true)) = &self.status {
            let status = status.clone();
            let mut dismiss = false;
            egui::TopBottomPanel::bottom("status")
                .frame(
                    egui::Frame::new()
                        .fill(theme::danger_soft())
                        .inner_margin(egui::Margin::symmetric(14, 3)),
                )
                .show(ctx, |ui| {
                    dismiss = ui::notice(ui, &status);
                });
            if dismiss {
                self.status = None;
            }
        }
        timing.end_stage("Toolbars");
        self.note_reader_requests(ctx);
        let digital_docked = self.digital_docked();
        if digital_docked && self.inspector {
            self.digital_window(ctx);
        }
        let translation_visible = !digital_docked
            && self.translation.open
            && self.inspector
            && self.zen.is_none()
            && self.comparison.is_none();
        if translation_visible {
            self.translation_panel(ctx);
        }
        if self.home.visible {
            self.home_screen(ctx);
            self.performance_window(ctx, frame.wgpu_render_state().map(|state| &state.device));
        } else if self.comparison.is_some() {
            self.compare_screen(ctx);
        } else if self.zen.is_some() {
            self.document(ctx);
            self.zen_overlay(ctx);
        } else if !self.active_document_ready() {
            self.document(ctx);
        } else if self.show_xfa(ctx) {
            // The reflowed form occupies the document area, including its own scroll view.
        } else if self.editor.mode == editing::Mode::Pages {
            if self.inspector && !translation_visible {
                self.organizer_panel(ctx);
            }
            self.page_overview(ctx);
        } else {
            if !digital_docked
                || !self.inspector
                || ctx.available_rect().width() > 650.
                || panels::Side::Left.floating(ctx)
            {
                self.sidebar(ctx);
            }
            if self.inspector && !translation_visible && !digital_docked && !self.xfa_forms_mode() {
                self.show_inspector(ctx);
            }
            self.document(ctx);
            if std::mem::take(&mut self.editor.reveal_label) {
                // A double-click explicitly requests editing even if a
                // floating Inspector was minimized or displaying another tool.
                self.inspector = true;
                self.translation.open = false;
                touch_tools::close_settings_panel(ctx);
                ctx.request_repaint();
            }
        }
        for tab in &mut self.tabs {
            if !tab.frame_rasters.is_empty() {
                tab.submit_rasters();
            }
        }
        self.flush_line_defaults(ctx);
        panels::apply_minimize(ctx, self);
        timing.end_stage("Page and panels");
        self.finish_new_text(ctx);
        if let Some(text) = content::context::take_translation_text(ctx) {
            self.translate_text(ctx, text, "Selected text".into());
        }
        self.form_events(ctx);
        self.form_dialogs(ctx);
        self.table_window(ctx);
        self.collection_manager(ctx);
        if let Some(next) =
            ctx.data_mut(|d| d.remove_temp::<usize>(egui::Id::new("table_next_cell")))
        {
            self.table_commit(ctx, Some(next), false, None);
        }
        self.password_prompt(ctx);
        self.protect_dialogs(ctx);
        self.shrink_dialog(ctx);
        self.sharing_dialog(ctx);
        self.link_dialog(ctx);
        self.link_window(ctx);
        self.watermark_dialog(ctx);
        self.nup_dialog(ctx);
        #[cfg(target_os = "windows")]
        self.print_preview_dialog(ctx);
        self.ocr_dialogs(ctx);
        self.document_properties_dialog(ctx);
        self.file_insert_dialog(ctx);
        self.compare_dialog(ctx);
        self.details_dialogs(ctx);
        self.page_dialogs(ctx);
        self.digital_events(ctx);
        self.touch_toolbar(ctx);
        self.editor_windows(ctx);
        if !digital_docked {
            self.digital_window(ctx);
        }
        self.background_window(ctx);
        self.image_region_window(ctx);
        self.workbench_windows(ctx);
        self.productivity_windows(ctx);
        self.header_footer_window(ctx);
        self.redaction_dialogs(ctx);
        self.signature_dialogs(ctx);
        self.close_dialog(ctx);
        self.recovery_tick(ctx);
        self.recovery_window(ctx);
        if self.accessible_text {
            let window = ui::window(ctx, "Accessible page text")
                .open(&mut self.accessible_text)
                .collapsible(false)
                .default_size(vec2(520., 420.));
            panels::utility(ctx, "page_text", window, |ui| {
                if let Some(tab) = self.tabs.get(self.active) {
                    ui.add(
                        egui::Label::new(format!("{} · Page {}", tab.name(), tab.page + 1))
                            .truncate(),
                    );
                    if let Some(text) = tab.text.get(tab.page).and_then(Option::as_ref) {
                        if text.text.trim().is_empty() {
                            ui.label("This page contains no extractable text.");
                        }
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                let mut value = text.text.as_str();
                                ui.add(
                                    egui::TextEdit::multiline(&mut value)
                                        .margin(ui::FIELD_MARGIN)
                                        .desired_width(f32::INFINITY)
                                        .desired_rows(18),
                                )
                                .widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::WidgetType::TextEdit,
                                        true,
                                        "Page text",
                                    )
                                });
                            });
                    } else {
                        ui.label("Page text is being indexed…");
                    }
                }
            });
        }
        timing.end_stage("Dialogs and recovery");
        self.remember_reading(ctx, self.exit_approved);
        self.update_tab_activity(ctx);
        self.remember_workspace(ctx);
        self.publish_shell_menu();
        self.workspace_window(ctx);
        self.review_window(ctx);
        self.health_window(ctx);
        self.navigation_editor_window(ctx);
        if became_idle {
            self.release_idle_memory(ctx);
        }
        self.trim_cache();
        if !ctx.input(|i| i.raw.hovered_files.is_empty()) {
            let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::new("drop"));
            let painter = ctx.layer_painter(layer);
            let rect = ctx.content_rect();
            painter.rect_filled(rect, 0.0, theme::paper().gamma_multiply(0.9));
            let zone = rect.shrink(24.);
            painter.rect_filled(zone, 22, theme::accent().gamma_multiply(0.06));
            home::dashed_outline(
                &painter,
                zone,
                22.,
                Stroke::new(2., theme::accent().gamma_multiply(0.7)),
            );
            let tile = Rect::from_center_size(zone.center() - vec2(0., 36.), vec2(72., 72.));
            ui::badge(
                &painter,
                tile,
                Icon::Import,
                ui::Fill::Brand,
                Color32::WHITE,
            );
            painter.text(
                zone.center() + vec2(0., 34.),
                egui::Align2::CENTER_CENTER,
                "Drop files to insert",
                ui::font(ctx, ui::STRONG, 22.),
                theme::ink(),
            );
            painter.text(
                zone.center() + vec2(0., 62.),
                egui::Align2::CENTER_CENTER,
                "PDFs, images, text and documents",
                FontId::proportional(13.5),
                theme::muted(),
            );
        }
        timing.end_stage("Workspace and caches");
        timing.finish(&mut self.memory.delays);
    }
    #[cfg(target_os = "windows")]
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        wheel::adapt_input(ctx, raw_input);
    }
    #[cfg(target_os = "macos")]
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        if let Some(touch) = &mut self.mac_touch {
            touch.append_input(ctx, raw_input);
        }
    }
}

/// Mouse clicks open the file chooser. Touch opens the attached file menu.
fn toolbar_file_button(
    ui: &mut egui::Ui,
    can_save: bool,
    recent: &[recent_menu::Recent],
) -> Option<recent_menu::Action> {
    let response = ui.add(ActionButton::new(Icon::Open, "Open…").compact());
    let id = response.id.with("toolbar_file_actions");
    let block_id = id.with("hover_blocked");
    let mut blocked = ui
        .ctx()
        .data(|data| data.get_temp::<bool>(block_id))
        .unwrap_or(false);
    if !response.hovered() {
        blocked = false;
    }
    let tapped = ui::touch_tapped(&response);
    if response.clicked() && !tapped {
        ui.ctx().data_mut(|data| data.insert_temp(block_id, true));
        egui::Popup::close_id(ui.ctx(), id);
        return Some(recent_menu::Action::Command("open"));
    }
    ui.ctx()
        .data_mut(|data| data.insert_temp(block_id, blocked));
    let popup_rect = ui
        .ctx()
        .data(|data| data.get_temp::<Rect>(id.with("bounds")));
    let recent_rect = ui
        .ctx()
        .data(|data| data.get_temp::<Rect>(id.with("recent_bounds")));
    let open = ui::hover_or_tap_menu(&response, id, blocked, tapped, |point| {
        response.rect.expand(5.).contains(point)
            || popup_rect.is_some_and(|rect| rect.expand(5.).contains(point))
            || recent_rect.is_some_and(|rect| rect.expand(5.).contains(point))
    });
    let mut chosen = None;
    let popup = egui::Popup::new(id, ui.ctx().clone(), &response, ui.layer_id())
        .kind(egui::PopupKind::Menu)
        .layout(egui::Layout::top_down_justified(egui::Align::Min))
        .style(egui::containers::menu::menu_style)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .gap(0.)
        .open_memory(open)
        .show(|ui| {
            ui::menu_spacing(ui);
            let choices = [
                ("open", "Open…", true),
                ("new", "New Blank PDF", true),
                ("save", "Save", can_save),
                ("save_as", "Save As…", can_save),
                ("save_all", "Save All", can_save),
            ];
            let width = ui::menu_width(
                ui,
                choices
                    .iter()
                    .map(|&(id, label, _)| (label, command::shortcut(id))),
            );
            for (command, label, enabled) in choices {
                if ui
                    .add_enabled(
                        enabled,
                        ui::MenuItem::new(command::icon(command), label)
                            .shortcut(command::shortcut(command))
                            .width(width),
                    )
                    .clicked()
                {
                    chosen = Some(recent_menu::Action::Command(command));
                    ui.close();
                }
                if command == "open" {
                    let (recent_choice, bounds) = recent_menu::submenu(ui, recent, width);
                    ui.ctx().data_mut(|data| {
                        if let Some(bounds) = bounds {
                            data.insert_temp(id.with("recent_bounds"), bounds);
                        } else {
                            data.remove::<Rect>(id.with("recent_bounds"));
                        }
                    });
                    if recent_choice.is_some() {
                        chosen = recent_choice;
                    }
                }
                if command == "new" {
                    ui.separator();
                }
            }
        });
    if chosen.is_some() {
        ui.ctx().data_mut(|data| data.insert_temp(block_id, true));
        egui::Popup::close_id(ui.ctx(), id);
    }
    if let Some(popup) = popup {
        ui.ctx()
            .data_mut(|data| data.insert_temp(id.with("bounds"), popup.response.rect));
    }
    chosen
}

#[cfg(test)]
mod tests {
    mod dialogs;
    mod reliability;
    use super::*;
    use eframe::App;
    use std::time::{Duration, Instant};

    fn frame(app: &mut Viewer, ctx: &egui::Context, events: Vec<egui::Event>) {
        let _ = desktop_output(app, ctx, events);
    }
    fn desktop_output(
        app: &mut Viewer,
        ctx: &egui::Context,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let modifiers = events
            .iter()
            .find_map(|event| {
                if let egui::Event::Key { modifiers, .. } = event {
                    Some(*modifiers)
                } else {
                    None
                }
            })
            .unwrap_or_default();
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1100.0, 760.0))),
            events,
            modifiers,
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            app.update(ctx, &mut eframe::Frame::_new_kittest())
        })
    }
    pub(super) fn open_edit_insert(app: &mut Viewer, ctx: &egui::Context) -> egui::FullOutput {
        for _ in 0..3 {
            frame(app, ctx, vec![]);
        }
        let insert = test_button_center(&desktop_output(app, ctx, vec![]), "Insert");
        for pressed in [true, false] {
            frame(app, ctx, click_event(insert, pressed));
        }
        for _ in 0..3 {
            frame(app, ctx, vec![]);
        }
        desktop_output(app, ctx, vec![])
    }
    pub(super) fn key(key: egui::Key, modifiers: egui::Modifiers) -> Vec<egui::Event> {
        vec![
            egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            },
            egui::Event::Key {
                key,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers,
            },
        ]
    }
    fn until(app: &mut Viewer, ctx: &egui::Context, ready: impl Fn(&Viewer) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(15);
        while !ready(app) {
            assert!(
                Instant::now() < deadline,
                "Desktop event loop did not reach the expected state"
            );
            frame(app, ctx, vec![]);
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn unconfirmed_replacement_keeps_recovery_and_allows_a_checked_retry() {
        use mypdf_milestone0::{annotations, convert, file_save};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("working.pdf");
        let original = convert::blank(400., 600.).unwrap();
        let before = file_save::write(&path, &original, None).unwrap();
        let ctx = egui::Context::default();
        let mut app = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            vec![path.clone()],
        );
        until(&mut app, &ctx, |a| a.tabs[0].session.is_some());
        let id = app.tabs[0].id;
        let session = app.tabs[0].session.as_mut().unwrap();
        session
            .commit(vec![annotations::Annotation::new(
                0,
                [20., 20., 60., 60.],
                annotations::Kind::Rectangle,
                Default::default(),
            )])
            .unwrap();
        let edited = session.snapshot_bytes().unwrap();
        let published = file_save::write(&path, &edited, Some(before)).unwrap();
        assert_ne!(before, published);
        app.recovery_tick(&ctx);
        app.saving_tab = Some(id);
        app.close_after_save = Some(Some(id));
        let error = anyhow::anyhow!("simulated failure").context(file_save::DirectorySyncFailed);
        app.save_tx
            .send(Err(SaveFailure {
                message: SaveFailure::describe(error),
                replaced: Some((id, Some(published))),
            }))
            .unwrap();
        app.events(&ctx);
        let (message, failed) = app.status.as_ref().unwrap();
        assert!(*failed && message.contains("Save As") && !message.contains("preserved"));
        assert!(app.close_after_save.is_none() && app.recovery_tracks(id));
        let tab = &mut app.tabs[0];
        assert_eq!(tab.disk_fingerprint, Some(published));
        let session = tab.session.as_mut().unwrap();
        assert!(session.dirty());
        session.undo();
        assert!(session.dirty(), "the original might no longer be on disk");
        app.action("save", &ctx);
        until(&mut app, &ctx, |a| a.saving_tab.is_none());
        assert!(
            !app.tabs[0].session.as_ref().unwrap().dirty(),
            "{:?}",
            app.status
        );
        assert_eq!(std::fs::read(&path).unwrap(), original);
        assert!(!app.recovery_tracks(id));
    }

    #[test]
    fn document_properties_changes_follow_save_and_undo_history() {
        use mypdf_milestone0::properties::{self, Metadata};
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.new_blank(&ctx);
        until(&mut app, &ctx, |a| a.tabs[0].session.is_some());
        let original = app.tabs[0].session.as_ref().unwrap().source.clone();
        app.action("document_properties", &ctx);
        assert!(app.document_properties.is_some());
        app.document_properties = None;
        let metadata = Metadata {
            fields: [
                "Updated title",
                "Çağrı",
                "Subject",
                "review",
                "Creator",
                "Producer",
            ]
            .map(str::to_string),
        };
        app.content_change(&ctx, content::Edit::Metadata(metadata.clone()));
        until(&mut app, &ctx, |a| !a.content.busy);
        let session = app.tabs[0].session.as_ref().unwrap();
        assert_eq!(
            properties::read(&session.source).unwrap().metadata,
            metadata
        );
        assert!(session.dirty());
        assert_eq!(
            session.undo_label().as_deref(),
            Some("Edit document properties")
        );
        let saved =
            mypdf_milestone0::annotations::export(&session.source, &session.annotations).unwrap();
        assert_eq!(properties::read(&saved).unwrap().metadata, metadata);
        app.editor_undo(false);
        assert_eq!(app.tabs[0].session.as_ref().unwrap().source, original);
        app.editor_undo(true);
        assert_eq!(
            properties::read(&app.tabs[0].session.as_ref().unwrap().source)
                .unwrap()
                .metadata,
            metadata
        );
    }

    #[test]
    fn clicks_select_drawings_and_clear_on_empty_page_or_surrounding_canvas() {
        use mypdf_milestone0::annotations::{Annotation, Kind, Style};
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.new_blank(&ctx);
        until(&mut app, &ctx, |a| a.tabs[0].session.is_some());
        app.editor.mode = editing::Mode::Draw;
        app.inspector = true;
        let line = Annotation::new(
            0,
            [100., 100., 280., 260.],
            Kind::Line {
                start: [0., 1.],
                end: [1., 0.],
                arrow: false,
            },
            Style::default(),
        );
        let ellipse = Annotation::new(0, [310., 100., 430., 220.], Kind::Ellipse, Style::default());
        app.tabs[0]
            .session
            .as_mut()
            .unwrap()
            .commit(vec![line.clone(), ellipse.clone()])
            .unwrap();
        let revision = app.tabs[0].session.as_ref().unwrap().revision();
        app.tabs[0].selected_annotation = Some(line.id.clone());
        for _ in 0..3 {
            frame(&mut app, &ctx, vec![]);
        }
        let page = |app: &Viewer| {
            ctx.read_response(egui::Id::new((app.tabs[0].id, 0_usize, "page_actions")))
                .unwrap()
                .rect
        };
        let click = |app: &mut Viewer, p: egui::Pos2| {
            for pressed in [true, false] {
                frame(
                    app,
                    &ctx,
                    vec![
                        egui::Event::PointerMoved(p),
                        egui::Event::PointerButton {
                            pos: p,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                );
            }
        };
        for tool in [
            editing::Tool::Line,
            editing::Tool::Arrow,
            editing::Tool::Rectangle,
            editing::Tool::Pen,
            editing::Tool::Select,
        ] {
            app.editor.select_tool(tool);
            // A tool change can reflow its inspector controls. Measure the
            // page only after that layout, so this checks deselection alone.
            for _ in 0..3 {
                frame(&mut app, &ctx, vec![]);
            }
            let rect = page(&app);
            let scale = app.tabs[0].scale;
            click(&mut app, rect.min + vec2(110., 110.) * scale);
            assert!(
                app.tabs[0].selected_annotation.is_none(),
                "empty space inside a diagonal line's bounding box must deselect"
            );
            assert!(app.editor.draft.is_none());
            frame(&mut app, &ctx, vec![]);
            assert!(
                (page(&app).width() - rect.width()).abs() < 1.,
                "deselection must not resize the page: {:?} old={rect:?} new={:?} scale={} layout={:?}",
                std::mem::discriminant(&tool),
                page(&app),
                app.tabs[0].scale,
                app.tabs[0].document_view
            );
            click(&mut app, rect.min + vec2(190., 180.) * scale);
            assert_eq!(
                app.tabs[0].selected_annotation.as_deref(),
                Some(line.id.as_str())
            );
            let gray = rect.min + vec2(-reading::GUTTER / 2., 70.);
            click(&mut app, gray);
            assert!(
                app.tabs[0].selected_annotation.is_none(),
                "gray page surround clears selection too"
            );
            let rect = page(&app);
            click(&mut app, rect.min + vec2(370., 160.) * scale);
            assert_eq!(
                app.tabs[0].selected_annotation.as_deref(),
                Some(ellipse.id.as_str())
            );
            click(&mut app, rect.min + vec2(312., 102.) * scale);
            assert_eq!(
                app.tabs[0].selected_annotation.as_deref(),
                Some(ellipse.id.as_str()),
                "the visible corner handle retains selection even outside the ellipse"
            );
            click(&mut app, rect.min + vec2(310., 120.) * scale);
            assert!(
                app.tabs[0].selected_annotation.is_none(),
                "empty space away from the ellipse and its handles clears selection"
            );
        }
        assert_eq!(
            app.tabs[0].session.as_ref().unwrap().revision(),
            revision,
            "selection never edits document contents"
        );
    }

    #[test]
    fn drawing_inspector_updates_on_each_frame_and_groups_slider_undo() {
        use mypdf_milestone0::annotations::{Annotation, Kind, StrokeStyle, Style};
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.new_blank(&ctx);
        until(&mut app, &ctx, |a| a.tabs[0].session.is_some());
        app.editor.mode = editing::Mode::Draw;
        app.inspector = true;
        let kinds = [
            Kind::Rectangle,
            Kind::Ellipse,
            Kind::Line {
                start: [0., 0.],
                end: [1., 1.],
                arrow: true,
            },
            Kind::DoubleArrow {
                start: [0., 0.],
                end: [1., 1.],
            },
            Kind::Polygon {
                points: vec![[0., 0.], [1., 0.], [0.5, 1.]],
                closed: true,
            },
            Kind::Ink {
                strokes: vec![vec![[0., 0.], [1., 1.]]],
            },
            Kind::Svg {
                source: mypdf_milestone0::svg::DEFAULT.into(),
                tint: false,
            },
        ];
        let bounds = |app: &mut Viewer, label: &str, last: bool| {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1100., 760.))),
                    ..Default::default()
                },
                |ctx| app.update(ctx, &mut eframe::Frame::_new_kittest()),
            );
            let nodes = output.platform_output.accesskit_update.unwrap().nodes;
            assert!(
                !nodes
                    .iter()
                    .any(|(_, n)| matches!(n.label(), Some("Apply" | "Reset")))
            );
            let matches: Vec<_> = nodes
                .iter()
                .filter(|(_, n)| n.label() == Some(label))
                .collect();
            let node = if last {
                matches.last()
            } else {
                matches.first()
            }
            .unwrap_or_else(|| panic!("missing {label}"));
            let r = node.1.bounds().unwrap();
            Rect::from_min_max(
                pos2(r.x0 as f32, r.y0 as f32),
                pos2(r.x1 as f32, r.y1 as f32),
            )
        };
        let pointer = |p, pressed| egui::Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let click = |app: &mut Viewer, p| {
            for pressed in [true, false] {
                frame(
                    app,
                    &ctx,
                    vec![egui::Event::PointerMoved(p), pointer(p, pressed)],
                );
            }
        };
        for kind in kinds {
            let mark = Annotation::new(0, [100., 100., 250., 200.], kind, Style::default());
            app.tabs[0]
                .session
                .as_mut()
                .unwrap()
                .commit(vec![mark.clone()])
                .unwrap();
            app.tabs[0].selected_annotation = Some(mark.id.clone());
            app.editor.draft = None;
            for _ in 0..3 {
                frame(&mut app, &ctx, vec![]);
            }
            let blue = bounds(&mut app, "Blue color", false).center();
            click(&mut app, blue);
            assert_eq!(
                app.tabs[0].session.as_ref().unwrap().annotations[0]
                    .style
                    .color,
                [0.15, 0.49, 0.85]
            );
            if !matches!(mark.kind, Kind::Svg { .. }) {
                for style in StrokeStyle::ALL {
                    let button =
                        bounds(&mut app, &format!("{} stroke style", style.label()), false)
                            .center();
                    click(&mut app, button);
                    assert_eq!(
                        app.tabs[0].session.as_ref().unwrap().annotations[0]
                            .style
                            .stroke,
                        style
                    );
                }
            }
            let before = app.tabs[0].session.as_ref().unwrap().annotations[0].clone();
            let slider = bounds(&mut app, "Opacity", true);
            let at =
                |fraction: f32| pos2(slider.left() + slider.width() * fraction, slider.center().y);
            frame(
                &mut app,
                &ctx,
                vec![egui::Event::PointerMoved(at(0.85)), pointer(at(0.85), true)],
            );
            let mut last_opacity = 1.;
            for fraction in [0.7, 0.5, 0.3] {
                frame(
                    &mut app,
                    &ctx,
                    vec![egui::Event::PointerMoved(at(fraction))],
                );
                let s = app.tabs[0].session.as_ref().unwrap();
                assert!(
                    s.annotations[0].style.opacity < last_opacity,
                    "opacity must change before mouse release"
                );
                last_opacity = s.annotations[0].style.opacity;
                assert!(s.dirty());
            }
            frame(&mut app, &ctx, vec![pointer(at(0.3), false)]);
            let after = app.tabs[0].session.as_ref().unwrap().annotations[0].clone();
            app.editor_undo(false);
            assert_eq!(
                app.tabs[0].session.as_ref().unwrap().annotations[0],
                before,
                "one Undo reverses the entire slider gesture"
            );
            app.editor_undo(true);
            assert_eq!(app.tabs[0].session.as_ref().unwrap().annotations[0], after);
            let saved = app.tabs[0]
                .session
                .as_ref()
                .unwrap()
                .snapshot_bytes()
                .unwrap();
            assert_eq!(
                mypdf_milestone0::annotations::load(&lopdf::Document::load_mem(&saved).unwrap()),
                vec![after]
            );
        }
    }

    #[test]
    fn main_ribbon_offers_signing_tab() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.new_blank(&ctx);
        until(&mut app, &ctx, |a| a.tabs[0].session.is_some());
        for mode in [
            editing::Mode::Read,
            editing::Mode::Annotate,
            editing::Mode::Edit,
            editing::Mode::Draw,
        ] {
            app.editor.mode = mode;
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1100., 760.))),
                    ..Default::default()
                },
                |ctx| app.update(ctx, &mut eframe::Frame::_new_kittest()),
            );
            assert!(
                output
                    .platform_output
                    .accesskit_update
                    .unwrap()
                    .nodes
                    .iter()
                    .any(|(_, n)| n.label() == Some("Sign")),
                "{mode:?}"
            );
        }
    }
    #[test]
    fn home_to_add_text_types_in_place_and_reopens_saved_pdf() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.new_blank(&ctx);
        until(&mut app, &ctx, |a| a.tabs[0].session.is_some());
        app.editor.mode = editing::Mode::Edit;
        let menu = open_edit_insert(&mut app, &ctx);
        let button = test_button_center(&menu, "Text");
        let click = |app: &mut Viewer, p| {
            for pressed in [true, false] {
                frame(app, &ctx, click_event(p, pressed));
            }
        };
        click(&mut app, button);
        for _ in 0..3 {
            frame(&mut app, &ctx, vec![]);
        }
        let page = ctx
            .read_response(egui::Id::new((
                app.tabs[0].id,
                0_usize,
                "text_page_background",
            )))
            .unwrap()
            .rect;
        let point = page.min + vec2(80., 100.);
        click(&mut app, point);
        // Inspection may resolve the click asynchronously. Observe placement
        // directly: egui's read_response can surrender focus on the click frame.
        let text_id = egui::Id::new((app.tabs[0].id, 0_usize, "inline_new_text"));
        until(&mut app, &ctx, |app| app.content.text_editor_active());
        assert!(
            ctx.memory(|m| m.has_focus(text_id)),
            "Placement must focus the on-page editor"
        );
        frame(
            &mut app,
            &ctx,
            vec![egui::Event::Text("Typed in place on this page".into())],
        );
        assert!(
            ctx.memory(|m| m.has_focus(text_id)),
            "Typing must focus the on-page editor"
        );
        let text_box = ctx.read_response(text_id).unwrap().rect;
        assert!(
            (text_box.left() - point.x).abs() < 1.
                && (ctx.data(|data| data
                    .get_temp::<f32>(egui::Id::new("new_text_first_line_center"))
                    .unwrap())
                    - point.y)
                    .abs()
                    < 2.,
            "The first text line must be centered at the clicked point"
        );
        app.show_home();
        assert!(app.home.visible && app.tabs.len() == 1);
        frame(&mut app, &ctx, vec![]);
        app.home.visible = false;
        for _ in 0..3 {
            frame(&mut app, &ctx, vec![]);
        }
        frame(
            &mut app,
            &ctx,
            key(egui::Key::Enter, egui::Modifiers::COMMAND),
        );
        until(&mut app, &ctx, |a| {
            !a.content.busy && a.tabs[0].session.as_ref().unwrap().revision() > 0
        });
        let saved = app.tabs[0]
            .session
            .as_ref()
            .unwrap()
            .snapshot_bytes()
            .unwrap();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("In-place text.pdf");
        viewer::save_copy(&path, &saved).unwrap();
        app.open(path, &ctx);
        until(&mut app, &ctx, |a| a.tabs[1].index_done);
        assert!(
            app.tabs[1].text[0]
                .as_ref()
                .unwrap()
                .text
                .contains("Typed in place on this page")
        );
        assert!(!app.tabs[1].session.as_ref().unwrap().dirty());
    }

    #[test]
    fn text_and_secondary_toolbar_clicks_keep_the_page_still() {
        for (mode, button) in [
            (editing::Mode::Edit, None),
            (editing::Mode::Edit, Some("Text")),
            (editing::Mode::Draw, Some("Polyline")),
        ] {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
            let source = mypdf_milestone0::content::add_text(
                &mypdf_milestone0::convert::blank(595., 1000.).unwrap(),
                1,
                "Edit here",
                [75., 490., 180., 40.],
                16.,
                [0.; 3],
            )
            .unwrap();
            app.open_memory(PathBuf::from("Text editing viewport.pdf"), source, &ctx);
            until(&mut app, &ctx, |a| a.tabs[0].session.is_some());
            app.editor.mode = mode;
            app.inspector = false;
            app.sidebar = false;
            app.action("fit_width", &ctx);
            app.tabs[0].jump = Some((0, Some(370.)));
            until(&mut app, &ctx, |a| a.content.inspection.is_some());
            for _ in 0..3 {
                frame(&mut app, &ctx, vec![]);
            }
            let page_y = |app: &Viewer| {
                let tab = &app.tabs[0];
                let (view, offset, _) = tab.document_view.unwrap();
                view.top() + tab.document_layout.as_ref().unwrap().rects[0].top() - offset.y
            };
            let start = page_y(&app);
            let scale = app.tabs[0].scale;
            let point = if let Some(label) = button {
                let output = if mode == editing::Mode::Edit {
                    let menu = open_edit_insert(&mut app, &ctx);
                    assert!(
                        (page_y(&app) - start).abs() < 1.,
                        "Opening Insert moved the page"
                    );
                    assert_eq!(app.tabs[0].scale, scale);
                    menu
                } else {
                    desktop_output(&mut app, &ctx, vec![])
                };
                test_button_center(&output, label)
            } else {
                ctx.read_response(egui::Id::new((
                    app.tabs[0].id,
                    0_usize,
                    "existing_text",
                    0_usize,
                )))
                .unwrap()
                .rect
                .center()
            };
            for pressed in [true, false] {
                frame(&mut app, &ctx, click_event(point, pressed));
            }
            for _ in 0..4 {
                frame(&mut app, &ctx, vec![]);
            }
            assert!(
                app.inspector,
                "the click should open its inspector: {mode:?} {button:?}"
            );
            match button {
                None => assert_eq!(app.content.existing_text(), Some("Edit here")),
                Some("Text") => assert!(app.content.add_target.is_some()),
                _ => assert!(app.editor.tool == editing::Tool::Polyline),
            }
            assert_eq!(app.tabs[0].scale, scale, "{mode:?} {button:?}");
            assert!(
                (page_y(&app) - start).abs() < 1.,
                "{mode:?} {button:?}: page moved from {start} to {}",
                page_y(&app)
            );
        }
    }

    #[test]
    fn pinch_zoom_is_anchored_and_only_changes_the_document() {
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.new_blank(&ctx);
        until(&mut app, &ctx, |a| a.tabs[0].session.is_some());
        app.action("actual", &ctx);
        for _ in 0..3 {
            frame(&mut app, &ctx, vec![]);
        }
        let (view, offset, width) = app.tabs[0].document_view.unwrap();
        let pointer = view.center();
        let page = app.tabs[0].pages[0];
        let before = vec2(
            offset.x + pointer.x - view.min.x - (width - page.width) / 2.,
            offset.y + pointer.y - view.min.y - 24.,
        );
        let ui_zoom = ctx.zoom_factor();
        frame(
            &mut app,
            &ctx,
            vec![egui::Event::PointerMoved(pointer), egui::Event::Zoom(1.5)],
        );
        assert_eq!(app.tabs[0].scale, 1.5);
        assert_eq!(ctx.zoom_factor(), ui_zoom);
        let (after_view, after_offset, after_width) = app.tabs[0].document_view.unwrap();
        let after = vec2(
            (after_offset.x + pointer.x - after_view.min.x - (after_width - page.width * 1.5) / 2.)
                / 1.5,
            (after_offset.y + pointer.y - after_view.min.y - 24.) / 1.5,
        );
        assert!(
            (before - after).length() < 1.,
            "anchor moved: {before:?} -> {after:?}"
        );
        frame(
            &mut app,
            &ctx,
            vec![
                egui::Event::PointerMoved(pos2(10., 10.)),
                egui::Event::Zoom(2.),
            ],
        );
        assert_eq!(app.tabs[0].scale, 1.5);
        frame(
            &mut app,
            &ctx,
            vec![egui::Event::PointerMoved(pointer), egui::Event::Zoom(0.5)],
        );
        assert_eq!(app.tabs[0].scale, 0.75);
    }

    #[test]
    fn desktop_event_loop_search_navigation_tabs_and_error_recovery() {
        let temp = tempfile::tempdir().unwrap();
        let first = temp.path().join("original.pdf");
        let second = temp.path().join("edited.pdf");
        let bytes = mypdf_milestone0::document::fixture(
            &mypdf_milestone0::document::default_font().unwrap(),
        )
        .unwrap();
        std::fs::write(&first, &bytes).unwrap();
        std::fs::write(&second, &bytes).unwrap();
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = Viewer::new(&cc, vec![first.clone(), second]);
        until(&mut app, &ctx, |a| {
            a.tabs.iter().all(|t| t.index_done) && !a.tabs[1].rasters.is_empty()
        });
        assert_eq!(app.tabs.len(), 2);
        assert!(app.tabs.iter().all(|tab| tab.search_worker.is_none()));
        assert_eq!(app.active, 1);
        app.action("actual", &ctx);
        frame(&mut app, &ctx, vec![]);
        assert_eq!(app.tabs[1].scale, 1.0);
        app.action("find", &ctx);
        frame(&mut app, &ctx, vec![]);
        frame(&mut app, &ctx, vec![egui::Event::Text("sözleşme".into())]);
        until(&mut app, &ctx, |a| a.tabs[1].hits.len() == 2);
        assert!(app.tabs[0].search_worker.is_none());
        assert!(app.tabs[1].search_worker.is_some());
        let (menu_tx, menu_rx) = mpsc::channel();
        app.menu_events = menu_rx;
        menu_tx.send("select_all".into()).unwrap();
        frame(&mut app, &ctx, vec![]);
        frame(&mut app, &ctx, vec![egui::Event::Text("sözleşme".into())]);
        assert_eq!(
            app.tabs[1].query, "sözleşme",
            "Native Select All must reach egui text fields"
        );
        assert_eq!(app.tabs[1].query, "sözleşme");
        until(&mut app, &ctx, |a| {
            !a.tabs[1].search_dirty && !a.tabs[1].searching && a.tabs[1].hits.len() == 2
        });
        assert_eq!(app.tabs[1].hit, 0);
        frame(&mut app, &ctx, key(egui::Key::Enter, egui::Modifiers::NONE));
        assert_eq!(
            app.tabs[1].hit, 1,
            "Enter must navigate even when TextEdit surrenders focus"
        );
        assert_eq!(app.tabs[1].page, 1);
        frame(
            &mut app,
            &ctx,
            key(egui::Key::Enter, egui::Modifiers::SHIFT),
        );
        assert_eq!(app.tabs[1].hit, 0);
        frame(&mut app, &ctx, key(egui::Key::Tab, egui::Modifiers::CTRL));
        assert_eq!(app.active, 0);
        assert_eq!(app.tabs[0].query, "");
        assert!(app.tabs[0].zoom == Zoom::Width);
        frame(&mut app, &ctx, key(egui::Key::Tab, egui::Modifiers::CTRL));
        assert_eq!(app.active, 1);
        assert_eq!(app.tabs[1].query, "sözleşme");
        assert_eq!(app.tabs[1].scale, 1.0);
        let tab = &mut app.tabs[1];
        tab.query.clear();
        tab.search_dirty = true;
        tab.search(&ctx);
        assert!(tab.search_worker.is_none());
        assert!(tab.hits.is_empty() && !tab.searching);
        app.open(first, &ctx);
        assert_eq!(app.tabs.len(), 2);
        assert_eq!(app.active, 0);
        let invalid = temp.path().join("invalid.pdf");
        std::fs::write(&invalid, b"invalid PDF").unwrap();
        app.open(invalid, &ctx);
        until(&mut app, &ctx, |a| a.tabs[2].error.is_some());
        assert!(app.tabs[0].bytes.is_some() && app.tabs[1].bytes.is_some());
        app.close(2);
        assert_eq!(app.tabs.len(), 2);
    }
    #[test]
    fn editing_canvas_keeps_drag_gestures_when_the_page_overflows_the_scroll_viewport() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("scroll-canvas.pdf");
        std::fs::write(
            &path,
            mypdf_milestone0::document::fixture(
                &mypdf_milestone0::document::default_font().unwrap(),
            )
            .unwrap(),
        )
        .unwrap();
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = Viewer::new(&cc, vec![path]);
        until(&mut app, &ctx, |a| a.tabs[0].index_done);
        app.action("actual", &ctx);
        app.editor.mode = editing::Mode::Annotate;
        app.editor.select_tool(editing::Tool::Rectangle);
        frame(&mut app, &ctx, vec![]);
        frame(&mut app, &ctx, vec![]);
        frame(&mut app, &ctx, vec![]);
        let rect = ctx
            .read_response(egui::Id::new((app.tabs[0].id, 0_usize, "page_actions")))
            .unwrap()
            .rect;
        let start = rect.min + vec2(150.0, 250.0);
        let end = rect.min + vec2(300.0, 320.0);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(
            &mut app,
            &ctx,
            vec![egui::Event::PointerMoved(start), button(start, true)],
        );
        frame(
            &mut app,
            &ctx,
            vec![egui::Event::PointerMoved(start + vec2(20.0, 20.0))],
        );
        frame(&mut app, &ctx, vec![egui::Event::PointerMoved(end)]);
        frame(&mut app, &ctx, vec![button(end, false)]);
        let session = app.tabs[0].session.as_ref().unwrap();
        assert_eq!(
            session.annotations.len(),
            1,
            "The viewer scroll area must not capture annotation drags"
        );
        assert_eq!(session.revision(), 1, "A gesture must commit once");
        assert_eq!(session.annotations[0].rect, [150.0, 250.0, 300.0, 320.0]);
    }
    #[test]
    fn organizer_drag_transactions_reload_search_and_share_annotation_undo() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("pages.pdf");
        let original = mypdf_milestone0::document::fixture(
            &mypdf_milestone0::document::default_font().unwrap(),
        )
        .unwrap();
        std::fs::write(&path, &original).unwrap();
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = Viewer::new(&cc, vec![path.clone()]);
        until(&mut app, &ctx, |a| a.tabs[0].index_done);
        let annotation = mypdf_milestone0::annotations::Annotation::new(
            0,
            [60.0, 70.0, 180.0, 100.0],
            mypdf_milestone0::annotations::Kind::Rectangle,
            Default::default(),
        );
        app.tabs[0]
            .session
            .as_mut()
            .unwrap()
            .commit(vec![annotation])
            .unwrap();
        app.editor.mode = editing::Mode::Pages;
        frame(&mut app, &ctx, vec![]);
        frame(&mut app, &ctx, vec![]);
        let first = ctx
            .read_response(egui::Id::new((app.tabs[0].id, 0_usize, "organizer_page")))
            .unwrap()
            .rect;
        let second = ctx
            .read_response(egui::Id::new((app.tabs[0].id, 1_usize, "organizer_page")))
            .unwrap()
            .rect;
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        let target = second.center() + vec2(20.0, 0.0);
        frame(
            &mut app,
            &ctx,
            vec![
                egui::Event::PointerMoved(first.center()),
                button(first.center(), true),
                egui::Event::PointerMoved(target),
                button(target, false),
            ],
        );
        until(&mut app, &ctx, |a| {
            !a.organizer.busy
                && a.tabs[0].index_done
                && a.tabs[0].session.as_ref().unwrap().revision() == 2
        });
        assert_eq!(app.tabs[0].session.as_ref().unwrap().annotations[0].page, 1);
        assert_eq!(std::fs::read(&path).unwrap(), original);
        app.editor_undo(false);
        frame(&mut app, &ctx, vec![]);
        until(&mut app, &ctx, |a| a.tabs[0].index_done);
        assert_eq!(app.tabs[0].session.as_ref().unwrap().annotations[0].page, 0);
        app.editor_undo(true);
        frame(&mut app, &ctx, vec![]);
        until(&mut app, &ctx, |a| a.tabs[0].index_done);
        app.page_change(
            &ctx,
            mypdf_milestone0::pages::Operation::Crop {
                pages: vec![1],
                margins: [18.0; 4],
            },
        );
        until(&mut app, &ctx, |a| {
            !a.organizer.busy
                && a.tabs[0].index_done
                && a.tabs[0].session.as_ref().unwrap().revision() == 3
        });
        let result = app.tabs[0]
            .session
            .as_ref()
            .unwrap()
            .snapshot_bytes()
            .unwrap();
        let output = temp.path().join("organized.pdf");
        mypdf_milestone0::write_new(&output, &result).unwrap();
        app.open(output, &ctx);
        until(&mut app, &ctx, |a| a.tabs[1].index_done);
        assert_eq!(app.tabs[1].session.as_ref().unwrap().annotations[0].page, 1);
        assert!(!app.tabs[1].session.as_ref().unwrap().dirty());
        assert_eq!(app.tabs[0].pages[1].width, app.tabs[1].pages[1].width);
    }
    #[test]
    fn content_transactions_refresh_search_undo_and_safe_copy() {
        use mypdf_milestone0::{content as core, document};
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("source.pdf");
        let original = document::fixture(&document::default_font().unwrap()).unwrap();
        std::fs::write(&path, &original).unwrap();
        let ctx = egui::Context::default();
        let mut app = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            vec![path.clone()],
        );
        until(&mut app, &ctx, |a| a.tabs[0].index_done);
        app.editor.mode = editing::Mode::Edit;
        let (ordinal, run) = document::text_runs(&original, 1)
            .unwrap()
            .into_iter()
            .enumerate()
            .find(|(_, r)| r.text == document::ORIGINAL)
            .unwrap();
        app.content_change(
            &ctx,
            content::Edit::Text {
                page: 1,
                ordinal,
                original: run.text,
                replacement: document::REPLACEMENT.into(),
            },
        );
        until(&mut app, &ctx, |a| {
            !a.content.busy
                && a.tabs[0].index_done
                && a.tabs[0].session.as_ref().unwrap().revision() == 1
        });
        assert!(
            app.tabs[0].text[0]
                .as_ref()
                .unwrap()
                .text
                .contains(document::REPLACEMENT)
        );
        let source = app.tabs[0].session.as_ref().unwrap().source.clone();
        let image = core::images(&source, 1).unwrap()[0].clone();
        app.content_change(
            &ctx,
            content::Edit::Image {
                page: 1,
                index: image.index,
                edit: core::ImageEdit::Delete,
            },
        );
        until(&mut app, &ctx, |a| {
            !a.content.busy
                && a.tabs[0].index_done
                && a.tabs[0].session.as_ref().unwrap().revision() == 2
        });
        assert!(
            core::images(&app.tabs[0].session.as_ref().unwrap().source, 1)
                .unwrap()
                .is_empty()
        );
        app.editor_undo(false);
        frame(&mut app, &ctx, vec![]);
        until(&mut app, &ctx, |a| a.tabs[0].index_done);
        assert_eq!(
            core::images(&app.tabs[0].session.as_ref().unwrap().source, 1)
                .unwrap()
                .len(),
            1
        );
        let output = temp.path().join("edited.pdf");
        mypdf_milestone0::write_new(
            &output,
            &app.tabs[0]
                .session
                .as_ref()
                .unwrap()
                .snapshot_bytes()
                .unwrap(),
        )
        .unwrap();
        app.open(output, &ctx);
        until(&mut app, &ctx, |a| a.tabs[1].index_done);
        assert!(
            app.tabs[1].text[0]
                .as_ref()
                .unwrap()
                .text
                .contains(document::REPLACEMENT)
        );
        assert_eq!(std::fs::read(path).unwrap(), original);
    }
    #[test]
    fn blank_document_is_unsaved_and_blank_page_is_undoable() {
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.new_blank(&ctx);
        until(&mut app, &ctx, |a| a.tabs[0].index_done);
        assert!(app.tabs[0].session.as_ref().unwrap().dirty());
        app.page_change(
            &ctx,
            mypdf_milestone0::pages::Operation::InsertBlank {
                at: 1,
                width: 595.,
                height: 842.,
            },
        );
        until(&mut app, &ctx, |a| {
            !a.organizer.busy && a.tabs[0].pages.len() == 2 && a.tabs[0].index_done
        });
        app.editor_undo(false);
        frame(&mut app, &ctx, vec![]);
        until(&mut app, &ctx, |a| {
            a.tabs[0].pages.len() == 1 && a.tabs[0].index_done
        });
    }

    #[test]
    fn translation_toolbar_opens_visible_page_action_without_editing_document() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.new_blank(&ctx);
        until(&mut app, &ctx, |a| a.tabs[0].session.is_some());
        let mut button = None;
        for _ in 0..3 {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1100., 760.))),
                    ..Default::default()
                },
                |ctx| app.update(ctx, &mut eframe::Frame::_new_kittest()),
            );
            button = output
                .platform_output
                .accesskit_update
                .unwrap()
                .nodes
                .iter()
                .find(|(_, n)| n.label() == Some("Translate"))
                .and_then(|(_, n)| n.bounds());
        }
        let r = button.unwrap();
        let pos = pos2(((r.x0 + r.x1) / 2.) as f32, ((r.y0 + r.y1) / 2.) as f32);
        for pressed in [true, false] {
            frame(
                &mut app,
                &ctx,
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
        assert!(app.translation.open && app.inspector);
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1100., 760.))),
                ..Default::default()
            },
            |ctx| app.update(ctx, &mut eframe::Frame::_new_kittest()),
        );
        let nodes = output.platform_output.accesskit_update.unwrap().nodes;
        let action = nodes
            .iter()
            .find(|(_, n)| n.label() == Some("Translate page"))
            .unwrap();
        let r = action.1.bounds().unwrap();
        assert!(
            r.y0 >= 0. && r.y1 < 300. && r.x1 <= 1100.,
            "page action is visible at panel top: {r:?}"
        );
        assert_eq!(app.tabs[0].session.as_ref().unwrap().revision(), 0);
    }

    fn file_menu_frame(
        ctx: &egui::Context,
        can_save: bool,
        events: Vec<egui::Event>,
    ) -> (egui::FullOutput, Option<&'static str>) {
        let mut action = None;
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(720., 480.))),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    action = toolbar_file_button(ui, can_save, &[]).map(|choice| match choice {
                        recent_menu::Action::Command(command) => command,
                        recent_menu::Action::Script(_) | recent_menu::Action::Recent(_) => {
                            panic!("No recent entries in this fixture")
                        }
                    });
                });
            },
        );
        (output, action)
    }
    pub(super) fn test_button_center(output: &egui::FullOutput, label: &str) -> egui::Pos2 {
        let r = output
            .platform_output
            .accesskit_update
            .as_ref()
            .unwrap()
            .nodes
            .iter()
            .filter(|(_, node)| node.label() == Some(label))
            // Prefer the mode toggle over a same-named Windows menu (e.g. Annotate).
            .min_by_key(|(_, node)| node.toggled().is_none())
            .unwrap_or_else(|| panic!("Missing {label}"))
            .1
            .bounds()
            .unwrap();
        pos2(((r.x0 + r.x1) / 2.) as f32, ((r.y0 + r.y1) / 2.) as f32)
    }
    pub(super) fn click_event(at: egui::Pos2, pressed: bool) -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(at),
            egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    }

    pub(super) fn tap(at: egui::Pos2, mut frame: impl FnMut(Vec<egui::Event>)) {
        // A winit touchscreen delivers contact start and end in separate frames.
        for (phase, pressed) in [
            (egui::TouchPhase::Start, true),
            (egui::TouchPhase::End, false),
        ] {
            let touch = egui::Event::Touch {
                device_id: egui::TouchDeviceId(1),
                id: egui::TouchId(1),
                phase,
                pos: at,
                force: None,
            };
            let mut events = vec![touch];
            events.extend(click_event(at, pressed));
            if !pressed {
                events.push(egui::Event::PointerGone);
            }
            frame(events);
        }
    }

    #[test]
    fn touchscreen_opens_main_ribbon_and_picks_a_drawing_submenu_tool() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.new_blank(&ctx);
        until(&mut app, &ctx, |a| a.tabs[0].session.is_some());
        let draw_frame = |app: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1100., 760.))),
                    events,
                    ..Default::default()
                },
                |ctx| app.update(ctx, &mut eframe::Frame::_new_kittest()),
            )
        };
        let draw = test_button_center(&draw_frame(&mut app, vec![]), "Draw");
        #[cfg(target_os = "macos")]
        draw_frame(&mut app, mac_touch::tap_events(draw, egui::Modifiers::NONE));
        #[cfg(not(target_os = "macos"))]
        tap(draw, |events| {
            draw_frame(&mut app, events);
        });
        assert_eq!(app.editor.mode, editing::Mode::Draw);
        for _ in 0..3 {
            draw_frame(&mut app, vec![]);
        }
        let select = test_button_center(&draw_frame(&mut app, vec![]), "Select");
        tap(select, |events| {
            draw_frame(&mut app, events);
        });
        assert!(egui::Popup::is_any_open(&ctx));
        let lasso = test_button_center(&draw_frame(&mut app, vec![]), "Lasso select");
        tap(lasso, |events| {
            draw_frame(&mut app, events);
        });
        assert_eq!(app.editor.mode, editing::Mode::Draw);
        assert!(app.editor.tool == editing::Tool::Lasso);
        assert!(!egui::Popup::is_any_open(&ctx));
        assert!(app.tabs[0].session.as_ref().unwrap().annotations.is_empty());
    }

    #[test]
    fn eraser_is_draw_only_and_disarms_on_mode_change() {
        use editing::{Mode, Tool};
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.new_blank(&ctx);
        until(&mut app, &ctx, |app| app.tabs[0].session.is_some());
        app.editor.mode = Mode::Draw;
        touch_tools::preview(&ctx);
        let frame = |app: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1280., 820.))),
                    events,
                    ..Default::default()
                },
                |ctx| app.update(ctx, &mut eframe::Frame::_new_kittest()),
            )
        };
        let click = |app: &mut Viewer, label| {
            let at = test_button_center(&frame(app, vec![]), label);
            for pressed in [true, false] {
                frame(app, click_event(at, pressed));
            }
        };
        let eraser_count = |app: &mut Viewer| {
            for _ in 0..3 {
                frame(app, vec![]);
            }
            let output = frame(app, vec![]);
            let nodes = output.platform_output.accesskit_update.unwrap().nodes;
            assert!(nodes.iter().any(|(_, n)| n.label() == Some("Highlighter")));
            nodes
                .iter()
                .filter(|(_, n)| n.label() == Some("Eraser"))
                .count()
        };
        assert_eq!(eraser_count(&mut app), 2, "ribbon and touch palette");
        click(&mut app, "Eraser");
        assert!(app.editor.tool == Tool::Eraser);
        click(&mut app, "Annotate");
        assert_eq!(app.editor.mode, Mode::Annotate);
        assert!(app.editor.tool == Tool::Select);
        assert_eq!(eraser_count(&mut app), 0, "including the inspector");
        click(&mut app, "Draw");
        assert_eq!(eraser_count(&mut app), 2);
        assert!(app.editor.tool == Tool::Select);
    }

    #[test]
    fn touchscreen_keeps_file_and_recent_menus_open_between_taps() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let (output, _) = file_menu_frame(&ctx, true, vec![]);
        let open = test_button_center(&output, "Open…");
        tap(open, |events| {
            assert_eq!(file_menu_frame(&ctx, true, events).1, None);
        });
        let (output, _) = file_menu_frame(&ctx, true, vec![]);
        let recent = test_button_center(&output, "Open Recent");
        tap(recent, |events| {
            assert_eq!(file_menu_frame(&ctx, true, events).1, None);
        });
        let (output, _) = file_menu_frame(&ctx, true, vec![]);
        test_button_center(&output, "No Recent PDFs");
        tap(pos2(650., 425.), |events| {
            assert_eq!(file_menu_frame(&ctx, true, events).1, None);
        });
        assert!(!egui::Popup::is_any_open(&ctx));
    }

    #[test]
    fn open_hover_is_passive_and_file_choices_never_replace_its_primary_action() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let (output, _) = file_menu_frame(&ctx, true, vec![]);
        let at = test_button_center(&output, "Open…");
        let (_, action) = file_menu_frame(&ctx, true, vec![egui::Event::PointerMoved(at)]);
        assert_eq!(action, None);
        let (output, action) = file_menu_frame(&ctx, true, vec![]);
        assert_eq!(action, None);
        let choice = test_button_center(&output, "Save As…");
        assert_eq!(
            file_menu_frame(&ctx, true, click_event(choice, true)).1,
            None
        );
        assert_eq!(
            file_menu_frame(&ctx, true, click_event(choice, false)).1,
            Some("save_as")
        );
        assert!(!egui::Popup::is_any_open(&ctx));
        // A direct click always opens. It must not repeat the previous Save As.
        file_menu_frame(&ctx, true, click_event(at, true));
        assert_eq!(
            file_menu_frame(&ctx, true, click_event(at, false)).1,
            Some("open")
        );
        for _ in 0..3 {
            assert_eq!(file_menu_frame(&ctx, true, vec![]).1, None);
            assert!(
                !egui::Popup::is_any_open(&ctx),
                "A direct click blocks immediate hover reopening"
            );
        }
        file_menu_frame(
            &ctx,
            true,
            vec![egui::Event::PointerMoved(pos2(600., 400.))],
        );
        file_menu_frame(&ctx, true, vec![egui::Event::PointerMoved(at)]);
        assert!(
            egui::Popup::is_any_open(&ctx),
            "Leaving and returning restores the hover menu"
        );
    }
    #[test]
    fn new_blank_pdf_is_available_under_open_with_mouse_or_touch_even_when_save_is_disabled() {
        for touch in [false, true] {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let (output, _) = file_menu_frame(&ctx, false, vec![]);
            let open = test_button_center(&output, "Open…");
            if touch {
                tap(open, |events| {
                    assert_eq!(file_menu_frame(&ctx, false, events).1, None);
                });
            } else {
                file_menu_frame(&ctx, false, vec![egui::Event::PointerMoved(open)]);
            }
            let (menu, _) = file_menu_frame(&ctx, false, vec![]);
            let new = test_button_center(&menu, "New Blank PDF");
            let mut actions = Vec::new();
            let mut dispatch = |events| {
                actions.extend(file_menu_frame(&ctx, false, events).1);
            };
            if touch {
                tap(new, dispatch);
            } else {
                dispatch(click_event(new, true));
                dispatch(click_event(new, false));
            }
            assert_eq!(actions, ["new"]);
            assert!(!egui::Popup::is_any_open(&ctx));
        }
    }
    #[test]
    fn open_hover_disables_save_actions_without_a_ready_document() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let (output, _) = file_menu_frame(&ctx, false, vec![]);
        let at = test_button_center(&output, "Open…");
        file_menu_frame(&ctx, false, vec![egui::Event::PointerMoved(at)]);
        let (output, _) = file_menu_frame(&ctx, false, vec![]);
        for label in ["Save", "Save As…"] {
            let nodes = &output
                .platform_output
                .accesskit_update
                .as_ref()
                .unwrap()
                .nodes;
            assert!(
                nodes
                    .iter()
                    .find(|(_, node)| node.label() == Some(label))
                    .unwrap()
                    .1
                    .is_disabled()
            );
            let choice = test_button_center(&output, label);
            assert_eq!(
                file_menu_frame(&ctx, false, click_event(choice, true)).1,
                None
            );
            assert_eq!(
                file_menu_frame(&ctx, false, click_event(choice, false)).1,
                None
            );
        }
    }
    fn toolbar_only_frame(
        app: &mut Viewer,
        ctx: &egui::Context,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1100., 760.))),
                events,
                ..Default::default()
            },
            |ctx| {
                let _ = app.toolbar(ctx);
            },
        )
    }
    #[test]
    fn edit_insert_shows_one_text_hint_and_opens_the_header_footer_submenu() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.new_blank(&ctx);
        until(&mut app, &ctx, Viewer::active_document_ready);
        app.editor.mode = editing::Mode::Edit;
        ctx.style_mut(|s| s.interaction.tooltip_delay = 0.);
        let mut ribbon = |events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1100., 760.))),
                    // egui suppresses tooltips for pointer movement within 100 ms of a click.
                    predicted_dt: 0.15,
                    events,
                    ..Default::default()
                },
                |ctx| app.content_tools(ctx),
            )
        };
        for expected in [
            "Click blank space to add text or click existing text to edit it",
            "Finish adding text",
        ] {
            ribbon(vec![egui::Event::PointerMoved(pos2(10., 300.))]);
            let insert = test_button_center(&ribbon(vec![]), "Insert");
            ribbon(click_event(insert, true));
            ribbon(click_event(insert, false));
            ribbon(vec![egui::Event::PointerMoved(pos2(10., 300.))]);
            let menu = ribbon(vec![]);
            let baseline = preview::rendered_text(&menu);
            let point = test_button_center(&menu, "Text");
            ribbon(vec![egui::Event::PointerMoved(point)]);
            for _ in 0..4 {
                ribbon(vec![]);
            }
            let mut hints = preview::rendered_text(&ribbon(vec![]));
            hints.retain(|text| !baseline.contains(text));
            assert_eq!(hints, [expected]);
            ribbon(click_event(point, true));
            ribbon(click_event(point, false));
        }
        let insert = test_button_center(&ribbon(vec![]), "Insert");
        ribbon(click_event(insert, true));
        ribbon(click_event(insert, false));
        ribbon(vec![]);
        let header = test_button_center(&ribbon(vec![]), "Header & Footer");
        ribbon(vec![egui::Event::PointerMoved(header)]);
        for _ in 0..4 {
            ribbon(vec![]);
        }
        let menu = preview::rendered_text(&ribbon(vec![]));
        for label in ["Add Page Numbers…", "Add Bates Numbers…", "Add Text…"] {
            assert!(menu.iter().any(|text| text == label), "{label}");
        }
        ribbon(key(egui::Key::Escape, egui::Modifiers::NONE));
        let closed = preview::rendered_text(&ribbon(vec![]));
        assert!(
            !closed
                .iter()
                .any(|text| text == "Add Page Numbers…" || text == "Header & Footer")
        );
        // Touch has no persistent hover. A tap must keep the child menu reachable.
        for label in ["Insert", "Header & Footer", "Add Page Numbers…"] {
            ribbon(vec![]);
            let at = test_button_center(&ribbon(vec![]), label);
            tap(at, |events| {
                ribbon(events);
            });
        }
        let closed = preview::rendered_text(&ribbon(vec![]));
        assert!(!closed.iter().any(|text| text == "Header & Footer"));
        assert!(app.content.add_target.is_none());
        assert_eq!(app.tabs[0].session.as_ref().unwrap().revision(), 0);
    }

    #[test]
    fn windows_toolbar_icons_show_one_hint_and_keep_their_accessible_names() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("preview_portable_menu"), true));
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.new_blank(&ctx);
        until(&mut app, &ctx, Viewer::active_document_ready);
        ctx.style_mut(|s| s.interaction.tooltip_delay = 0.);
        let mut frame = |events| toolbar_only_frame(&mut app, &ctx, events);
        frame(vec![]);
        let idle = frame(vec![]);
        let baseline = preview::rendered_text(&idle);
        for (label, expected) in [
            ("Application menu", "Application menu · F10".to_owned()),
            ("Home", ui::command_hint("Home", "home")),
            (
                "Toggle left panel",
                ui::command_hint("Navigation", "sidebar"),
            ),
            (
                "Toggle right panel",
                ui::command_hint("Inspector", "inspector"),
            ),
            (
                "Translate",
                "Translate text or the current page on this device".to_owned(),
            ),
            ("Share", "Share".to_owned()),
            ("Close tab", "Close tab".to_owned()),
        ] {
            let point = test_button_center(&idle, label);
            frame(vec![egui::Event::PointerMoved(point)]);
            // Allow the tooltip to measure and settle before checking the actual painted text.
            for _ in 0..4 {
                frame(vec![]);
            }
            let mut hints = preview::rendered_text(&frame(vec![]));
            hints.retain(|text| !baseline.contains(text));
            assert_eq!(hints, [expected], "hovering {label}");
        }
    }

    #[test]
    fn windows_hamburger_restores_and_hides_the_menu_bar_by_mouse_and_touch() {
        for touch in [false, true] {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("preview_portable_menu"), true));
            let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
            if touch {
                theme::set_density(theme::Density::Comfortable);
            }
            let mut frame = |events| toolbar_only_frame(&mut app, &ctx, events);
            let has = |out: &egui::FullOutput, name: &str| {
                out.platform_output
                    .accesskit_update
                    .as_ref()
                    .unwrap()
                    .nodes
                    .iter()
                    .any(|(_, n)| n.label() == Some(name))
            };
            assert_eq!(portable_menu::layout(&ctx), (true, false));
            for (shown, command) in [(false, "Show menu bar"), (true, "Hide menu bar")] {
                frame(vec![]);
                let out = frame(vec![]);
                assert_eq!(has(&out, "File"), shown);
                let menu = test_button_center(&out, "Application menu");
                let home = test_button_center(&out, "Home");
                assert!(menu.x < home.x && (menu.y - home.y).abs() < 1.);
                let click = |at, frame: &mut dyn FnMut(Vec<egui::Event>) -> egui::FullOutput| {
                    if touch {
                        tap(at, |events| {
                            frame(events);
                        });
                    } else {
                        frame(click_event(at, true));
                        frame(click_event(at, false));
                    }
                };
                click(menu, &mut frame);
                frame(vec![]);
                let popup = frame(vec![]);
                assert!(has(&popup, "File") && has(&popup, "Help"));
                click(test_button_center(&popup, command), &mut frame);
                assert_eq!(theme::menu_bar(), !shown);
                assert!(!egui::Popup::is_any_open(&ctx));
            }
            assert!(!has(&frame(vec![]), "File"));
            theme::set_density(theme::Density::Compact);
        }
    }

    #[test]
    fn windows_hamburger_keeps_alt_shortcuts_and_nested_commands() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("preview_portable_menu"), true));
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        let mut frame = |events| toolbar_only_frame(&mut app, &ctx, events);
        frame(vec![]);
        frame(key(egui::Key::F, egui::Modifiers::ALT));
        test_button_center(&frame(vec![]), "Open…");
        frame(key(egui::Key::Escape, egui::Modifiers::NONE));
        assert!(!egui::Popup::is_any_open(&ctx));
        frame(key(egui::Key::F10, egui::Modifiers::NONE));
        frame(vec![]);
        for label in ["File", "Settings…"] {
            let at = test_button_center(&frame(vec![]), label);
            tap(at, |events| {
                frame(events);
            });
            frame(vec![]);
        }
        assert!(!egui::Popup::is_any_open(&ctx));
        assert!(app.digital.open && app.home.visible);
    }

    #[test]
    fn pending_text_can_be_saved_from_the_footer_or_share_before_delivery() {
        for from_share in [false, true] {
            let root = tempfile::tempdir().unwrap();
            let path = root.path().join("Edit.pdf");
            let bytes = mypdf_milestone0::convert::blank(500., 700.).unwrap();
            std::fs::write(&path, &bytes).unwrap();
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let mut app = Viewer::new(
                &eframe::CreationContext::_new_kittest(ctx.clone()),
                vec![path.clone()],
            );
            until(&mut app, &ctx, |app| {
                app.tabs[0].index_done && app.can_save_document()
            });
            let render = |app: &mut Viewer| {
                ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1100., 760.))),
                        ..Default::default()
                    },
                    |ctx| app.update(ctx, &mut eframe::Frame::_new_kittest()),
                )
            };
            let saved = |out: &egui::FullOutput| {
                out.platform_output
                    .accesskit_update
                    .as_ref()
                    .unwrap()
                    .nodes
                    .iter()
                    .any(|(_, n)| n.value() == Some("Saved"))
            };
            assert!(saved(&render(&mut app)));
            app.editor.mode = editing::Mode::Edit;
            app.content.text_preview(app.tabs[0].id);
            render(&mut app);
            let mut output = render(&mut app);
            assert!(!app.tabs[0].session.as_ref().unwrap().dirty());
            assert!(app.document_needs_save(&app.tabs[0]));
            assert!(!saved(&output));
            if from_share {
                let share = test_button_center(&output, "Share");
                for pressed in [true, false] {
                    frame(&mut app, &ctx, click_event(share, pressed));
                }
                render(&mut app);
                output = render(&mut app);
                let nodes = &output
                    .platform_output
                    .accesskit_update
                    .as_ref()
                    .unwrap()
                    .nodes;
                assert!(
                    nodes
                        .iter()
                        .any(|(_, n)| n.label() == Some("Copy PDF") && n.is_disabled())
                );
            }
            let bounds = output
                .platform_output
                .accesskit_update
                .as_ref()
                .unwrap()
                .nodes
                .iter()
                .filter(|(_, node)| node.label() == Some("Save changes"))
                .filter_map(|(_, node)| node.bounds())
                .find(|r| (r.y0 < 400.) == from_share)
                .expect("Use the requested Save control");
            let at = pos2(
                ((bounds.x0 + bounds.x1) / 2.) as f32,
                ((bounds.y0 + bounds.y1) / 2.) as f32,
            );
            for pressed in [true, false] {
                frame(&mut app, &ctx, click_event(at, pressed));
            }
            until(&mut app, &ctx, |app| {
                app.saving_tab.is_none()
                    && !app.content.busy
                    && !app.document_needs_save(&app.tabs[0])
            });
            let output = render(&mut app);
            assert!(saved(&output));
            if from_share {
                let nodes = &output
                    .platform_output
                    .accesskit_update
                    .as_ref()
                    .unwrap()
                    .nodes;
                assert!(
                    nodes
                        .iter()
                        .any(|(_, n)| n.label() == Some("Copy PDF") && !n.is_disabled()),
                    "The Share menu should stay open with explicit delivery choices"
                );
            }
            assert_ne!(std::fs::read(&path).unwrap(), bytes);
            let document = lopdf::Document::load(&path).unwrap();
            assert!(
                document
                    .extract_text(&[1])
                    .unwrap()
                    .contains("Type directly on the page.")
            );
        }
    }

    #[test]
    fn share_menu_requires_a_saved_pdf_for_delivery() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.new_blank(&ctx);
        until(&mut app, &ctx, |app| app.active_document_ready());

        let output = toolbar_only_frame(&mut app, &ctx, vec![]);
        let share = test_button_center(&output, "Share");
        toolbar_only_frame(&mut app, &ctx, click_event(share, true));
        toolbar_only_frame(&mut app, &ctx, click_event(share, false));
        let output = toolbar_only_frame(&mut app, &ctx, vec![]);
        let enabled = |output: &egui::FullOutput, label: &str| {
            let nodes = &output
                .platform_output
                .accesskit_update
                .as_ref()
                .unwrap()
                .nodes;
            nodes
                .iter()
                .find(|(_, node)| node.label() == Some(label))
                .is_some_and(|(_, node)| !node.is_disabled())
        };
        assert!(enabled(&output, "Save PDF…"));
        assert!(enabled(&output, "Prepare for sharing…"));
        assert!(!enabled(&output, "Copy PDF"));

        let tab = &mut app.tabs[app.active];
        tab.has_destination = true;
        tab.unsaved_on_load = false;
        let session = tab.session.as_mut().unwrap();
        session.mark_saved(session.revision());
        let output = toolbar_only_frame(&mut app, &ctx, vec![]);
        assert!(enabled(&output, "Copy PDF"));
        if cfg!(any(target_os = "macos", target_os = "windows")) {
            assert!(enabled(&output, "Share with apps…"));
        }
    }

    #[test]
    fn toolbar_save_as_routes_existing_save_guard_and_sidebar_remains_a_single_left_toggle() {
        use mypdf_milestone0::annotations::{Annotation, Kind, Style};
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.new_blank(&ctx);
        until(&mut app, &ctx, |app| app.tabs[0].session.is_some());
        let mark = Annotation::new(
            0,
            [100., 100., 200., 150.],
            Kind::Rectangle,
            Style::default(),
        );
        app.tabs[0]
            .session
            .as_mut()
            .unwrap()
            .commit(vec![mark.clone()])
            .unwrap();
        app.tabs[0].selected_annotation = Some(mark.id.clone());
        let mut invalid = mark;
        invalid.style.opacity = 0.;
        app.editor.draft = Some(invalid.clone());
        let revision = app.tabs[0].session.as_ref().unwrap().revision();
        for _ in 0..3 {
            toolbar_only_frame(&mut app, &ctx, vec![]);
        }
        let output = toolbar_only_frame(&mut app, &ctx, vec![]);
        let open = test_button_center(&output, "Open…");
        toolbar_only_frame(&mut app, &ctx, vec![egui::Event::PointerMoved(open)]);
        let output = toolbar_only_frame(&mut app, &ctx, vec![]);
        assert_eq!(app.tabs[0].session.as_ref().unwrap().revision(), revision);
        let choice = test_button_center(&output, "Save As…");
        toolbar_only_frame(&mut app, &ctx, click_event(choice, true));
        toolbar_only_frame(&mut app, &ctx, click_event(choice, false));
        assert_eq!(
            app.save_intent,
            save::Intent::As,
            "The menu choice routes to the existing Save As command"
        );
        assert_eq!(
            app.editor.draft,
            Some(invalid),
            "An invalid edit is preserved before any native dialog"
        );
        assert!(app.saving_tab.is_none() && !egui::Popup::is_any_open(&ctx));
        let output = toolbar_only_frame(
            &mut app,
            &ctx,
            vec![egui::Event::PointerMoved(pos2(0., 400.))],
        );
        let at = test_button_center(&output, "Toggle left panel");
        let was = app.sidebar;
        toolbar_only_frame(&mut app, &ctx, click_event(at, true));
        toolbar_only_frame(&mut app, &ctx, click_event(at, false));
        assert_eq!(app.sidebar, !was);
        let output = toolbar_only_frame(&mut app, &ctx, vec![]);
        let nodes = &output
            .platform_output
            .accesskit_update
            .as_ref()
            .unwrap()
            .nodes;
        let buttons: Vec<_> = nodes
            .iter()
            .filter(|(_, node)| node.label() == Some("Toggle left panel"))
            .collect();
        assert_eq!(buttons.len(), 1);
        assert_eq!(buttons[0].1.toggled(), Some((!was).into()));
        let modifiers = egui::Modifiers::COMMAND | egui::Modifiers::SHIFT;
        let _ = ctx.run(
            egui::RawInput {
                modifiers,
                events: key(egui::Key::L, modifiers),
                ..Default::default()
            },
            |ctx| app.shortcuts(ctx),
        );
        assert_eq!(
            app.sidebar, was,
            "The existing sidebar shortcut still works"
        );
    }

    #[test]
    fn responsive_mode_controls_have_accessible_labels_and_stay_in_bounds() {
        struct RestoreDensity(theme::Density);
        impl Drop for RestoreDensity {
            fn drop(&mut self) {
                theme::set_density(self.0);
            }
        }
        let _restore = RestoreDensity(theme::density());
        for density in theme::Density::ALL {
            for width in [720., 900., 960., 1024., 1200.] {
                let ctx = egui::Context::default();
                ctx.enable_accesskit();
                ctx.data_mut(|d| d.insert_temp(egui::Id::new("preview_portable_menu"), true));
                let mut app =
                    Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
                theme::set_density(density);
                app.new_blank(&ctx);
                let deadline = Instant::now() + Duration::from_secs(10);
                while app.tabs[0].session.is_none() {
                    app.events(&ctx);
                    assert!(Instant::now() < deadline);
                    std::thread::sleep(Duration::from_millis(5));
                }
                app.home.visible = false;
                app.editor.mode = editing::Mode::Read;
                let revision = app.tabs[0].session.as_ref().unwrap().revision();
                let mut run = || {
                    ctx.run(
                        egui::RawInput {
                            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(width, 820.))),
                            ..Default::default()
                        },
                        |ctx| app.update(ctx, &mut eframe::Frame::_new_kittest()),
                    )
                };
                run();
                run();
                let output = run();
                let nodes = output.platform_output.accesskit_update.unwrap().nodes;
                let toolbar_rect =
                    egui::containers::panel::PanelState::load(&ctx, egui::Id::new("main_toolbar"))
                        .expect("Main toolbar was laid out")
                        .rect;
                let in_toolbar = |node: &egui::accesskit::Node| {
                    node.role() == egui::accesskit::Role::Button
                        && node.bounds().is_some_and(|rect| {
                            toolbar_rect.contains(pos2(
                                ((rect.x0 + rect.x1) / 2.) as f32,
                                ((rect.y0 + rect.y1) / 2.) as f32,
                            ))
                        })
                };
                let bounds = |label: &str| {
                    nodes
                        .iter()
                        .find(|(_, node)| node.label() == Some(label) && in_toolbar(node))
                        .unwrap_or_else(|| panic!("Missing {label} at {width}, {density:?}"))
                        .1
                        .bounds()
                        .unwrap()
                };
                let modes = [
                    "Read", "Annotate", "Edit", "Draw", "Forms", "Sign", "Pages", "Export",
                ];
                let mut actions: Vec<_> =
                    modes.iter().map(|label| (*label, bounds(label))).collect();
                let first_mode = bounds("Read");
                let mut previous = 0.;
                for (label, rect) in &actions {
                    assert!(
                        rect.x0 >= previous && rect.x1 <= width as f64,
                        "{label} is clipped or overlaps at {width}, {density:?}: {rect:?}"
                    );
                    assert!(
                        (rect.y0 - first_mode.y0).abs() < 0.1,
                        "Mode row wrapped unexpectedly"
                    );
                    previous = rect.x1;
                }
                let find_label = format!(
                    "Find in PDF ({})",
                    ui::shortcut_label(egui::KeyboardShortcut::new(
                        egui::Modifiers::COMMAND,
                        egui::Key::F
                    ))
                );
                for label in [
                    "Open…",
                    &find_label,
                    "Toggle left panel",
                    "Toggle right panel",
                    "Translate",
                    "Share",
                ] {
                    actions.push((label, bounds(label)));
                }
                let zen = nodes
                    .iter()
                    .find(|(_, node)| {
                        node.label()
                            .is_some_and(|label| label.starts_with("Zen mode ·"))
                            && in_toolbar(node)
                    })
                    .expect("Zen remains available");
                actions.push(("Zen", zen.1.bounds().unwrap()));
                assert_eq!(actions.len(), 15);
                for removed in ["New Blank PDF", "Fit to Width"] {
                    assert!(
                        !nodes.iter().any(|(_, n)| {
                            n.label()
                                .is_some_and(|label| label.eq_ignore_ascii_case(removed))
                                && in_toolbar(n)
                        }),
                        "{removed} should not be in the main toolbar"
                    );
                }
                assert!(bounds("Open…").x1 <= bounds(&find_label).x0);
                assert!(bounds(&find_label).x1 <= bounds("Toggle left panel").x0);
                assert!(bounds("Share").x1 <= bounds("Translate").x0);
                assert!(bounds("Translate").x1 <= zen.1.bounds().unwrap().x0);
                assert!(zen.1.bounds().unwrap().x1 <= bounds("Toggle right panel").x0);
                for (i, (label, rect)) in actions.iter().enumerate() {
                    assert!(
                        toolbar_rect.contains(pos2(rect.x0 as f32, rect.y0 as f32))
                            && toolbar_rect.contains(pos2(rect.x1 as f32, rect.y1 as f32)),
                        "{label} extends beyond the actual main toolbar"
                    );
                    assert!(
                        rect.x0 >= 0.
                            && rect.x1 <= width as f64
                            && rect.y0 >= 0.
                            && rect.y1 <= 820.,
                        "{label} is outside the window at {width}, {density:?}: {rect:?}"
                    );
                    if density == theme::Density::Comfortable {
                        assert!(
                            rect.width() >= 44. && rect.height() >= 44.,
                            "{label} lost its touch target"
                        );
                    }
                    for (other_label, other) in &actions[i + 1..] {
                        assert!(
                            rect.x1 <= other.x0
                                || other.x1 <= rect.x0
                                || rect.y1 <= other.y0
                                || other.y1 <= rect.y0,
                            "{label} overlaps {other_label} at {width}, {density:?}"
                        );
                    }
                }
                let sidebar = bounds("Toggle left panel");
                let stacked = density == theme::Density::Comfortable && width <= 960.;
                if stacked {
                    assert!(
                        first_mode.y0 > sidebar.y1,
                        "Comfortable modes get their own row"
                    );
                } else {
                    assert!(
                        sidebar.x1 < first_mode.x0,
                        "Compact/wide layout retains the left group at {width}, {density:?}"
                    );
                    assert!(sidebar.y0 < first_mode.y1 && first_mode.y0 < sidebar.y1);
                }
                assert_eq!(
                    nodes
                        .iter()
                        .filter(|(_, node)| node.label() == Some("Toggle left panel"))
                        .count(),
                    1
                );
                for label in [
                    "Save · ⌘S",
                    "Save · Ctrl+S",
                    "Save As… · ⇧⌘S",
                    "Save As… · Ctrl+Shift+S",
                    "Compare Documents…",
                    "Find",
                ] {
                    assert!(
                        !nodes.iter().any(|(_, node)| node.label() == Some(label)
                            && node.bounds().is_some_and(|rect| rect.y0 == first_mode.y0)),
                        "{label} should not add duplicate toolbar controls"
                    );
                }
                assert_eq!(app.tabs[0].session.as_ref().unwrap().revision(), revision);
                assert!(!app.sidebar && app.inspector);
                app.action("sidebar", &ctx);
                assert!(app.sidebar && app.inspector);
                app.action("inspector", &ctx);
                assert!(app.sidebar && !app.inspector);
                app.action("sidebar", &ctx);
                assert!(!app.sidebar && !app.inspector);
            }
        }
    }
}
