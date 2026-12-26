//! One queue serves all matching tabs. Searching never changes the active tab,
//! starts a renderer or replaces an individual document's private search.
use super::*;
use std::sync::Weak;
use std::time::{Duration, Instant};

#[derive(Default, PartialEq, Eq, Clone, Copy)]
pub(super) enum Scope {
    #[default]
    Document,
    Group,
    All,
}

impl Scope {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Document => "Current document",
            Self::Group => "Current tab group",
            Self::All => "All open documents",
        }
    }

    fn includes(self, tab: &Tab, group: u64) -> bool {
        self == Self::All || self == Self::Group && tab.document_group == group
    }
}

// At most 10,000 locations per PDF × 64 tabs × 12 bytes. Page indexes and
// UTF-8 offsets fit in u32 under the viewer's page and text index limits.
struct Location {
    page: u32,
    start: u32,
    end: u32,
}
impl Location {
    fn find(
        text: &PageText,
        query: &str,
        page: usize,
        options: viewer::SearchOptions,
    ) -> Vec<Self> {
        text.find_ranges(query, options)
            .into_iter()
            .map(|range| Self {
                page: page as u32,
                start: range.start as u32,
                end: range.end as u32,
            })
            .collect()
    }

    fn range(&self) -> Range<usize> {
        self.start as usize..self.end as usize
    }
}

// Index replacement always installs new immutable PageText objects, including
// page one. A weak reference identifies that index without keeping it alive.
struct Index {
    tab: u64,
    first: Weak<PageText>,
}
impl Index {
    fn current(&self, tab: &Tab) -> bool {
        self.tab == tab.id
            && tab.index_done
            && tab.error.is_none()
            && tab.locked.is_none()
            && tab
                .text
                .first()
                .and_then(Option::as_ref)
                .is_some_and(|page| std::ptr::eq(Arc::as_ptr(page), self.first.as_ptr()))
    }
}

struct Results {
    index: Index,
    hits: Box<[Location]>,
    limited: bool,
}

#[derive(Default)]
pub(in crate::desktop) struct Search {
    pub(super) scope: Scope,
    pub(super) query: String,
    pub(super) options: viewer::SearchOptions,
    worker: Option<viewer::SearchWorker<Location>>,
    pending: Option<Index>,
    start: Option<Instant>,
    results: HashMap<u64, Results>,
    selection: Option<(u64, usize)>,
    reset_scroll: bool,
}

impl Search {
    pub(super) fn restart(&mut self) {
        if let Some(worker) = &self.worker {
            worker.invalidate();
        }
        self.pending = None;
        self.results.clear();
        self.selection = None;
        self.reset_scroll = true;
        self.start = Some(Instant::now() + Duration::from_millis(150));
        if self.query.trim().is_empty() {
            self.worker = None;
        }
    }

    pub(in crate::desktop) fn reset(&mut self) {
        if self.scope != Scope::Document {
            *self = Self::default();
        }
    }

    fn hits(&self, tab: &Tab) -> &[Location] {
        self.results
            .get(&tab.id)
            .filter(|result| result.index.current(tab))
            .map_or(&[], |result| &result.hits)
    }

    fn update(&mut self, ctx: &egui::Context, tabs: &[Tab], active: usize) {
        if self.query.trim().is_empty() {
            return;
        }
        let group = tabs[active].document_group;
        let included = |tab: &&Tab| self.scope.includes(tab, group);
        let valid = |index: &Index| tabs.iter().filter(included).any(|t| index.current(t));
        self.results.retain(|_, result| valid(&result.index));
        if self
            .selection
            .is_some_and(|(id, _)| !self.results.contains_key(&id))
        {
            self.selection = None;
        }
        if let Some(worker) = &self.worker {
            if self.pending.as_ref().is_some_and(|pending| !valid(pending)) {
                worker.invalidate();
                self.pending = None;
            }
            if let Ok((generation, hits)) = worker.results.try_recv()
                && worker.generation() == generation
                && let Some(index) = self.pending.take()
            {
                self.results.insert(
                    index.tab,
                    Results {
                        index,
                        limited: hit_limit_reached(&hits, |hit| hit.page as usize),
                        hits: hits.into_boxed_slice(),
                    },
                );
            }
        }
        if self.pending.is_some() {
            return;
        }
        if let Some(wait) = self
            .start
            .and_then(|time| time.checked_duration_since(Instant::now()))
        {
            ctx.request_repaint_after(wait);
            return;
        }
        self.start = None;
        // Scan each completed index once. While a large document is still
        // indexing, other documents can already return results.
        let next = std::iter::once(&tabs[active])
            .chain(tabs)
            .filter(included)
            .find(|tab| {
                tab.index_done
                    && tab.error.is_none()
                    && tab.locked.is_none()
                    && !self.results.contains_key(&tab.id)
                    && tab.text.first().is_some_and(Option::is_some)
            });
        let Some(tab) = next else {
            self.worker = None;
            return;
        };
        let worker = self.worker.get_or_insert_with(|| {
            let wake = ctx.clone();
            viewer::SearchWorker::with_finder(move || wake.request_repaint(), Location::find)
        });
        if worker.request_with(tab.text.clone(), self.query.clone(), self.options) {
            self.pending = Some(Index {
                tab: tab.id,
                first: Arc::downgrade(tab.text[0].as_ref().unwrap()),
            });
        } else {
            ctx.request_repaint_after(Duration::from_millis(25));
        }
    }

    pub(in crate::desktop) fn paint_matches(
        &self,
        painter: &egui::Painter,
        tab: &Tab,
        page: usize,
        page_rect: Rect,
        scale: f32,
    ) {
        let paint = |r: [f32; 4], selected: bool| {
            let highlight = Rect::from_min_max(
                page_rect.min + vec2(r[0], r[1]) * scale,
                page_rect.min + vec2(r[2], r[3]) * scale,
            )
            .expand(1.5)
            .intersect(page_rect);
            let color = if selected {
                Color32::from_rgba_unmultiplied(244, 151, 29, 115)
            } else {
                Color32::from_rgba_unmultiplied(248, 213, 70, 85)
            };
            painter.rect_filled(highlight, 1., color);
        };
        if self.scope == Scope::Document {
            let first = tab.hits.partition_point(|hit| hit.page < page);
            for (i, hit) in tab.hits[first..]
                .iter()
                .take_while(|hit| hit.page == page)
                .enumerate()
            {
                for &rect in &hit.rects {
                    paint(rect, first + i == tab.hit);
                }
            }
        } else if let Some(Some(text)) = tab.text.get(page) {
            let hits = self.hits(tab);
            let first = hits.partition_point(|hit| (hit.page as usize) < page);
            for (i, hit) in hits[first..]
                .iter()
                .take_while(|hit| hit.page as usize == page)
                .enumerate()
            {
                for rect in text.match_rects(&hit.range()) {
                    paint(rect, self.selection == Some((tab.id, first + i)));
                }
            }
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        tabs: &[Tab],
        active: usize,
        enter: Option<bool>,
    ) -> Option<(usize, usize, Option<f32>)> {
        self.update(ui.ctx(), tabs, active);
        if self.query.trim().is_empty() {
            return None;
        }
        let group = tabs[active].document_group;
        let mut waiting = 0;
        let mut unavailable = 0;
        let mut partial = false;
        let mut total = 0;
        let mut selected = None;
        let reset_scroll = !self.results.is_empty() && std::mem::take(&mut self.reset_scroll);
        let mut docs = Vec::new();
        let header = ui::target_size(28.);
        let row_height = ui::target_size(72.);
        let mut height = 0.;
        for (i, tab) in tabs
            .iter()
            .enumerate()
            .filter(|(_, tab)| self.scope.includes(tab, group))
        {
            if tab.error.is_some() || tab.locked.is_some() || tab.index_done && tab.indexed == 0 {
                unavailable += 1;
                continue;
            }
            partial |= tab.search_limited;
            let Some(result) = self.results.get(&tab.id) else {
                waiting += 1;
                continue;
            };
            let hits = &result.hits;
            partial |= result.limited;
            if hits.is_empty() {
                continue;
            }
            if let Some((id, pos)) = self.selection
                && tab.id == id
            {
                selected = Some(total + pos);
            }
            docs.push((i, tab, hits, total, height));
            total += hits.len();
            height += header + row_height * hits.len() as f32;
        }
        let step = controls(ui, selected, total).or(enter);
        if waiting > 0 {
            ui.small(format!("Searching {waiting} more…"));
        }
        if unavailable > 0 {
            ui.small(format!("{unavailable} unavailable"))
                .on_hover_text("Locked, restricted or unreadable PDFs were skipped.");
        }
        if partial {
            ui.small(LIMIT_NOTICE);
        }
        if total == 0 {
            if waiting == 0 {
                ui.weak("No matches in searchable pages.");
            }
            return None;
        }

        // Only keyboard/arrow navigation or a deliberate result click may
        // activate a different tab. Incoming results cannot move the user.
        let mut chosen = step.map(|back| match selected {
            Some(n) if back => (n + total - 1) % total,
            Some(n) => (n + 1) % total,
            None if back => total - 1,
            None => 0,
        });
        let mut area = egui::ScrollArea::vertical().id_salt("scoped_pdf_search");
        if reset_scroll {
            area = area.vertical_scroll_offset(0.)
        }
        if let Some(pos) = chosen {
            let (_, _, _, start, y) = docs.iter().rev().find(|d| d.3 <= pos).unwrap();
            let at = y + header + (pos - start) as f32 * row_height;
            area = area.vertical_scroll_offset((at - ui.available_height() * 0.33).max(0.));
        }
        // Virtualize variable-sized document groups. Only visible rows need
        // snippet strings and text layout, even for a one-letter search.
        area.show_viewport(ui, |ui, viewport| {
            let bounds = ui.available_rect_before_wrap();
            ui.set_min_height(height);
            for &(i, tab, hits, start, y) in &docs {
                let visible = |at: f32, h: f32| at + h > viewport.top() && at < viewport.bottom();
                let at = |top: f32, h: f32| {
                    Rect::from_min_size(bounds.left_top() + vec2(0., top), vec2(bounds.width(), h))
                };
                if visible(y, header) {
                    let mut heading = ui.new_child(
                        egui::UiBuilder::new()
                            .id_salt((tab.id, "matches"))
                            .max_rect(at(y, header))
                            .layout(egui::Layout::right_to_left(egui::Align::Center)),
                    );
                    heading.small(hits.len().to_string());
                    heading
                        .add(egui::Label::new(RichText::new(tab.name()).strong()).truncate())
                        .on_hover_text(tab.path.display().to_string());
                }
                let top = y + header;
                let first = ((viewport.top() - top) / row_height).floor().max(0.) as usize;
                let end = ((viewport.bottom() - top) / row_height).ceil().max(0.) as usize;
                for (n, location) in hits.iter().enumerate().take(end).skip(first) {
                    let page = location.page as usize;
                    let Some(Some(text)) = tabs[i].text.get(page) else {
                        continue;
                    };
                    let snippet = text.match_snippet(&location.range(), self.options);
                    let rect = at(top + n as f32 * row_height, row_height);
                    let mut child =
                        ui.new_child(egui::UiBuilder::new().id_salt((tab.id, n)).max_rect(rect));
                    child.shrink_clip_rect(rect);
                    let pos = start + n;
                    if draw_row(
                        &mut child,
                        page,
                        &snippet,
                        &self.query,
                        self.options,
                        selected == Some(pos),
                        Some(row_height - 3.),
                    )
                    .clicked()
                    {
                        chosen = Some(pos);
                    }
                }
            }
        });
        let pos = chosen?;
        let &(i, tab, hits, start, _) = docs.iter().rev().find(|d| d.3 <= pos)?;
        let n = pos - start;
        let location = &hits[n];
        let page = location.page as usize;
        let text = tab.text.get(page)?.as_ref()?;
        let y = text.match_rects(&location.range()).next().map(|r| r[1]);
        self.selection = Some((tab.id, n));
        Some((i, page, y))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::tests::click_event;

    fn frame(app: &mut Viewer, ctx: &egui::Context, events: Vec<egui::Event>) -> egui::FullOutput {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1100., 780.))),
                modifiers: match events.first() {
                    Some(egui::Event::Key { modifiers, .. }) => *modifiers,
                    _ => egui::Modifiers::NONE,
                },
                events,
                ..Default::default()
            },
            |ctx| eframe::App::update(app, ctx, &mut eframe::Frame::_new_kittest()),
        )
    }

    fn wait(app: &mut Viewer, ctx: &egui::Context, done: impl Fn(&Viewer) -> bool) {
        let until = Instant::now() + Duration::from_secs(15);
        while !done(app) {
            assert!(Instant::now() < until, "Search did not finish");
            frame(app, ctx, vec![]);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn click(app: &mut Viewer, ctx: &egui::Context, label: &str) {
        for _ in 0..4 {
            frame(app, ctx, vec![]);
        }
        let nodes = frame(app, ctx, vec![])
            .platform_output
            .accesskit_update
            .unwrap()
            .nodes;
        let rect = nodes
            .iter()
            .find_map(|(_, node)| {
                let text = node.label().or_else(|| node.value())?;
                text.starts_with(label).then(|| node.bounds()).flatten()
            })
            .unwrap_or_else(|| {
                panic!(
                    "Missing {label}: {:?}",
                    nodes
                        .iter()
                        .filter_map(|(_, node)| node.label().or_else(|| node.value()))
                        .collect::<Vec<_>>()
                )
            });
        let at = pos2(
            ((rect.x0 + rect.x1) / 2.) as f32,
            ((rect.y0 + rect.y1) / 2.) as f32,
        );
        for down in [true, false] {
            frame(app, ctx, click_event(at, down));
        }
    }

    fn enter(app: &mut Viewer, ctx: &egui::Context, shift: bool) {
        let events = [true, false].map(|pressed| egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers {
                shift,
                ..Default::default()
            },
        });
        frame(app, ctx, events.into());
    }

    fn documents() -> (Viewer, egui::Context) {
        use mypdf_milestone0::document;
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        let pdf = document::fixture(&document::default_font().unwrap()).unwrap();
        for n in 0..3 {
            app.open_memory(format!("Test-{n}.pdf").into(), pdf.clone(), &ctx);
        }
        wait(&mut app, &ctx, |a| a.tabs.iter().all(|t| t.index_done));
        app.tab_controls.groups.push(tabs::Group {
            id: 4,
            name: "Other".into(),
            active: None,
        });
        app.tabs[0].document_group = 4;
        app.tabs[0].visibility = memory::Visibility::Sleeping;
        app.action("find", &ctx);
        frame(&mut app, &ctx, vec![]);
        (app, ctx)
    }

    #[test]
    fn scope_picker_searches_sleeping_tabs_without_activating_until_navigation() {
        let (mut app, ctx) = documents();
        assert!(app.scoped_search.scope == Scope::Document);
        click(&mut app, &ctx, "Current document");
        click(&mut app, &ctx, "Current tab group");
        assert!(app.scoped_search.scope == Scope::Group);
        frame(
            &mut app,
            &ctx,
            vec![egui::Event::Text("SÖZLEŞME".to_owned())],
        );
        wait(&mut app, &ctx, |a| a.scoped_search.results.len() == 2);
        assert!(app.scoped_search.hits(&app.tabs[0]).is_empty());
        assert_eq!(app.scoped_search.hits(&app.tabs[1]).len(), 2);
        click(&mut app, &ctx, "Current tab group");
        click(&mut app, &ctx, "All open documents");
        wait(&mut app, &ctx, |a| a.scoped_search.results.len() == 3);
        assert_eq!(app.scoped_search.hits(&app.tabs[0]).len(), 2);
        assert_eq!(app.active, 2);
        assert!(matches!(
            app.tabs[0].visibility,
            memory::Visibility::Sleeping
        ));
        assert!(
            app.tabs
                .iter()
                .all(|t| t.query.is_empty() && t.search_worker.is_none())
        );
        enter(&mut app, &ctx, false);
        assert_eq!(
            (app.active, app.tab_controls.current_group, app.tabs[0].page),
            (0, 4, 0)
        );
        enter(&mut app, &ctx, false);
        assert_eq!(app.tabs[0].page, 1);
        enter(&mut app, &ctx, false);
        assert_eq!((app.active, app.tab_controls.current_group), (1, 0));
        enter(&mut app, &ctx, true);
        assert_eq!((app.active, app.tabs[0].page), (0, 1));
        click(&mut app, &ctx, "Page 1: ");
        assert_eq!((app.active, app.tabs[0].page), (0, 0));
        click(&mut app, &ctx, "All open documents");
        click(&mut app, &ctx, "Current document");
        assert_eq!(app.tabs[0].query, "SÖZLEŞME");
        assert!(app.scoped_search.results.is_empty());
        assert!(app.tabs[1..].iter().all(|tab| tab.query.is_empty()));
    }

    #[test]
    fn closing_tabs_edits_and_new_queries_invalidate_old_matches() {
        let (mut app, ctx) = documents();
        app.scoped_search.scope = Scope::All;
        app.scoped_search.query = "sözleşme".into();
        wait(&mut app, &ctx, |a| a.scoped_search.results.len() == 3);
        let tab = &mut app.tabs[1];
        tab.text = vec![
            Some(Arc::new(PageText {
                text: "Replacement".into(),
                ..Default::default()
            }));
            2
        ];
        assert!(app.scoped_search.hits(tab).is_empty());
        app.remove_tab(0, false);
        wait(&mut app, &ctx, |a| {
            a.scoped_search.results.len() == 2 && a.scoped_search.pending.is_none()
        });
        assert!(app.scoped_search.hits(&app.tabs[0]).is_empty());
        assert_eq!(app.scoped_search.hits(&app.tabs[1]).len(), 2);
        app.scoped_search.query = "Replacement".into();
        app.scoped_search.restart();
        app.scoped_search.start = None;
        frame(&mut app, &ctx, vec![]);
        app.scoped_search.query = "replacement".into();
        app.scoped_search.options.case_sensitive = true;
        app.scoped_search.restart();
        wait(&mut app, &ctx, |a| a.scoped_search.results.len() == 2);
        assert!(
            app.tabs
                .iter()
                .all(|t| app.scoped_search.hits(t).is_empty())
        );
        app.search = false;
        frame(&mut app, &ctx, vec![]);
        assert!(app.scoped_search.results.is_empty() && app.scoped_search.worker.is_none());
    }

    #[test]
    fn a_single_dense_page_shows_the_search_limit_in_both_views() {
        let (mut app, ctx) = documents();
        let tab = &mut app.tabs[app.active];
        tab.text[0] = Some(Arc::new(PageText {
            text: "q".repeat(viewer::MAX_PAGE_SEARCH_HITS + 1),
            ..Default::default()
        }));
        let notice_visible = |app: &mut Viewer| {
            frame(app, &ctx, vec![])
                .platform_output
                .accesskit_update
                .unwrap()
                .nodes
                .iter()
                .any(|(_, n)| n.label().or_else(|| n.value()) == Some(LIMIT_NOTICE))
        };
        app.scoped_search.scope = Scope::Group;
        app.scoped_search.query = "q".into();
        wait(&mut app, &ctx, |a| a.scoped_search.results.len() == 2);
        assert!(notice_visible(&mut app));
        click(&mut app, &ctx, "Current tab group");
        click(&mut app, &ctx, "Current document");
        wait(&mut app, &ctx, |a| !a.tabs[a.active].hits.is_empty());
        assert!(notice_visible(&mut app));
        click(&mut app, &ctx, "Clear search");
        assert!(!notice_visible(&mut app));
    }

    #[test]
    fn search_limit_counts_pages_and_documents_separately() {
        let pages: Vec<_> = (0..viewer::MAX_SEARCH_HITS).map(|i| i / 500).collect();
        assert!(!hit_limit_reached(&pages[1..], |&p| p));
        assert!(hit_limit_reached(&pages, |&p| p));
    }

    #[test]
    fn one_letter_search_caps_retained_locations_and_virtualizes_rows() {
        let (mut app, ctx) = documents();
        let dense = Arc::new(PageText {
            text: "a".repeat(2000),
            ..Default::default()
        });
        for tab in &mut app.tabs {
            tab.text = vec![Some(dense.clone()); 15];
            tab.indexed = tab.text.len();
        }
        app.scoped_search.scope = Scope::All;
        app.scoped_search.query = "a".into();
        wait(&mut app, &ctx, |a| a.scoped_search.results.len() == 3);
        for tab in &app.tabs {
            assert_eq!(app.scoped_search.hits(tab).len(), viewer::MAX_SEARCH_HITS);
        }
        assert!(
            std::mem::size_of::<Location>() * viewer::MAX_SEARCH_HITS * workspace::MAX_TAB_LIMIT
                < 8 * 1024 * 1024
        );
        let verify_visible = |app: &mut Viewer| {
            let nodes = frame(app, &ctx, vec![])
                .platform_output
                .accesskit_update
                .unwrap()
                .nodes;
            let visible = nodes
                .iter()
                .filter(|(_, n)| n.label().is_some_and(|s| s.starts_with("Page 1: ")))
                .count();
            assert!(
                (1..20).contains(&visible),
                "Expected only visible rows, got {visible}"
            );
        };
        verify_visible(&mut app);
        click(&mut app, &ctx, "All open documents");
        click(&mut app, &ctx, "Current document");
        wait(&mut app, &ctx, |a| {
            a.tabs[a.active].hits.len() == viewer::MAX_SEARCH_HITS
        });
        verify_visible(&mut app);
    }
}
