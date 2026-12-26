//! On-demand, read-only accounting. Never render a page, wake a tab, open
//! files, or clone a PDF to measure it. Cache only labels and byte counts.
use super::*;

pub(super) const INTERVAL: Duration = Duration::from_secs(15);

#[derive(Default)]
pub(in crate::desktop) struct Panel {
    shared: bool,
    snapshot: Option<Snapshot>,
    history: charts::History,
}

#[cfg(test)]
impl Panel {
    // Exercise a full chart in the screenshot test without waiting five minutes.
    pub(in crate::desktop) fn seed_preview_trend(&mut self, levels: &[u64]) {
        let sample = self.snapshot.as_ref().unwrap();
        let Some(total) = sample.process.total else {
            return;
        };
        self.history = charts::History::default();
        for (i, &level) in levels.iter().enumerate() {
            let age = INTERVAL * (levels.len() - i) as u32;
            self.history
                .push(sample.sampled - age, Some(total * level / 100));
        }
        self.history.push(sample.sampled, Some(total));
    }
}

struct Snapshot {
    sampled: Instant,
    process: process::Reading,
    shared: Shared,
    pdf_total: u64,
    rows: Vec<Row>,
}

#[derive(Default)]
struct Shared {
    ui_fonts: u64,
    pdf_fonts: Option<u64>,
    glyphs: u64,
    thumbnails: u64,
    images: u64,
}

impl Shared {
    fn measure(tabs: &[Tab], ctx: &egui::Context) -> Self {
        let mut shared = Self {
            ui_fonts: ui::loaded_ui_font_bytes() as u64,
            pdf_fonts: mypdf_milestone0::render_fonts::cached_font_bytes().map(|n| n as u64),
            ..Self::default()
        };
        // The texture manager lists each allocation once, regardless of how
        // many handles refer to it. Page images already belong to the PDF rows.
        let pages: HashSet<_> = tabs
            .iter()
            .flat_map(|tab| tab.rasters.values().chain(tab.stale.values()))
            .map(|r| r.texture.id())
            .collect();
        let textures = ctx.tex_manager();
        for (id, meta) in textures.read().allocated() {
            if pages.contains(id) {
                continue;
            }
            let bytes = meta.bytes_used() as u64;
            if *id == egui::TextureId::default() {
                shared.glyphs += bytes;
            } else if meta.name.starts_with("home-") {
                shared.thumbnails += bytes;
            } else {
                shared.images += bytes;
            }
        }
        shared
    }

    fn remaining(&self, total: Option<u64>) -> Option<u64> {
        total?.checked_sub(
            self.ui_fonts + self.pdf_fonts? + self.glyphs + self.thumbnails + self.images,
        )
    }
}

struct Row {
    name: String,
    path: PathBuf,
    state: &'static str,
    document: usize,
    text: usize,
    images: usize,
}

fn storage<T>(v: &Vec<T>) -> usize {
    v.capacity() * std::mem::size_of::<T>()
}

impl Row {
    fn measure(tab: &mut Tab) -> Self {
        // Session already deduplicates shared buffers across undo/redo and
        // the current source. tab.bytes normally aliases that same source.
        let mut document = tab.session.as_ref().map_or_else(
            || {
                tab.bytes.as_ref().map_or_else(
                    || tab.locked.as_ref().map_or(0, protect::Locked::byte_len),
                    |bytes| bytes.len(),
                )
            },
            |session| session.retained_bytes(),
        );
        if let Some(signed) = &tab.signed_original
            && tab
                .bytes
                .as_ref()
                .is_none_or(|bytes| !Arc::ptr_eq(bytes, signed))
            && tab
                .session
                .as_ref()
                .is_none_or(|session| !Arc::ptr_eq(&session.source, signed))
        {
            document += signed.len();
        }
        let mut text = storage(&tab.text) + storage(&tab.hits) + tab.query.capacity();
        for page in tab.text.iter().flatten() {
            text += std::mem::size_of::<PageText>()
                + page.text.capacity()
                + storage(&page.glyphs)
                + storage(&page.lines)
                + storage(&page.spans)
                + storage(&page.corrections);
            text += page
                .spans
                .iter()
                .map(|span| span.style.family.capacity())
                .sum::<usize>();
            text += page
                .corrections
                .iter()
                .map(|c| c.original.capacity())
                .sum::<usize>();
        }
        for hit in &tab.hits {
            text += storage(&hit.rects) + hit.snippet.capacity();
        }
        let state = if tab.locked.is_some() {
            "Locked"
        } else if tab.error.is_some() {
            "Error"
        } else if tab.bytes.is_none() {
            "Opening"
        } else if !tab.index_done {
            "Indexing"
        } else if matches!(tab.visibility, Visibility::Sleeping) {
            "Sleeping"
        } else {
            "Ready"
        };
        Self {
            name: tab.name(),
            path: tab.path.clone(),
            state,
            document,
            text,
            images: tab.raster_storage(),
        }
    }

    fn total(&self) -> usize {
        self.document + self.text + self.images
    }
}

impl Snapshot {
    fn sample(tabs: &mut [Tab], ctx: &egui::Context, device: Option<&wgpu::Device>) -> Self {
        let mut rows: Vec<_> = tabs.iter_mut().map(Row::measure).collect();
        rows.sort_by_key(|row| std::cmp::Reverse(row.total()));
        Self {
            sampled: Instant::now(),
            process: process::read(device),
            shared: Shared::measure(tabs, ctx),
            pdf_total: rows.iter().map(|row| row.total() as u64).sum(),
            rows,
        }
    }

    fn shared_total(&self) -> Option<u64> {
        self.process.total?.checked_sub(self.pdf_total)
    }

    fn needs_refresh(&self, now: Instant, tabs: usize) -> bool {
        now.duration_since(self.sampled) >= INTERVAL || self.rows.len() != tabs
    }
}

pub(super) fn amount(bytes: u64) -> String {
    match bytes {
        0 => "0".into(),
        1..=1048575 => format!("{} KiB", bytes.div_ceil(1024)),
        _ => format!("{:.1} MiB", bytes as f64 / 1048576.),
    }
}

impl Viewer {
    pub(in crate::desktop) fn performance_button(&mut self, ui: &mut egui::Ui) {
        if ui
            .add(ActionButton::new(Icon::Performance, "Performance"))
            .on_hover_text("See Ashina’s memory use and estimates for each open PDF")
            .clicked()
        {
            self.memory.performance = Some(Panel::default());
        }
    }

    pub(in crate::desktop) fn performance_window(
        &mut self,
        ctx: &egui::Context,
        device: Option<&wgpu::Device>,
    ) {
        let delays = self.memory.delays;
        let Some(panel) = &mut self.memory.performance else {
            return;
        };
        if panel
            .snapshot
            .as_ref()
            .is_some_and(|sample| sample.needs_refresh(Instant::now(), self.tabs.len()))
        {
            panel.snapshot = None;
        }
        let snapshot = panel.snapshot.get_or_insert_with(|| {
            let snapshot = Snapshot::sample(&mut self.tabs, ctx, device);
            panel.history.push(snapshot.sampled, snapshot.process.total);
            snapshot
        });
        ctx.request_repaint_after(INTERVAL.saturating_sub(snapshot.sampled.elapsed()));
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::new("home_performance"))
            .backdrop_color(Color32::from_black_alpha(64))
            .frame(ui::modal_frame())
            .show(ctx, |ui| {
                ui.set_width(ui::dialog_width(ctx, 720.));
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(23., 23.), egui::Sense::hover());
                    ui::draw_icon(ui.painter(), rect, Icon::Performance, theme::accent());
                    ui::title(ui, "Performance", 19.);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        close = ui
                            .add(ActionButton::new(Icon::Close, "Close performance").compact())
                            .clicked();
                        ui.weak(format!("Updates every {} seconds", INTERVAL.as_secs()));
                    });
                });
                ui.add_space(8.);
                summary(ui, snapshot, &panel.history);
                ui.add_space(6.);
                let pdf_label = format!("Open PDFs ({})", snapshot.rows.len());
                if let Some(choice) = ui::segmented(
                    ui,
                    &[&pdf_label, "Shared & other"],
                    usize::from(panel.shared),
                ) {
                    panel.shared = choice == 1;
                }
                ui.add_space(4.);
                // Reserve the same body height for both views so switching
                // tabs keeps the controls under the pointer.
                let offset = ui.cursor().top() - ui.min_rect().top();
                let available = (ctx.content_rect().height() - offset - 84.).max(72.);
                let rows = snapshot.rows.len().min(6) as f32 * 54.;
                let table_chrome = 82.; // Column headers, separators and footer
                let body = available.min((rows + table_chrome).max(300.));
                ui.set_min_height(body);
                if panel.shared {
                    ui::dialog_body(ui, "performance_shared", body, |ui| {
                        shared_details(ui, snapshot);
                        ui.separator();
                        ui.strong("Interface responsiveness");
                        ui.label(format!("Updates over 100 ms this session: {}", delays.count));
                        if delays.count > 0 {
                            ui.label(format!("Longest update: {} ms · {} took {} ms",
                                delays.worst.as_millis(), delays.stage, delays.portion.as_millis()));
                        }
                        ui.small("Includes time spent waiting inside system dialogs. Excludes background tasks and display time.");
                    });
                    return;
                }
                if snapshot.rows.is_empty() {
                    ui.weak("Open a PDF to see its estimated memory use here.");
                    return;
                }
                columns(ui, None, 0);
                ui.separator();
                let max = snapshot.rows[0].total().max(1);
                let height = (body - table_chrome).max(56.);
                ui::dialog_body(ui, "performance_rows", height, |ui| {
                    for row in &snapshot.rows {
                        columns(ui, Some(row), max);
                    }
                });
                ui.separator();
                ui.label(
                    RichText::new(
                        "PDF estimates include undo history, indexed text and cached pages.",
                    )
                    .size(12.)
                    .color(theme::muted()),
                );
            });
        if close || modal.should_close() {
            self.memory.performance = None;
        }
    }
}

fn summary(ui: &mut egui::Ui, snapshot: &Snapshot, history: &charts::History) {
    let process_label = if cfg!(windows) {
        "Ashina working set"
    } else {
        "Ashina memory"
    };
    egui::Frame::new()
        .fill(theme::home_card())
        .corner_radius(14)
        .inner_margin(14.)
        .show(ui, |ui| {
            let width = ui.available_width();
            let split = width >= 550.;
            ui.spacing_mut().item_spacing = vec2(16., 4.);
            ui.spacing_mut().interact_size.y = 20.;
            ui.horizontal(|ui| {
                if width >= 310. {
                    charts::ring(ui, snapshot.pdf_total, snapshot.process.total);
                }
                let legend_width = if split {
                    (width * 0.39).clamp(226., 260.)
                } else {
                    ui.available_width()
                };
                ui.vertical(|ui| {
                    ui.set_width(legend_width);
                    ui.spacing_mut().item_spacing.x = 6.;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(process_label).size(13.).color(theme::ink()));
                        right_amount(ui, snapshot.process.total, 18.);
                    });
                    ui.add_space(3.);
                    for (label, value, color) in [
                        (
                            "Open PDFs · est.",
                            Some(snapshot.pdf_total),
                            charts::pdf_color(),
                        ),
                        (
                            "Shared & other · est.",
                            snapshot.shared_total(),
                            charts::shared_color(),
                        ),
                    ] {
                        ui.horizontal(|ui| {
                            charts::dot(ui, color);
                            ui.label(RichText::new(label).size(12.).color(theme::muted()));
                            right_amount(ui, value, 13.);
                        });
                    }
                });
                if split {
                    ui.separator();
                    history.plot(ui);
                }
            });
            if !split {
                ui.add_space(4.);
                history.plot(ui);
            }
        });
}

fn right_amount(ui: &mut egui::Ui, bytes: Option<u64>, size: f32) {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.label(
            RichText::new(bytes.map(amount).unwrap_or_else(|| "—".into()))
                .font(ui::strong(ui, size))
                .color(theme::ink()),
        );
    });
}

fn shared_details(ui: &mut egui::Ui, snapshot: &Snapshot) {
    let data = &snapshot.shared;
    let total = snapshot.shared_total();
    let remaining = data.remaining(total);
    let scale = total.filter(|&bytes| bytes > 0 && remaining.is_some());
    let mut categories = [
        ("Interface fonts", Some(data.ui_fonts)),
        ("PDF & editing fonts", data.pdf_fonts),
        ("Text rendering cache", Some(data.glyphs)),
        ("Home thumbnails", Some(data.thumbnails)),
        ("Tool images & previews", Some(data.images)),
        ("Unattributed", remaining),
    ];
    categories.sort_by_key(|&(_, bytes)| std::cmp::Reverse(bytes));
    ui.spacing_mut().item_spacing.y = 4.;
    for (name, value) in categories {
        ui.horizontal(|ui| {
            let width = ui.available_width();
            let label = if width >= 450. {
                164.
            } else {
                (width - 98.).min(164.)
            };
            ui.allocate_ui_with_layout(
                vec2(label, 22.),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_width(label);
                    ui.add(egui::Label::new(name).truncate());
                },
            );
            if let (Some(total), Some(bytes)) = (scale, value)
                && width >= 380.
            {
                let (bar, _) = ui.allocate_exact_size(
                    vec2((width - label - 158.).max(1.), 9.),
                    egui::Sense::hover(),
                );
                ui.painter().rect_filled(bar, 4., theme::track());
                let w = bar.width() * (bytes as f32 / total as f32);
                if w > 0. {
                    ui.painter().rect_filled(
                        Rect::from_min_size(bar.min, vec2(w, bar.height())),
                        4.,
                        charts::shared_color(),
                    );
                }
                ui.allocate_ui_with_layout(
                    vec2(46., 22.),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        ui.set_width(46.);
                        ui.label(
                            RichText::new(charts::percent(bytes, total))
                                .size(12.)
                                .color(theme::muted()),
                        );
                    },
                );
            }
            right_amount(ui, value, 13.);
        });
    }
    let note = if data.pdf_fonts.is_none() {
        "Font data is busy. Missing estimates will be retried on the next refresh."
    } else if remaining.is_none() {
        "The system total is unavailable or smaller than the estimates. Graphics memory can be counted separately by the system."
    } else {
        "Unattributed memory can include window buffers, temporary work and memory held for reuse."
    };
    ui.label(RichText::new(note).size(12.).color(theme::muted()));
    if let Some(details) = snapshot.process.details {
        ui.separator();
        ui.strong("Whole app · includes PDFs");
        let columns = if ui.available_width() < 535. { 1 } else { 2 };
        ui.spacing_mut().item_spacing.x = 36.;
        for row in details.chunks(columns) {
            ui.columns(columns, |cells| {
                for (cell, &(label, bytes)) in cells.iter_mut().zip(row) {
                    cell.spacing_mut().item_spacing.x = 6.;
                    cell.horizontal(|ui| {
                        ui.label(label);
                        right_amount(ui, bytes, 13.);
                    });
                }
            });
        }
        ui.label(RichText::new("These readings overlap the estimates above. A dash means a reading is unavailable.").size(12.).color(theme::muted()));
    }
}

fn columns(ui: &mut egui::Ui, row: Option<&Row>, max: usize) {
    let width = ui.available_width();
    let col = (width * 0.155).min(103.);
    let name = width - 4. * col;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.;
        if let Some(row) = row {
            ui.allocate_ui_with_layout(
                vec2(name, 42.),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    ui.set_width(name);
                    ui.spacing_mut().item_spacing.y = 2.;
                    ui.add(egui::Label::new(RichText::new(&row.name).strong()).truncate())
                        .on_hover_text(row.path.display().to_string());
                    ui.horizontal(|ui| {
                        ui.allocate_ui_with_layout(
                            vec2(58., 15.),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.set_width(58.);
                                ui.label(RichText::new(row.state).size(11.).color(theme::muted()));
                            },
                        );
                        charts::stacked_bar(
                            ui,
                            name - 74.,
                            [row.document, row.text, row.images],
                            max,
                        );
                    });
                },
            );
        } else {
            ui.allocate_ui_with_layout(
                vec2(name, 22.),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_width(name);
                    ui.label(RichText::new("Document").weak().size(12.));
                },
            );
        }
        for (i, header) in ["PDF & edits", "Text", "Page cache", "Total"]
            .into_iter()
            .enumerate()
        {
            let label = if let Some(row) = row {
                let size = [row.document, row.text, row.images, row.total()][i];
                let label = RichText::new(amount(size as u64)).size(13.);
                if i == 3 {
                    label.strong().color(theme::accent())
                } else {
                    label
                }
            } else {
                RichText::new(header).weak().size(12.)
            };
            ui.allocate_ui_with_layout(
                vec2(col, 22.),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.set_width(col);
                    ui.label(label);
                    if row.is_none() && i < 3 {
                        ui.add_space(5.);
                        charts::dot(ui, charts::parts()[i]);
                    }
                },
            );
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn performance_reuses_the_sample_across_repaints_and_view_changes() {
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.memory.performance = Some(Panel::default());
        let mut first = None;
        for shared in [false, false, true, false] {
            app.memory.performance.as_mut().unwrap().shared = shared;
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                app.performance_window(ctx, None)
            });
            let panel = app.memory.performance.as_ref().unwrap();
            let current = panel.snapshot.as_ref().unwrap().sampled;
            assert_eq!(current, *first.get_or_insert(current));
        }
    }

    #[test]
    fn performance_refreshes_at_fifteen_seconds_or_when_tab_count_changes() {
        let ctx = egui::Context::default();
        let snapshot = Snapshot::sample(&mut [], &ctx, None);
        assert!(!snapshot.needs_refresh(snapshot.sampled + Duration::from_millis(14_999), 0));
        assert!(snapshot.needs_refresh(snapshot.sampled + Duration::from_secs(15), 0));
        assert!(snapshot.needs_refresh(snapshot.sampled, 1));
    }

    #[test]
    fn performance_shared_excludes_current_and_stale_pages_and_counts_each_texture_once() {
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.new_blank(&ctx);
        let baseline = Shared::measure(&app.tabs, &ctx);
        let image = |name: &str| {
            ctx.load_texture(
                name,
                egui::ColorImage::filled([4, 4], Color32::WHITE),
                Default::default(),
            )
        };
        let thumbnail = image("home-example");
        let duplicate = thumbnail.clone();
        let preview = image("preview");
        let raster = || Raster {
            texture: image("page"),
            bytes: 64,
            used: 0,
        };
        let tab = &mut app.tabs[0];
        tab.rasters.insert(
            RasterKey {
                page: 0,
                scale: 1,
                thumbnail: false,
            },
            raster(),
        );
        tab.stale.insert(1, raster());
        tab.raster_bytes = None;
        let snapshot = Snapshot::sample(&mut app.tabs, &ctx, None);
        assert_eq!(snapshot.rows[0].images, 128);
        assert_eq!(snapshot.shared.thumbnails, baseline.thumbnails + 64);
        assert_eq!(snapshot.shared.images, baseline.images + 64);
        assert_eq!(snapshot.shared.glyphs, baseline.glyphs);
        assert_eq!(snapshot.shared.ui_fonts, ui::loaded_ui_font_bytes() as u64);
        drop((thumbnail, duplicate, preview));
        let released = Shared::measure(&app.tabs, &ctx);
        assert_eq!(released.thumbnails, baseline.thumbnails);
        assert_eq!(released.images, baseline.images);
    }

    #[test]
    fn performance_remainder_uses_only_attributed_bytes_and_handles_missing_values() {
        let mut sample = Snapshot::sample(&mut [], &egui::Context::default(), None);
        sample.process.total = Some(100);
        sample.process.details = Some([("Heap", Some(90)), ("Graphics", Some(40))]);
        sample.pdf_total = 60;
        sample.shared = Shared {
            ui_fonts: 2,
            pdf_fonts: Some(4),
            glyphs: 6,
            thumbnails: 8,
            images: 10,
        };
        assert_eq!(sample.shared_total(), Some(40));
        assert_eq!(sample.shared.remaining(sample.shared_total()), Some(10));
        assert_eq!(sample.shared.remaining(Some(30)), Some(0));
        assert_eq!(sample.shared.remaining(Some(29)), None);
        sample.shared.pdf_fonts = None;
        assert_eq!(sample.shared.remaining(sample.shared_total()), None);
        sample.process.total = Some(50);
        assert_eq!(sample.shared_total(), None);
        sample.process.total = None;
        assert_eq!(sample.shared_total(), None);
    }

    #[test]
    fn memory_snapshot_counts_shared_sources_once_and_orders_heaviest_first() {
        use mypdf_milestone0::annotations::Session;
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        for size in [100, 400] {
            app.new_blank(&ctx);
            let tab = app.tabs.last_mut().unwrap();
            let source: Arc<[u8]> = vec![42; size].into();
            tab.bytes = Some(source.clone());
            tab.signed_original = Some(source.clone());
            tab.session = Some(Session::new(source, vec![], true));
            tab.text = vec![Some(Arc::new(PageText {
                text: "find me".into(),
                ..Default::default()
            }))];
        }
        let snapshot = Snapshot::sample(&mut app.tabs, &ctx, None);
        assert_eq!(snapshot.rows[0].document, 400);
        assert_eq!(snapshot.rows[1].document, 100);
        assert!(snapshot.rows[1].text >= 7);
        assert_eq!(snapshot.rows[0].images, 0);
        #[cfg(any(target_os = "macos", windows))]
        assert!(snapshot.process.total.is_some_and(|bytes| bytes > 0));
    }

    #[test]
    #[ignore = "Measures the cost of 100 Home memory samples with 15 PDFs"]
    fn performance_refresh_cost() {
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        for i in 0..15 {
            let side = if i % 5 == 4 { 3456 } else { 1408 };
            app.open_memory(
                format!("Report-{i}.pdf").into(),
                content::edit_benchmark::load_pdf::report(40, side),
                &ctx,
            );
        }
        let until = Instant::now() + Duration::from_secs(40);
        while app.tabs.iter().any(|t| !t.index_done) {
            app.events(&ctx);
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(4));
        }
        assert_eq!(app.tabs.len(), 15);
        #[cfg(target_os = "macos")]
        let device = process::test_metal_device();
        #[cfg(not(target_os = "macos"))]
        let device = None;
        let mut times = vec![];
        let mut bytes = 0;
        for _ in 0..100 {
            let start = Instant::now();
            let sample = Snapshot::sample(&mut app.tabs, &ctx, device.as_ref());
            times.push(start.elapsed());
            bytes = std::mem::size_of::<Snapshot>()
                + storage(&sample.rows)
                + sample
                    .rows
                    .iter()
                    .map(|row| row.name.capacity() + row.path.capacity())
                    .sum::<usize>();
        }
        times.sort_unstable();
        println!(
            "15 PDFs, 600 pages, Metal {}, snapshot storage {bytes} bytes, p95 {:?}",
            device.is_some(),
            times[94]
        );
        assert!(bytes < 16 * 1024);
    }
}
