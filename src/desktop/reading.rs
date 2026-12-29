//! Page fitting and reading shortcuts share the actual document viewport.
use super::*;
pub(super) use mypdf_milestone0::home::ReadingOptions;
#[path = "reading/book.rs"]
pub(super) mod book;
#[path = "reading/controls.rs"]
mod controls;
#[path = "reading/layout.rs"]
mod layout;

pub(super) const GUTTER: f32 = 12.;
pub(super) const GAP: f32 = 24.;

// Stable codes used by both saved workspaces and per-file reading state.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum PageLayout {
    #[default]
    Continuous = 0,
    Single = 1,
    Facing = 2,
    Horizontal = 3,
    Book = 4,
    Grid = 5,
}
impl PageLayout {
    pub fn label(self) -> &'static str {
        match self {
            Self::Continuous => "Continuous",
            Self::Single => "Single page",
            Self::Facing => "Facing pages",
            Self::Horizontal => "Horizontal",
            Self::Grid => "Grid",
            Self::Book => "Book",
        }
    }
    pub fn from_code(code: u8) -> Self {
        match code {
            1 => Self::Single,
            2 => Self::Facing,
            3 => Self::Horizontal,
            4 => Self::Book,
            5 => Self::Grid,
            _ => Self::Continuous,
        }
    }
}
#[derive(Clone, PartialEq)]
pub(super) struct Layout {
    pub rects: Vec<Rect>,
    pub shown: std::ops::Range<usize>,
    pub mode: PageLayout,
    pub scale: f32,
    pub size: egui::Vec2,
}
#[derive(Clone, Copy, PartialEq)]
pub(super) struct LayoutKey {
    viewport: egui::Vec2,
    zoom: Zoom,
    mode: PageLayout,
    first: usize,
    options: ReadingOptions,
}

#[derive(Clone, Copy)]
pub(super) struct WorkspaceView {
    mode: editing::Mode,
    tool: editing::Tool,
    text_editing: bool,
    library_open: bool,
    window: egui::Vec2,
    panels: (bool, bool),
    viewport_width: f32,
    kept: Option<KeptView>,
}

#[derive(Clone, Copy)]
pub(super) struct KeptView {
    pub scale: f32,
    pub top: f32,
}

impl Tab {
    pub(super) fn set_zoom(&mut self, zoom: Zoom) {
        self.zoom = zoom;
        self.width_reference = None;
        self.workspace_view = None;
    }

    /// The View menu and zoom picker reapply a fit, even if a tool
    /// temporarily held the previous magnification while opening its panel.
    pub(super) fn choose_zoom(&mut self, zoom: Zoom) {
        self.set_zoom(zoom);
        self.jump_left = None;
        if zoom == Zoom::Width {
            self.width_reference = Some(self.page);
            self.restore_scroll = true;
        } else {
            self.jump = Some((self.page, None));
        }
    }

    fn fitting_width(&self) -> bool {
        self.zoom == Zoom::Width
            && self.document_layout_key.is_some_and(|key| {
                self.width_scale(self.page, key.viewport.x)
                    .map_or(key.zoom == Zoom::Width, |scale| scale == self.scale)
            })
    }

    /// Fit the chosen sheet or spread. Book and Grid already calculate a
    /// shared scale for their whole group when arranging the pages.
    fn width_scale(&self, page: usize, viewport_width: f32) -> Option<f32> {
        if matches!(self.page_layout, PageLayout::Book | PageLayout::Grid) {
            return None;
        }
        let facing = self.page_layout == PageLayout::Facing;
        let first = if facing { page / 2 * 2 } else { page };
        let mut width = self.pages.get(first)?.width;
        let mut room = viewport_width - 2. * GUTTER;
        if facing && let Some(second) = self.pages.get(first + 1) {
            width += second.width;
            room -= GAP;
        }
        Some((room / width).clamp(0.1, 6.))
    }

    /// Hold the view while interacting with a tool. Switching modes can
    /// change the available width even when the inspector toggle stays on.
    pub(super) fn keep_workspace_view(
        &mut self,
        editor: &editing::EditorState,
        text_editing: bool,
        window: egui::Vec2,
        panels: (bool, bool),
        viewport: Rect,
    ) -> (Option<KeptView>, f32) {
        use editing::Mode;
        let mode = editor.mode;
        let shares_view = |mode| {
            matches!(
                mode,
                Mode::Read | Mode::Forms | Mode::Annotate | Mode::Edit | Mode::Draw
            )
        };
        let mut vertical_shift = 0.;
        let kept = self
            .workspace_view
            .filter(|old| old.window == window)
            .and_then(|old| {
                let same_mode = old.mode == mode;
                let tool_changed = same_mode
                    && matches!(mode, Mode::Edit | Mode::Annotate | Mode::Draw | Mode::Forms)
                    && (old.tool != editor.tool
                        || old.text_editing != text_editing
                        || old.library_open != editor.library_open);
                let switch = !same_mode && shares_view(old.mode) && shares_view(mode);
                // Don't freeze an active width fit as a numeric zoom. When
                // entering or leaving Edit, also fit a different-sized sheet
                // reached by scrolling with the previous sheet's scale.
                let refit = switch
                    && self.zoom == Zoom::Width
                    && (mode == Mode::Edit || old.mode == Mode::Edit || self.fitting_width());
                if tool_changed || (switch && !refit) {
                    self.document_view.map(|(view, offset, _)| {
                        if tool_changed && self.jump.is_none() {
                            vertical_shift = viewport.top() - view.top();
                        }
                        KeptView {
                            scale: self.scale,
                            top: (offset.y + vertical_shift).max(0.),
                        }
                    })
                } else if same_mode
                    && old.panels == panels
                    && old.viewport_width == viewport.width()
                {
                    old.kept
                } else {
                    // A panel can change width or disappear without changing
                    // the toggle, e.g. when closing the translation inspector.
                    if self.zoom == Zoom::Width && old.viewport_width != viewport.width() {
                        self.width_reference = Some(self.page);
                    }
                    None
                }
            })
            .map(|mut kept| {
                if self.jump.is_some() {
                    kept.top = 0.;
                }
                kept
            });
        self.workspace_view = Some(WorkspaceView {
            mode,
            tool: editor.tool,
            text_editing,
            library_open: editor.library_open,
            window,
            panels,
            viewport_width: viewport.width(),
            kept,
        });
        (kept, vertical_shift)
    }

    pub(super) fn layout_for(&self, viewport: egui::Vec2, zoom: Zoom) -> (LayoutKey, Arc<Layout>) {
        let zoom = if zoom == Zoom::Width
            && let Some(page) = self.width_reference
            && let Some(scale) = self.width_scale(page, viewport.x)
        {
            Zoom::Scale(scale)
        } else {
            zoom
        };
        let key = LayoutKey {
            viewport,
            zoom,
            mode: self.page_layout,
            first: self
                .page_layout
                .group(self.page, self.reading_options, viewport)
                .0,
            options: self.reading_options,
        };
        if self.document_layout_key == Some(key)
            && let Some(layout) = &self.document_layout
        {
            return (key, layout.clone());
        }
        (
            key,
            Arc::new(Layout::arrange_with(
                &self.pages,
                key.zoom,
                key.viewport,
                key.mode,
                key.first,
                key.options,
            )),
        )
    }
}

impl Layout {
    pub(super) fn centered_scroll_x(&self, page: usize, width: f32) -> f32 {
        let center = if self.mode == PageLayout::Horizontal {
            self.rects.get(page).map_or(0., |rect| rect.center().x)
        } else {
            self.size.x * 0.5
        };
        (center - width * 0.5).max(0.)
    }

    #[cfg(test)]
    pub fn new(pages: &[PageSize], zoom: Zoom, viewport: egui::Vec2) -> Self {
        Self::arrange(pages, zoom, viewport, PageLayout::Continuous, 0)
    }
    #[cfg(test)]
    pub fn arrange(
        pages: &[PageSize],
        zoom: Zoom,
        viewport: egui::Vec2,
        mode: PageLayout,
        current: usize,
    ) -> Self {
        Self::arrange_with(
            pages,
            zoom,
            viewport,
            mode,
            current,
            ReadingOptions::default(),
        )
    }
    fn arrange_with(
        pages: &[PageSize],
        zoom: Zoom,
        viewport: egui::Vec2,
        mode: PageLayout,
        current: usize,
        options: ReadingOptions,
    ) -> Self {
        if matches!(
            mode,
            PageLayout::Horizontal | PageLayout::Grid | PageLayout::Book
        ) && !pages.is_empty()
        {
            return layout::arrange(
                pages,
                zoom,
                viewport,
                mode,
                current.min(pages.len() - 1),
                options,
            );
        }
        // New documents default to the first sheet. An explicit width fit
        // has already been resolved to a uniform scale for the chosen sheet.
        let scale = pages.first().map_or(1., |page| {
            let reference_width = page.width * if mode == PageLayout::Facing { 2. } else { 1. };
            let gap = if mode == PageLayout::Facing { GAP } else { 0. };
            match zoom {
                Zoom::Width => (viewport.x - 2. * GUTTER - gap) / reference_width,
                Zoom::Page => ((viewport.x - 2. * GUTTER - gap) / reference_width)
                    .min((viewport.y - 2. * GAP) / page.height),
                Zoom::Scale(scale) => scale,
            }
            .clamp(0.1, 6.)
        });
        let (start, end) = if mode == PageLayout::Single && !pages.is_empty() {
            let page = current.min(pages.len() - 1);
            (page, page + 1)
        } else {
            (0, pages.len())
        };
        let row_len = if mode == PageLayout::Facing { 2 } else { 1 };
        let rows = pages[start..end].chunks(row_len);
        let row_width = |row: &[PageSize]| {
            row.iter().map(|page| page.width * scale).sum::<f32>()
                + GAP * row.len().saturating_sub(1) as f32
        };
        let width = rows
            .clone()
            .map(|r| row_width(r) + 2. * GUTTER)
            .fold(viewport.x, f32::max);
        let mut top = GAP;
        let mut rects = vec![Rect::NOTHING; pages.len()];
        for (row_index, row) in rows.enumerate() {
            let mut left = (width - row_width(row)) / 2.;
            let height = row
                .iter()
                .map(|page| page.height * scale)
                .fold(0., f32::max);
            for (index, page) in row.iter().enumerate() {
                let size = vec2(page.width, page.height) * scale;
                rects[start + row_index * row_len + index] =
                    Rect::from_min_size(pos2(left, top), size);
                left += size.x + GAP;
            }
            top += height + GAP;
        }
        Self {
            rects,
            shown: start..end,
            mode,
            scale,
            size: vec2(width, top),
        }
    }

    pub fn page_at(&self, point: egui::Vec2) -> usize {
        if self.shown.is_empty() {
            return 0;
        }
        let p = point.to_pos2();
        // One nearby page bounds the nearest possible distance, including
        // in gutters and beside narrow pages. Exclude distant rows but visit
        // all possible ties in document order.
        let seed = match self.mode {
            PageLayout::Continuous | PageLayout::Facing => self
                .rects
                .partition_point(|r| r.top() <= p.y)
                .saturating_sub(1),
            PageLayout::Horizontal => self
                .rects
                .partition_point(|r| r.left() <= p.x)
                .saturating_sub(1),
            _ => self.shown.start,
        };
        if self.rects[seed].contains(p) {
            return seed;
        }
        let radius = self.rects[seed].distance_sq_to_pos(p).sqrt() + 1.;
        self.intersecting(Rect::from_center_size(p, egui::Vec2::splat(2. * radius)))
            .min_by(|(_, a), (_, b)| a.distance_sq_to_pos(p).total_cmp(&b.distance_sq_to_pos(p)))
            .map_or(seed, |(page, _)| page)
    }

    /// Keep the same PDF point under the pointer, including when leaving
    /// Fit Width in a document with mixed paper sizes.
    pub fn anchored_offset(
        &self,
        next: &Self,
        offset: egui::Vec2,
        pointer: egui::Vec2,
    ) -> egui::Vec2 {
        let point = offset + pointer;
        let page = self.page_at(point);
        let (Some(old), Some(new)) = (self.rects.get(page), next.rects.get(page)) else {
            return offset;
        };
        if !old.is_positive() || !new.is_positive() {
            return egui::Vec2::ZERO;
        }
        let pdf = (point - old.min.to_vec2()) / self.scale;
        (new.min.to_vec2() + pdf * next.scale - pointer).max(egui::Vec2::ZERO)
    }
}

impl Viewer {
    pub(super) fn reading_keys(&mut self, ctx: &egui::Context) {
        if self.home.visible
            || self.comparison.is_some()
            || ctx.wants_keyboard_input()
            || self.editor.text_editing
            || self.content.pending_text().is_some()
            || self.digital.open
            || self.editor.signature_open
            || self.editor.library_open
            || self.recovery.open
            || self.close_intent.is_some()
            || self.accessible_text
            || self.link_confirm.is_some()
            || ctx.memory(|m| m.top_modal_layer().is_some())
            || egui::Popup::is_any_open(ctx)
        {
            return;
        }
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        if tab.locked.is_some() {
            return;
        }
        for (key, forward) in [(egui::Key::ArrowLeft, false), (egui::Key::ArrowRight, true)] {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::ALT, key)) {
                tab.history_step(forward);
            }
        }
        let read = self.editor.mode == editing::Mode::Read;
        if read
            && tab.grid_return.is_some()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            tab.return_to_grid();
            return;
        }
        let next = tab.adjacent(true).unwrap_or(tab.page);
        let previous = tab.adjacent(false).unwrap_or(tab.page);
        let rtl = tab.rtl_book();
        for (key, page) in [
            (egui::Key::PageDown, next),
            (egui::Key::PageUp, previous),
            (egui::Key::Home, 0),
            (egui::Key::End, tab.pages.len().saturating_sub(1)),
            (egui::Key::ArrowDown, next),
            (egui::Key::ArrowUp, previous),
            (egui::Key::ArrowRight, if rtl { previous } else { next }),
            (egui::Key::ArrowLeft, if rtl { next } else { previous }),
        ] {
            if matches!(key, egui::Key::ArrowLeft | egui::Key::ArrowRight)
                && (!read
                    || !matches!(
                        tab.page_layout,
                        PageLayout::Book
                            | PageLayout::Grid
                            | PageLayout::Horizontal
                            | PageLayout::Single
                    ))
            {
                continue;
            }
            if !read && matches!(key, egui::Key::ArrowUp | egui::Key::ArrowDown) {
                continue;
            }
            // Consume the event so egui does not also scroll or move focus.
            // Modified arrows belong to text selection and other shortcuts.
            if ctx.input_mut(|i| i.modifiers.is_none() && i.consume_key(egui::Modifiers::NONE, key))
            {
                tab.jump(page);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::App;
    use lopdf::{Document, Object, Stream, dictionary};

    #[test]
    fn continuous_lookup_checks_estimates_at_exact_edges_and_after_accumulated_rounding() {
        let pages = vec![
            PageSize {
                width: 595.,
                height: 842.
            };
            10_000
        ];
        for scale in [1., 0.713] {
            let layout = Layout::new(&pages, Zoom::Scale(scale), vec2(1366., 768.));
            for i in [0, 1, 200, 8999, 9999] {
                let r = layout.rects[i];
                let visible =
                    |view, current| layout.visible_page(view, current, PageLayout::Continuous);
                assert_eq!(visible(r, 55), i);
                assert_eq!(visible(r.shrink(5.), i), i);
                let boundary = Rect::from_min_size(r.left_bottom(), vec2(2., 0.));
                assert_eq!(layout.intersecting(boundary).next().unwrap().0, i);
                assert!(
                    layout
                        .intersecting(boundary.translate(vec2(0., 2.)))
                        .next()
                        .is_none()
                );
            }
        }
    }

    #[test]
    fn viewport_lookup_matches_exhaustive_mixed_page_intersections() {
        let pages: Vec<_> = (0..1001)
            .map(|i| PageSize {
                width: 150. + (i * 37 % 910) as f32,
                height: 80. + (i * 127 % 1260) as f32,
            })
            .collect();
        for mode in [
            PageLayout::Continuous,
            PageLayout::Facing,
            PageLayout::Horizontal,
            PageLayout::Single,
            PageLayout::Book,
            PageLayout::Grid,
        ] {
            for current in [0, 499, 1000] {
                let layout =
                    Layout::arrange(&pages, Zoom::Scale(0.75), vec2(1366., 768.), mode, current);
                for page in layout.shown.clone().step_by(17) {
                    let r = layout.rects[page];
                    for pos in [r.min, r.center(), r.max, r.right_bottom() + vec2(10., 10.)] {
                        let closest = layout
                            .shown
                            .clone()
                            .min_by(|&a, &b| {
                                layout.rects[a]
                                    .distance_sq_to_pos(pos)
                                    .total_cmp(&layout.rects[b].distance_sq_to_pos(pos))
                            })
                            .unwrap();
                        assert_eq!(
                            layout.page_at(pos.to_vec2()),
                            closest,
                            "{mode:?} at {pos:?}"
                        );
                        for size in [egui::Vec2::ZERO, vec2(719., 1010.)] {
                            let view = Rect::from_min_size(pos, size);
                            let expected: Vec<_> = layout
                                .rects
                                .iter()
                                .enumerate()
                                .filter(|(_, r)| r.is_positive() && r.intersects(view))
                                .collect();
                            assert_eq!(
                                layout.intersecting(view).collect::<Vec<_>>(),
                                expected,
                                "{mode:?} {page}"
                            );
                            if mode == PageLayout::Continuous && size.y > 0. {
                                let mut best = current;
                                let mut largest = 0.;
                                for (index, rect) in expected {
                                    let height = rect.intersect(view).height();
                                    if height > largest {
                                        best = index;
                                        largest = height;
                                    }
                                }
                                assert_eq!(layout.visible_page(view, current, mode), best);
                            }
                        }
                    }
                    assert_eq!(layout.page_at(r.center().to_vec2()), page);
                }
            }
        }
    }

    #[test]
    fn rapid_tab_changes_reuse_previews_then_restore_full_pixels_without_a_jump() {
        use std::time::{Duration, Instant};
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        let bytes = fixture();
        for i in 0..8 {
            app.open_memory(format!("preview-{i}.pdf").into(), bytes.clone(), &ctx);
        }
        let deadline = Instant::now() + Duration::from_secs(30);
        let drain = |app: &mut Viewer| {
            while app
                .tabs
                .iter()
                .any(|t| !t.index_done || !t.pending.is_empty())
            {
                app.events(&ctx);
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        drain(&mut app);
        app.restore_reading_panels();
        app.active = 0;
        app.restore_reading_panels();
        assert!(app.reading_memory.preview_until.is_none());
        app.active = 1;
        app.reading_memory.last_switch = Some(Instant::now());
        app.restore_reading_panels();
        assert!(app.reading_memory.preview_until.is_some());
        // Make the timing deterministic even on a slow debug build.
        app.reading_memory.preview_until = Some(deadline);
        let viewport = vec2(1100., 800.);
        let tab = &mut app.tabs[1];
        tab.set_zoom(Zoom::Scale(3.));
        tab.page_layout = PageLayout::Single;
        tab.jump(0);
        let size = tab.pages[0];
        let full = viewer::raster_key(0, size, 3., false);
        let small = tab_preview_key(full, size, 8);
        assert!(small.scale < full.scale);
        frame(&mut app, &ctx, viewport, vec![]);
        drain(&mut app);
        assert!(app.tabs[1].rasters.contains_key(&small));
        let original = app.tabs[1].rasters[&small].texture.id();
        frame(&mut app, &ctx, viewport, vec![]);
        assert!(app.tabs[1].pending.is_empty());
        assert!(!app.tabs[1].rasters.contains_key(&full));
        assert_eq!(app.tabs[1].rasters[&small].texture.id(), original);
        let position = app.tabs[1].document_view.unwrap().1;
        app.reading_memory.preview_until = Some(Instant::now() - Duration::from_millis(1));
        frame(&mut app, &ctx, viewport, vec![]);
        drain(&mut app);
        frame(&mut app, &ctx, viewport, vec![]);
        let tab = &app.tabs[1];
        assert!(tab.rasters.contains_key(&full));
        assert_eq!(tab.document_view.unwrap().1, position);
        assert!(tab.zoom == Zoom::Scale(3.));
        assert_eq!(tab.page, 0);
    }

    #[test]
    fn rapid_switch_avoids_a_second_render_when_full_pages_fit() {
        let size = PageSize {
            width: 400.,
            height: 500.,
        };
        let full = viewer::raster_key(0, size, 3., false);
        assert_eq!(tab_preview_key(full, size, 15), full);
        // The same view on a Retina display, or with more tabs, no longer fits.
        let retina = viewer::raster_key(0, size, 6., false);
        assert!(tab_preview_key(retina, size, 15).scale < retina.scale);
        assert!(tab_preview_key(full, size, 32).scale < full.scale);
    }

    #[test]
    fn tab_previews_respect_the_shared_budget_and_never_upscale() {
        for count in [2, 8, 16, 32, 64] {
            for size in [
                PageSize {
                    width: 595.,
                    height: 842.,
                },
                PageSize {
                    width: 1200.,
                    height: 480.,
                },
            ] {
                for zoom in [0.25, 1., 3., 8.] {
                    let full = viewer::raster_key(0, size, zoom, false);
                    let preview = tab_preview_key(full, size, count);
                    let scale = preview.scale as f32 / 100.;
                    assert!(preview.scale <= full.scale);
                    let pixels = (size.width * scale).ceil() * (size.height * scale).ceil();
                    assert!(count * pixels as usize * 4 <= CACHE_BUDGET);
                }
            }
        }
    }

    fn fixture() -> Vec<u8> {
        let mut pdf = Document::with_version("1.7");
        let root = pdf.new_object_id();
        let font = pdf.add_object(
            dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" },
        );
        let mut kids = vec![];
        for (i, (width, height)) in [(595, 842), (1190, 842), (420, 842)]
            .into_iter()
            .enumerate()
        {
            let text = format!(
                "BT /F1 28 Tf 48 740 Td (Reading test - page {}) Tj 0 -48 Td /F1 14 Tf (First page sets the zoom. Up and Down change pages.) Tj ET",
                i + 1
            );
            let stream = pdf.add_object(Stream::new(dictionary! {}, text.into_bytes()));
            let page = pdf.add_object(dictionary! {
                "Type" => "Page", "Parent" => root,
                "MediaBox" => vec![0.into(), 0.into(), width.into(), height.into()],
                "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
                "Contents" => stream,
            });
            kids.push(Object::Reference(page));
        }
        pdf.objects.insert(
            root,
            dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => 3 }.into(),
        );
        let catalog = pdf.add_object(dictionary! { "Type" => "Catalog", "Pages" => root });
        pdf.trailer.set("Root", catalog);
        let mut bytes = vec![];
        pdf.save_to(&mut bytes).unwrap();
        bytes
    }
    fn frame(
        app: &mut Viewer,
        ctx: &egui::Context,
        size: egui::Vec2,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let modifiers = events
            .iter()
            .find_map(|e| match e {
                egui::Event::Key { modifiers, .. } => Some(*modifiers),
                _ => None,
            })
            .unwrap_or_default();
        ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), size)),
                max_texture_side: Some(8192),
                events,
                modifiers,
                ..Default::default()
            },
            |ctx| app.update(ctx, &mut eframe::Frame::_new_kittest()),
        )
    }
    fn key(key: egui::Key, modifiers: egui::Modifiers) -> Vec<egui::Event> {
        [true, false]
            .into_iter()
            .map(|pressed| egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            })
            .collect()
    }
    fn loaded() -> (tempfile::TempDir, Viewer, egui::Context) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Reading.pdf");
        let bytes = fixture();
        std::fs::write(&path, &bytes).unwrap();
        if let Some(proof) = std::env::var_os("MYPDF_READING_PROOF_DIR") {
            let proof = PathBuf::from(proof);
            std::fs::create_dir_all(&proof).unwrap();
            std::fs::write(proof.join("Reading.pdf"), &bytes).unwrap();
        }
        let ctx = egui::Context::default();
        let mut app = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            vec![path],
        );
        let end = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while app.tabs[0].document_view.is_none() {
            assert!(std::time::Instant::now() < end);
            frame(&mut app, &ctx, vec2(1200., 820.), vec![]);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        (dir, app, ctx)
    }

    #[test]
    fn book_cover_rtl_keyboard_animation_and_finger_swipe() {
        let (_dir, mut app, ctx) = loaded();
        let size = vec2(1200., 820.);
        let t = &mut app.tabs[0];
        assert_eq!(t.page_layout, PageLayout::Continuous);
        assert!(!theme::page_curl());
        t.choose_layout(PageLayout::Book);
        for _ in 0..3 {
            frame(&mut app, &ctx, size, vec![]);
        }
        let layout = app.tabs[0].document_layout.as_ref().unwrap();
        assert!(layout.rects[0].is_positive() && !layout.rects[1].is_positive());
        assert!(layout.rects[0].left() > layout.size.x / 2.);
        frame(
            &mut app,
            &ctx,
            size,
            key(egui::Key::ArrowRight, egui::Modifiers::NONE),
        );
        assert_eq!(app.tabs[0].page, 1);
        assert!(app.tabs[0].turn_animation.is_none());
        let r = &app.tabs[0].document_layout.as_ref().unwrap().rects;
        assert!(r[1].right() < r[2].left());
        app.tabs[0].reading_options.rtl = true;
        theme::set_page_curl(true).unwrap();
        frame(&mut app, &ctx, size, vec![]);
        let r = &app.tabs[0].document_layout.as_ref().unwrap().rects;
        assert!(r[2].right() < r[1].left());
        let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !app.tabs[0]
            .rasters
            .keys()
            .any(|k| k.page == 1 && !k.thumbnail)
        {
            assert!(std::time::Instant::now() < end);
            frame(&mut app, &ctx, size, vec![]);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        frame(
            &mut app,
            &ctx,
            size,
            key(egui::Key::ArrowRight, egui::Modifiers::NONE),
        );
        assert_eq!(app.tabs[0].page, 0);
        assert!(app.tabs[0].turn_animation.is_some());
        theme::set_page_curl(false).unwrap();
        let center = app.tabs[0].document_view.unwrap().0.center();
        use egui::TouchPhase::*;
        for (phase, x) in [(Start, -110.), (Move, -40.), (End, 15.)] {
            frame(
                &mut app,
                &ctx,
                size,
                vec![egui::Event::Touch {
                    device_id: egui::TouchDeviceId(9),
                    id: egui::TouchId(4),
                    phase,
                    pos: center + vec2(x, 0.),
                    force: None,
                }],
            );
        }
        frame(&mut app, &ctx, size, vec![]);
        assert_eq!(app.tabs[0].page, 1);
        assert!(app.tabs[0].turn_animation.is_none());
    }

    #[test]
    fn curl_setting_controls_single_and_horizontal_steps_without_animating_free_scroll() {
        let (_dir, mut app, ctx) = loaded();
        let size = vec2(1200., 820.);
        for mode in [PageLayout::Single, PageLayout::Horizontal] {
            app.tabs[0].choose_layout(mode);
            app.tabs[0].jump(0);
            frame(&mut app, &ctx, size, vec![]);
            theme::set_page_curl(true).unwrap();
            let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
            loop {
                frame(&mut app, &ctx, size, vec![]);
                if app.tabs[0]
                    .rasters
                    .keys()
                    .any(|k| k.page == 0 && !k.thumbnail)
                    && app.tabs[0].pending.is_empty()
                {
                    break;
                }
                assert!(std::time::Instant::now() < end);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            assert!(app.tabs[0].turn_animation.is_none());
            frame(
                &mut app,
                &ctx,
                size,
                key(egui::Key::ArrowRight, egui::Modifiers::NONE),
            );
            assert_eq!(app.tabs[0].page, 1);
            assert!(app.tabs[0].turn_animation.is_some(), "{mode:?}");
            theme::set_page_curl(false).unwrap();
            frame(&mut app, &ctx, size, vec![]);
            assert!(app.tabs[0].turn_animation.is_none());
            frame(
                &mut app,
                &ctx,
                size,
                key(egui::Key::ArrowLeft, egui::Modifiers::NONE),
            );
            assert_eq!(app.tabs[0].page, 0);
            assert!(app.tabs[0].turn_animation.is_none());
        }
    }

    #[test]
    fn grids_cover_every_page_once_and_fit_mixed_paper_sizes() {
        let pages: Vec<_> = (0..37)
            .map(|i| {
                if i % 3 == 0 {
                    PageSize {
                        width: 820.,
                        height: 580.,
                    }
                } else {
                    PageSize {
                        width: 595.,
                        height: 842.,
                    }
                }
            })
            .collect();
        for grid in [0, 1, 2, 4, 6, 8, 12, 16] {
            let options = ReadingOptions {
                grid,
                ..Default::default()
            };
            for view in [vec2(720., 520.), vec2(1750., 1000.)] {
                let mut seen = vec![];
                let mut at = 0;
                while at < pages.len() {
                    let layout = Layout::arrange_with(
                        &pages,
                        Zoom::Page,
                        view,
                        PageLayout::Grid,
                        at,
                        options,
                    );
                    let group = PageLayout::Grid.group(at, options, view);
                    assert_eq!(group.0, at);
                    if grid != 0 {
                        assert_eq!(group.1, grid as usize);
                    }
                    for (i, r) in layout
                        .rects
                        .iter()
                        .enumerate()
                        .filter(|(_, r)| r.is_positive())
                    {
                        assert!(Rect::from_min_size(pos2(0., 0.), view).contains_rect(*r));
                        assert!(
                            !layout.rects[..i]
                                .iter()
                                .any(|o| o.is_positive() && r.intersects(*o))
                        );
                        assert_eq!(layout.page_at(r.center().to_vec2()), i);
                        seen.push(i);
                    }
                    at += group.1;
                }
                assert_eq!(seen, (0..pages.len()).collect::<Vec<_>>());
            }
        }
    }

    #[test]
    fn grid_double_click_escape_and_book_edge_drag() {
        let (_dir, mut app, ctx) = loaded();
        let size = vec2(1200., 820.);
        app.tabs[0].choose_layout(PageLayout::Grid);
        for _ in 0..3 {
            frame(&mut app, &ctx, size, vec![]);
        }
        let position = |t: &Tab, page: usize| {
            let (view, offset, _) = t.document_view.unwrap();
            t.document_layout.as_ref().unwrap().rects[page].translate(view.min.to_vec2() - offset)
        };
        let mouse = |app: &mut Viewer, pos, pressed| {
            frame(
                app,
                &ctx,
                size,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            )
        };
        let pos = position(&app.tabs[0], 2).center();
        for down in [true, false, true, false] {
            mouse(&mut app, pos, down);
        }
        frame(&mut app, &ctx, size, vec![]);
        assert_eq!(app.tabs[0].page, 2);
        assert_eq!(app.tabs[0].page_layout, PageLayout::Single);
        frame(
            &mut app,
            &ctx,
            size,
            key(egui::Key::Escape, egui::Modifiers::NONE),
        );
        assert_eq!(app.tabs[0].page_layout, PageLayout::Grid);
        assert_eq!(app.tabs[0].page, 2);
        app.tabs[0].jump(0);
        app.tabs[0].choose_layout(PageLayout::Book);
        for _ in 0..3 {
            frame(&mut app, &ctx, size, vec![]);
        }
        let pos = position(&app.tabs[0], 0).right_center() - vec2(7., 0.);
        mouse(&mut app, pos, true);
        frame(
            &mut app,
            &ctx,
            size,
            vec![egui::Event::PointerMoved(pos - vec2(90., 0.))],
        );
        mouse(&mut app, pos - vec2(110., 0.), false);
        assert_eq!(app.tabs[0].page, 1);
    }

    #[test]
    fn horizontal_wheel_and_saved_offset_survive_reopening() {
        let (_dir, mut app, ctx) = loaded();
        let size = vec2(1200., 820.);
        app.tabs[0].choose_layout(PageLayout::Horizontal);
        app.tabs[0].jump(1);
        for _ in 0..4 {
            frame(&mut app, &ctx, size, vec![]);
        }
        let tab = &app.tabs[0];
        let (view, offset, _) = tab.document_view.unwrap();
        let layout = tab.document_layout.as_ref().unwrap();
        assert!(
            layout.rects[0].right() < layout.rects[1].left()
                && layout.rects[1].right() < layout.rects[2].left()
        );
        assert_eq!(tab.page, 1);
        frame(
            &mut app,
            &ctx,
            size,
            vec![
                egui::Event::PointerMoved(view.center()),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0., -18.),
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        for _ in 0..15 {
            frame(&mut app, &ctx, size, vec![]);
        }
        let moved = app.tabs[0].document_view.unwrap().1.x;
        assert!(moved > offset.x + 2., "{moved} {offset:?}");
        app.remember_reading(&ctx, true);
        let path = app.tabs[0].path.clone();
        app.close(0);
        app.open(path, &ctx);
        let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while app.tabs[0].document_view.is_none() {
            assert!(std::time::Instant::now() < end);
            frame(&mut app, &ctx, size, vec![]);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        for _ in 0..4 {
            frame(&mut app, &ctx, size, vec![]);
        }
        assert_eq!(app.tabs[0].page_layout, PageLayout::Horizontal);
        assert_eq!(app.tabs[0].page, 1);
        assert!((app.tabs[0].document_view.unwrap().1.x - moved).abs() < 2.);
    }

    #[test]
    fn first_page_sets_fit_zoom_and_later_sizes_do_not_change_it() {
        let (_dir, mut app, ctx) = loaded();
        for _ in 0..3 {
            frame(&mut app, &ctx, vec2(1200., 820.), vec![]);
        }
        let fit = |app: &Viewer| {
            let tab = &app.tabs[0];
            let layout = tab.document_layout.as_ref().unwrap();
            let (view, offset, _) = tab.document_view.unwrap();
            assert!((layout.rects[0].width() - (view.width() - GUTTER * 2.)).abs() < 1.);
            assert!(
                (layout.rects[0].left() - offset.x - GUTTER).abs() < 1.,
                "reference page centered"
            );
            assert!(
                layout
                    .rects
                    .iter()
                    .zip(&tab.pages)
                    .all(|(r, p)| (r.width() / p.width - tab.scale).abs() < 0.001),
                "one zoom for every page"
            );
        };
        fit(&app);
        let first_scale = app.tabs[0].scale;
        app.tabs[0].jump(1);
        for _ in 0..3 {
            frame(&mut app, &ctx, vec2(1200., 820.), vec![]);
        }
        assert_eq!(app.tabs[0].page, 1);
        assert_eq!(app.tabs[0].scale, first_scale);
        fit(&app);
        // Changing panels and window width must not require a page jump
        // to restore centered Fit Width.
        app.sidebar = false;
        for _ in 0..3 {
            frame(&mut app, &ctx, vec2(1400., 900.), vec![]);
        }
        fit(&app);
        assert!(app.tabs[0].scale > first_scale);
        app.action("actual", &ctx);
        for _ in 0..3 {
            frame(&mut app, &ctx, vec2(1000., 760.), vec![]);
        }
        assert_eq!(app.tabs[0].scale, 1., "manual zoom is retained on resize");
        app.action("fit_page", &ctx);
        for _ in 0..3 {
            frame(&mut app, &ctx, vec2(1200., 820.), vec![]);
        }
        let tab = &app.tabs[0];
        let layout = tab.document_layout.as_ref().unwrap();
        let (view, _, _) = tab.document_view.unwrap();
        assert!(layout.rects[0].height() <= view.height() - 2. * GAP + 1.);
        assert!((layout.rects[1].width() / tab.pages[1].width - tab.scale).abs() < 0.001);
    }

    fn click_toolbar(app: &mut Viewer, ctx: &egui::Context, size: egui::Vec2, label: &str) {
        use crate::desktop::tests::{click_event, test_button_center};
        let at = test_button_center(&frame(app, ctx, size, vec![]), label);
        for pressed in [true, false] {
            frame(app, ctx, size, click_event(at, pressed));
        }
        for _ in 0..4 {
            frame(app, ctx, size, vec![]);
        }
    }

    fn pick_fit_width(app: &mut Viewer, ctx: &egui::Context, size: egui::Vec2) {
        use crate::desktop::tests::{click_event, test_button_center};
        let output = frame(app, ctx, size, vec![]);
        let minus = test_button_center(&output, "Zoom out");
        let plus = test_button_center(&output, "Zoom in");
        let picker = minus.lerp(plus, 0.5);
        for pressed in [true, false] {
            frame(app, ctx, size, click_event(picker, pressed));
        }
        click_toolbar(app, ctx, size, "Fit width");
        assert!(app.tabs[0].zoom == Zoom::Width);
    }

    fn fitted_scale(tab: &Tab, anchor: (usize, egui::Vec2)) -> f32 {
        tab.assert_canvas_anchor(anchor);
        let (view, offset, _) = tab.document_view.unwrap();
        let page = tab.document_layout.as_ref().unwrap().rects[anchor.0];
        assert!(
            (page.left() - offset.x - GUTTER).abs() < 1.
                && (page.right() - offset.x + GUTTER - view.width()).abs() < 1.,
            "page width {}, available {}",
            page.width(),
            view.width() - 2. * GUTTER
        );
        assert!(tab.fitting_width());
        tab.scale
    }

    #[test]
    fn edit_refits_a_wider_sheet_after_scrolling_but_respects_manual_zoom() {
        let (_dir, mut app, ctx) = loaded();
        ctx.enable_accesskit();
        let size = vec2(1200., 820.);
        let click = |app: &mut Viewer, label| click_toolbar(app, &ctx, size, label);
        app.sidebar = false;
        let initial = app.tabs[0].scale;
        app.tabs[0].jump = Some((1, Some(150.)));
        for _ in 0..3 {
            frame(&mut app, &ctx, size, vec![]);
        }
        assert_eq!(app.tabs[0].scale, initial);
        let anchor = app.tabs[0].canvas_anchor();
        assert_eq!(anchor.0, 1);
        click(&mut app, "Edit");
        let edit = fitted_scale(&app.tabs[0], anchor);
        click(&mut app, "Read");
        assert!(fitted_scale(&app.tabs[0], anchor) > edit);
        app.action("actual", &ctx);
        click(&mut app, "Edit");
        assert_eq!(app.tabs[0].scale, 1.);
        assert!(!app.tabs[0].fitting_width());
    }

    #[test]
    fn fit_width_follows_the_inspector_when_switching_into_and_out_of_edit() {
        use editing::Mode;
        let (_dir, mut app, ctx) = loaded();
        ctx.enable_accesskit();
        let size = vec2(1420., 760.);
        let click = |app: &mut Viewer, label| click_toolbar(app, &ctx, size, label);
        app.sidebar = true;
        app.inspector = false;
        app.tabs[0].jump = Some((1, Some(138.)));
        pick_fit_width(&mut app, &ctx, size);
        let anchor = app.tabs[0].canvas_anchor();
        assert_eq!(anchor.0, 1);
        let check = |app: &Viewer, mode| {
            assert_eq!(app.editor.mode, mode);
            fitted_scale(&app.tabs[0], anchor)
        };
        let read = check(&app, Mode::Read);
        click(&mut app, "Edit");
        assert!(app.inspector);
        let edit = check(&app, Mode::Edit);
        assert!(edit < read);
        click(&mut app, "Read");
        assert_eq!(check(&app, Mode::Read), read);
        // The inspector toggle stays on, even when Read has no inspector.
        assert!(app.inspector);
        click(&mut app, "Edit");
        assert_eq!(check(&app, Mode::Edit), edit);
        click(&mut app, "Annotate");
        check(&app, Mode::Annotate);
        click(&mut app, "Edit");
        assert_eq!(check(&app, Mode::Edit), edit);
        click(&mut app, "Float right panel");
        assert_eq!(check(&app, Mode::Edit), read);
        click(&mut app, "Read");
        click(&mut app, "Edit");
        assert_eq!(check(&app, Mode::Edit), read);
    }

    #[test]
    fn zoom_picker_fits_the_current_sheet_between_fixed_panels_and_preserves_the_reading_line() {
        use crate::desktop::tests::click_event;
        let (_dir, mut app, ctx) = loaded();
        ctx.enable_accesskit();
        let size = vec2(1420., 760.);
        let settle = |app: &mut Viewer| {
            for _ in 0..4 {
                frame(app, &ctx, size, vec![]);
            }
        };
        let click = |app: &mut Viewer, label| click_toolbar(app, &ctx, size, label);
        app.editor.mode = editing::Mode::Edit;
        app.sidebar = false;
        app.inspector = false;
        app.action("zoom_in", &ctx);
        app.tabs[0].jump = Some((1, Some(138.)));
        settle(&mut app);
        let anchor = app.tabs[0].canvas_anchor();
        assert_eq!(anchor.0, 1);
        let fitted = |app: &Viewer| fitted_scale(&app.tabs[0], anchor);
        pick_fit_width(&mut app, &ctx, size);
        let full = fitted(&app);
        click(&mut app, "Toggle left panel");
        let left = fitted(&app);
        assert!(left < full);
        click(&mut app, "Toggle right panel");
        let both = fitted(&app);
        assert!(both < left);
        click(&mut app, "Toggle left panel");
        let right = fitted(&app);
        assert!(right > both && right < full);
        click(&mut app, "Toggle right panel");
        assert_eq!(fitted(&app), full);

        app.action("actual", &ctx);
        click(&mut app, "Toggle right panel");
        click(&mut app, "Toggle left panel");
        assert_eq!(app.tabs[0].scale, 1.);
        assert!(!app.tabs[0].fitting_width());
        pick_fit_width(&mut app, &ctx, size);
        assert_eq!(app.tabs[0].scale, both);
        // Widen the docked Navigation panel without changing either toggle.
        let edge = app.tabs[0].document_view.unwrap().0.left_center() - vec2(8., 0.);
        let wider = edge + vec2(48., 0.);
        frame(&mut app, &ctx, size, click_event(edge, true));
        frame(&mut app, &ctx, size, vec![egui::Event::PointerMoved(wider)]);
        frame(&mut app, &ctx, size, click_event(wider, false));
        settle(&mut app);
        assert!(app.tabs[0].scale < both);
        assert!(app.tabs[0].fitting_width());
        click(&mut app, "Float left panel");
        assert_eq!(app.tabs[0].scale, right);
        click(&mut app, "Float right panel");
        assert_eq!(app.tabs[0].scale, full);
        click(&mut app, "Minimize Navigation to toolbar");
        click(&mut app, "Minimize Inspector to toolbar");
        assert_eq!(app.tabs[0].scale, full);
    }

    #[test]
    fn read_forms_and_annotate_keep_zoom_and_position_until_an_explicit_refit() {
        use editing::Mode;
        let (_dir, mut app, ctx) = loaded();
        let size = vec2(1420., 900.);
        let render = |app: &mut Viewer, size| {
            for _ in 0..4 {
                frame(app, &ctx, size, vec![]);
            }
        };
        app.sidebar = false;
        app.inspector = true;
        let source = app.tabs[0].bytes.as_ref().unwrap().clone();
        for zoom in ["fit_width", "fit_page", "actual"] {
            app.editor.mode = Mode::Read;
            app.action(zoom, &ctx);
            render(&mut app, size);
            app.tabs[0].jump = Some((1, Some(117.)));
            render(&mut app, size);
            let tab = &app.tabs[0];
            let start = tab.canvas_anchor();
            let scale = tab.scale;
            let selected_zoom = tab.zoom;
            assert_eq!(start.0, 1);
            for mode in [
                Mode::Forms,
                Mode::Annotate,
                Mode::Read,
                Mode::Annotate,
                Mode::Forms,
            ] {
                app.editor.mode = mode;
                render(&mut app, size);
                let tab = &app.tabs[0];
                assert_eq!(tab.scale, scale, "{zoom}, {mode:?}");
                assert!(
                    tab.zoom == selected_zoom,
                    "the zoom control keeps the selected mode"
                );
                tab.assert_canvas_anchor(start);
                assert!(Arc::ptr_eq(&source, tab.bytes.as_ref().unwrap()));
            }
            app.action(zoom, &ctx);
            render(&mut app, size);
            if zoom != "actual" {
                assert!(
                    app.tabs[0].scale < scale,
                    "{zoom} refits to the Forms viewport"
                );
            }
        }

        // Leaving Forms for the taller Read view can otherwise clamp the scroll
        // offset near the end, even when the magnification is already fixed.
        let last = app.tabs[0].pages.len() - 1;
        app.tabs[0].jump = Some((last, Some(app.tabs[0].pages[last].height)));
        render(&mut app, size);
        let end = app.tabs[0].canvas_anchor();
        assert_eq!(end.0, last);
        app.editor.mode = Mode::Read;
        render(&mut app, size);
        app.tabs[0].assert_canvas_anchor(end);

        app.action("fit_width", &ctx);
        render(&mut app, size);
        app.editor.mode = Mode::Forms;
        render(&mut app, size);
        let held = app.tabs[0].scale;
        render(&mut app, vec2(1850., 960.));
        assert!(
            app.tabs[0].scale > held,
            "resizing the window resumes fitting"
        );
    }

    #[test]
    fn read_arrows_turn_one_page_and_leave_fields_dialogs_and_editing_alone() {
        let (_dir, mut app, ctx) = loaded();
        let revision = app.tabs[0].session.as_ref().unwrap().revision();
        for (key_code, expected) in [
            (egui::Key::ArrowUp, 0),
            (egui::Key::ArrowDown, 1),
            (egui::Key::ArrowDown, 2),
            (egui::Key::ArrowDown, 2),
            (egui::Key::ArrowUp, 1),
            (egui::Key::ArrowUp, 0),
        ] {
            frame(
                &mut app,
                &ctx,
                vec2(1200., 820.),
                key(key_code, egui::Modifiers::NONE),
            );
            assert_eq!(app.tabs[0].page, expected);
            for _ in 0..3 {
                frame(&mut app, &ctx, vec2(1200., 820.), vec![]);
            }
            assert_eq!(
                app.tabs[0].page, expected,
                "no second egui scroll after turning a page"
            );
        }
        frame(
            &mut app,
            &ctx,
            vec2(1200., 820.),
            key(egui::Key::ArrowDown, egui::Modifiers::SHIFT),
        );
        assert_eq!(app.tabs[0].page, 0);
        app.editor.mode = editing::Mode::Draw;
        frame(
            &mut app,
            &ctx,
            vec2(1200., 820.),
            key(egui::Key::ArrowDown, egui::Modifiers::NONE),
        );
        assert_eq!(app.tabs[0].page, 0);
        app.editor.mode = editing::Mode::Read;
        app.digital.open = true;
        frame(
            &mut app,
            &ctx,
            vec2(1200., 820.),
            key(egui::Key::ArrowDown, egui::Modifiers::NONE),
        );
        assert_eq!(app.tabs[0].page, 0);
        app.digital.open = false;
        app.action("find", &ctx);
        for _ in 0..3 {
            frame(&mut app, &ctx, vec2(1200., 820.), vec![]);
        }
        assert!(ctx.wants_keyboard_input());
        frame(
            &mut app,
            &ctx,
            vec2(1200., 820.),
            key(egui::Key::ArrowDown, egui::Modifiers::NONE),
        );
        assert_eq!(app.tabs[0].page, 0, "search field owns its arrows");
        assert_eq!(app.tabs[0].session.as_ref().unwrap().revision(), revision);
    }

    #[test]
    fn resizing_and_pinching_keep_the_pdf_point_on_a_later_page() {
        let pages = [
            PageSize {
                width: 600.,
                height: 800.,
            },
            PageSize {
                width: 1200.,
                height: 800.,
            },
        ];
        let before = Layout::new(&pages, Zoom::Width, vec2(900., 700.));
        for zoom in [Zoom::Width, Zoom::Scale(2.)] {
            let after = Layout::new(&pages, zoom, vec2(1100., 700.));
            let pdf_point = vec2(700., 350.);
            let pointer = vec2(450., 300.);
            let offset = before.rects[1].min.to_vec2() + pdf_point * before.scale - pointer;
            let next = before.anchored_offset(&after, offset, pointer);
            let same = (next + pointer - after.rects[1].min.to_vec2()) / after.scale;
            assert!((same - pdf_point).length() < 0.01);
        }
        let single = Layout::new(&pages[..1], Zoom::Width, vec2(900., 700.));
        assert_eq!(
            single.size.x, 900.,
            "fit width creates no horizontal overflow for uniform pages"
        );
    }
    #[test]
    fn single_and_facing_views_preserve_page_indices_and_uniform_scale() {
        let pages = [
            PageSize {
                width: 595.,
                height: 842.,
            },
            PageSize {
                width: 842.,
                height: 595.,
            },
            PageSize {
                width: 595.,
                height: 842.,
            },
        ];
        let single = Layout::arrange(
            &pages,
            Zoom::Width,
            vec2(1000., 800.),
            PageLayout::Single,
            1,
        );
        assert!(!single.rects[0].is_positive());
        assert!(single.rects[1].is_positive());
        assert_eq!(single.page_at(vec2(400., 100.)), 1);
        let facing = Layout::arrange(
            &pages,
            Zoom::Width,
            vec2(1000., 800.),
            PageLayout::Facing,
            0,
        );
        assert_eq!(facing.rects[0].top(), facing.rects[1].top());
        assert!(facing.rects[0].right() < facing.rects[1].left());
        assert!(facing.rects[2].top() > facing.rects[0].bottom());
        assert!((facing.rects[1].width() / 842. - facing.scale).abs() < 0.001);
        assert_eq!(facing.page_at(facing.rects[1].center().to_vec2()), 1);
    }
    #[test]
    fn scrolling_defers_disk_state_and_close_flushes_even_if_source_is_temporarily_unavailable() {
        let (_dir, mut app, ctx) = loaded();
        app.remember_reading(&ctx, true);
        let path = app.tabs[0].path.clone();
        let baseline = app.home.reading(&path);
        for (page, scale) in [(1, 1.25), (2, 1.5)] {
            app.tabs[0].zoom = Zoom::Scale(scale);
            app.tabs[0].jump(page);
            frame(&mut app, &ctx, vec2(1200., 820.), vec![]);
        }
        let latest = app.tabs[0].view_preferences.clone();
        assert_ne!(Some(latest.clone()), baseline);
        assert_eq!(app.home.reading(&path), baseline);
        assert_eq!(app.reading_memory.pending[&path], latest);
        let temporary = path.with_extension("temporarily-unavailable");
        std::fs::rename(&path, &temporary).unwrap();
        let id = app.tabs[0].id;
        app.request_close(Some(id), &ctx);
        assert_eq!(app.home.reading(&path), Some(latest.clone()));
        assert!(app.reading_memory.pending.is_empty());
        std::fs::rename(&temporary, &path).unwrap();
        app.open(path, &ctx);
        let end = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while app.tabs[0].pages.is_empty() {
            assert!(std::time::Instant::now() < end);
            frame(&mut app, &ctx, vec2(1200., 820.), vec![]);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        frame(&mut app, &ctx, vec2(1200., 820.), vec![]);
        assert_eq!(app.tabs[0].page, latest.page);
        assert!(app.tabs[0].zoom == Zoom::Scale(latest.scale.unwrap()));
    }

    #[test]
    fn quiet_frame_saves_latest_reading_state_and_approved_exit_flushes_workspace() {
        let (_dir, mut app, ctx) = loaded();
        app.remember_reading(&ctx, true);
        app.workspace.invalidate();
        app.remember_workspace(&ctx);
        let workspace_file = app.workspace.root.join("workspace.json");
        let previous_workspace = std::fs::read(&workspace_file).unwrap();
        let path = app.tabs[0].path.clone();
        let previous_reading = app.home.reading(&path);
        app.tabs[0].zoom = Zoom::Scale(1.75);
        app.tabs[0].jump(1);
        frame(&mut app, &ctx, vec2(1200., 820.), vec![]);
        let latest = app.tabs[0].view_preferences.clone();
        assert_ne!(Some(latest.clone()), previous_reading);
        assert_eq!(app.home.reading(&path), previous_reading);
        assert_eq!(std::fs::read(&workspace_file).unwrap(), previous_workspace);
        let now = std::time::Instant::now();
        app.reading_memory.changed = Some(now - READING_SAVE_QUIET);
        app.reading_memory.written = Some(now - READING_SAVE_RETRY);
        app.remember_reading(&ctx, false);
        assert_eq!(app.home.reading(&path), Some(latest.clone()));
        assert!(app.reading_memory.pending.is_empty());
        // Approved exit must bypass both the workspace interval and navigation debounce.
        app.reading_memory.changed = Some(std::time::Instant::now());
        app.exit_approved = true;
        app.remember_workspace(&ctx);
        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&workspace_file).unwrap()).unwrap();
        assert_eq!(
            serde_json::from_value::<mypdf_milestone0::home::ReadingState>(
                saved["tabs"][0]["view"].clone()
            )
            .unwrap(),
            latest
        );
    }

    #[test]
    fn back_forward_and_saved_reading_position_return_to_the_same_place() {
        let (_dir, mut app, ctx) = loaded();
        let size = vec2(1200., 820.);
        app.tabs[0].jump(1);
        frame(&mut app, &ctx, size, vec![]);
        app.tabs[0].jump(2);
        frame(&mut app, &ctx, size, vec![]);
        app.tabs[0].history_step(false);
        frame(&mut app, &ctx, size, vec![]);
        assert_eq!(app.tabs[0].page, 1);
        app.tabs[0].history_step(true);
        frame(&mut app, &ctx, size, vec![]);
        assert_eq!(app.tabs[0].page, 2);
        app.sidebar = false;
        app.tabs[0].zoom = Zoom::Scale(1.25);
        app.tabs[0].page_layout = PageLayout::Single;
        frame(&mut app, &ctx, size, vec![]);
        app.remember_reading(&ctx, true);
        let state = app.home.reading(&app.tabs[0].path).unwrap();
        assert_eq!(state.page, 2);
        assert_eq!(state.scale, Some(1.25));
        assert!(!state.sidebar);
        assert_eq!(state.layout, 1);
        let path = app.tabs[0].path.clone();
        app.close(0);
        app.open(path, &ctx);
        let end = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while app.tabs[0].pages.is_empty() {
            assert!(std::time::Instant::now() < end);
            frame(&mut app, &ctx, size, vec![]);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        frame(&mut app, &ctx, size, vec![]);
        assert_eq!(app.tabs[0].page, 2);
        assert!(app.tabs[0].zoom == Zoom::Scale(1.25));
        assert!(!app.sidebar);
    }
}

const READING_SAVE_QUIET: std::time::Duration = std::time::Duration::from_millis(600);
pub(super) const READING_SAVE_CHECKPOINT: std::time::Duration = std::time::Duration::from_secs(10);
const READING_SAVE_RETRY: std::time::Duration = std::time::Duration::from_secs(1);
// Keep budgeted previews while cycling, then restore sharp pages after
// about two quiet frames at 60 Hz. Use the same interval for both edges
// so switching again after the sharp page arrives starts a fresh burst.
const RAPID_TAB_INTERVAL: std::time::Duration = std::time::Duration::from_millis(32);

#[derive(Default)]
pub(super) struct Memory {
    active: Option<u64>,
    last_switch: Option<std::time::Instant>,
    preview_until: Option<std::time::Instant>,
    pub(super) pending: HashMap<PathBuf, mypdf_milestone0::home::ReadingState>,
    pending_since: Option<std::time::Instant>,
    changed: Option<std::time::Instant>,
    written: Option<std::time::Instant>,
}
impl Memory {
    fn switched(&mut self, now: std::time::Instant) {
        // Leave a single switch at full quality. During a burst, avoid
        // repeatedly evicting the pages we are about to visit again.
        self.preview_until = self
            .last_switch
            .filter(|&last| now.saturating_duration_since(last) < RAPID_TAB_INTERVAL)
            .map(|_| now + RAPID_TAB_INTERVAL);
        self.last_switch = Some(now);
        // Keep atomic preference writes off the interactive frame. The
        // existing checkpoint and exit flush still apply during long bursts.
        self.changed = Some(now);
    }

    pub(super) fn switching(&self, ctx: &egui::Context) -> bool {
        if let Some(delay) = self
            .preview_until
            .and_then(|end| end.checked_duration_since(std::time::Instant::now()))
        {
            ctx.request_repaint_after(delay);
            return true;
        }
        false
    }

    fn queue(
        &mut self,
        path: PathBuf,
        state: mypdf_milestone0::home::ReadingState,
        now: std::time::Instant,
    ) {
        if self.pending.is_empty() {
            self.pending_since = Some(now);
        }
        self.changed = Some(now);
        self.pending.insert(path, state);
    }
    pub(super) fn settling(&self, now: std::time::Instant) -> bool {
        self.changed
            .is_some_and(|at| now.saturating_duration_since(at) < READING_SAVE_QUIET)
    }
    fn save_delay(&self, now: std::time::Instant) -> std::time::Duration {
        let remaining = |at: Option<std::time::Instant>, interval: std::time::Duration| {
            interval.saturating_sub(at.map_or(interval, |at| now.saturating_duration_since(at)))
        };
        remaining(self.changed, READING_SAVE_QUIET)
            .min(remaining(self.pending_since, READING_SAVE_CHECKPOINT))
            .max(remaining(self.written, READING_SAVE_RETRY))
    }
    fn persist(
        &mut self,
        now: std::time::Instant,
        save: impl FnOnce(&[(PathBuf, mypdf_milestone0::home::ReadingState)]) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        let states: Vec<_> = self
            .pending
            .iter()
            .map(|(p, s)| (p.clone(), s.clone()))
            .collect();
        self.written = Some(now);
        // Keep the latest positions available for retry if an atomic write fails.
        save(&states)?;
        self.pending.clear();
        self.pending_since = None;
        Ok(())
    }
}
impl Tab {
    fn reading_left(&self) -> f32 {
        self.document_view
            .zip(self.document_layout.as_ref())
            .and_then(|((view, offset, _), l)| {
                l.rects.get(self.page).filter(|r| r.is_positive()).map(|r| {
                    ((offset.x + view.width() * 0.5 - r.center().x) / l.scale * 10.).round() / 10.
                })
            })
            .unwrap_or(0.)
    }
    fn reading_position(&self) -> (usize, f32) {
        let top = self
            .document_view
            .zip(self.document_layout.as_ref())
            .and_then(|((_, offset, _), l)| {
                l.rects
                    .get(self.page)
                    .filter(|r| r.is_positive())
                    .map(|r| ((offset.y - r.top() + GAP) / l.scale).max(0.))
            })
            .unwrap_or(0.);
        (self.page, top)
    }
    pub(super) fn push_history(&mut self) {
        let position = (self.reading_position(), self.reading_left());
        if self.back.last() != Some(&position) {
            self.back.push(position);
        }
        if self.back.len() > 100 {
            self.back.remove(0);
        }
        self.forward.clear();
    }
    pub(super) fn history_step(&mut self, forward: bool) {
        let destination = if forward {
            self.forward.pop()
        } else {
            self.back.pop()
        };
        if let Some(((page, top), left)) = destination {
            let now = (self.reading_position(), self.reading_left());
            self.jump_left = Some(left);
            if forward {
                self.back.push(now);
            } else {
                self.forward.push(now);
            }
            self.page = page.min(self.pages.len().saturating_sub(1));
            self.page_input = (self.page + 1).to_string();
            self.jump = Some((self.page, Some(top)));
        }
    }
}
impl Viewer {
    pub(super) fn restore_reading_panels(&mut self) {
        let active = self.tabs.get(self.active).map(|t| t.id);
        if self.reading_memory.active != active {
            if self.reading_memory.active.is_some() && active.is_some() {
                self.reading_memory.switched(std::time::Instant::now());
            } else {
                self.reading_memory.last_switch = None;
                self.reading_memory.preview_until = None;
            }
            self.reading_memory.active = active;
            if let Some(tab) = self.tabs.get(self.active) {
                self.sidebar = tab.view_preferences.sidebar;
                self.inspector = tab.view_preferences.inspector;
            }
        }
    }
    pub(super) fn remember_reading(&mut self, ctx: &egui::Context, flush: bool) {
        let now = std::time::Instant::now();
        if !self.home.visible
            && self.comparison.is_none()
            && let Some(tab) = self.tabs.get_mut(self.active)
            && !tab.pages.is_empty()
            && tab.document_view.is_some()
            && tab.jump.is_none()
        {
            let (page, top) = tab.reading_position();
            let zoom = tab.grid_return.unwrap_or(tab.zoom);
            let state = mypdf_milestone0::home::ReadingState {
                page,
                top: (top * 10.).round() / 10.,
                scale: if let Zoom::Scale(s) = zoom {
                    Some(s)
                } else {
                    None
                },
                fit_page: zoom == Zoom::Page,
                layout: if tab.grid_return.is_some() {
                    PageLayout::Grid as u8
                } else {
                    tab.page_layout as u8
                },
                options: tab.reading_options,
                left: tab.reading_left(),
                sidebar: self.sidebar,
                inspector: self.inspector,
            };
            if tab.view_preferences != state {
                tab.view_preferences = state.clone();
                self.reading_memory.changed = Some(now);
                // Queue in memory while scrolling; filesystem checks and fsync wait
                // for a quiet frame. Untitled documents have no saved identity.
                if tab.has_destination && tab.path.is_absolute() {
                    self.reading_memory.queue(tab.path.clone(), state, now);
                }
            }
        }
        if self.reading_memory.pending.is_empty() {
            return;
        }
        let delay = self.reading_memory.save_delay(now);
        if !flush && !delay.is_zero() {
            ctx.request_repaint_after(delay);
            return;
        }
        // These are identities of opened, saved documents. A temporary cloud or
        // network metadata failure must not discard their queued reading state.
        let home = &mut self.home;
        if self
            .reading_memory
            .persist(now, |states| home.save_reading(states))
            .is_err()
        {
            ctx.request_repaint_after(READING_SAVE_RETRY);
        }
    }
}

#[cfg(test)]
impl Tab {
    /// PDF coordinate at the top-center of the viewport, independent of zoom
    /// and changes in inspector width.
    pub(super) fn canvas_anchor(&self) -> (usize, egui::Vec2) {
        let (view, offset, _) = self.document_view.unwrap();
        let layout = self.document_layout.as_ref().unwrap();
        let at = offset + vec2(view.width() / 2., 0.);
        let page = layout.page_at(at);
        (page, (at - layout.rects[page].min.to_vec2()) / layout.scale)
    }
    pub(super) fn assert_canvas_anchor(&self, expected: (usize, egui::Vec2)) {
        let actual = self.canvas_anchor();
        assert_eq!(actual.0, expected.0, "The viewport changed pages");
        assert!(
            (actual.1.y - expected.1.y).abs() < 1.,
            "Viewport jumped: {expected:?} -> {actual:?}"
        );
    }
}

#[cfg(test)]
mod persistence_tests {
    use super::*;
    use mypdf_milestone0::home::ReadingState;
    use std::time::{Duration, Instant};

    #[test]
    fn switching_defers_preference_writes_without_delaying_the_checkpoint() {
        let start = Instant::now();
        let mut memory = Memory::default();
        memory.queue("page.pdf".into(), ReadingState::default(), start);
        let first = start + READING_SAVE_QUIET;
        assert!(memory.save_delay(first).is_zero());
        memory.switched(first);
        assert_eq!(memory.save_delay(first), READING_SAVE_QUIET);
        assert!(memory.preview_until.is_none());

        let checkpoint = start + READING_SAVE_CHECKPOINT;
        let mut next = first + RAPID_TAB_INTERVAL / 2;
        while next < checkpoint {
            memory.switched(next);
            assert_eq!(memory.preview_until, Some(next + RAPID_TAB_INTERVAL));
            next += RAPID_TAB_INTERVAL / 2;
        }
        assert!(memory.settling(checkpoint));
        assert!(memory.save_delay(checkpoint).is_zero());
        memory.switched(checkpoint + RAPID_TAB_INTERVAL);
        assert!(memory.preview_until.is_none());
    }

    #[test]
    fn moving_positions_wait_for_quiet_but_long_scrolls_checkpoint() {
        let start = Instant::now();
        let mut memory = Memory::default();
        let path = PathBuf::from("reading.pdf");
        for step in 0..100 {
            let now = start + Duration::from_millis(step * 100);
            memory.queue(
                path.clone(),
                ReadingState {
                    top: step as f32,
                    ..Default::default()
                },
                now,
            );
            assert!(!memory.save_delay(now).is_zero());
        }
        assert!(memory.save_delay(start + READING_SAVE_CHECKPOINT).is_zero());
        let mut saved = vec![];
        memory
            .persist(start + READING_SAVE_CHECKPOINT, |states| {
                saved = states.to_vec();
                Ok(())
            })
            .unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].1.top, 99.);
        assert!(memory.pending.is_empty());
        let next = start + Duration::from_secs(12);
        memory.queue(
            path,
            ReadingState {
                top: 120.,
                ..Default::default()
            },
            next,
        );
        assert_eq!(memory.save_delay(next), READING_SAVE_QUIET);
        assert!(memory.save_delay(next + READING_SAVE_QUIET).is_zero());
    }

    #[test]
    fn failed_checkpoint_retains_latest_positions_for_retry_and_close_flush() {
        let now = Instant::now();
        let mut memory = Memory::default();
        let path = PathBuf::from("reading.pdf");
        memory.queue(
            path.clone(),
            ReadingState {
                top: 20.,
                ..Default::default()
            },
            now,
        );
        assert!(
            memory
                .persist(now, |_| anyhow::bail!("disk temporarily unavailable"))
                .is_err()
        );
        assert_eq!(memory.pending[&path].top, 20.);
        memory.queue(
            path.clone(),
            ReadingState {
                top: 30.,
                ..Default::default()
            },
            now,
        );
        assert_eq!(memory.save_delay(now), READING_SAVE_RETRY);
        // A close flush bypasses the delay and persists the newest state.
        memory
            .persist(now, |states| {
                assert_eq!(states[0].1.top, 30.);
                Ok(())
            })
            .unwrap();
        assert!(memory.pending.is_empty());
        assert!(memory.pending_since.is_none());
    }
}
