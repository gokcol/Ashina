//! On-demand, read-only accounting. Never render a page, wake a tab, open
//! files, or clone a PDF to measure it. Cache only labels and byte counts.
use super::*;

const INTERVAL: Duration = Duration::from_secs(15);

#[derive(Default)]
pub(in crate::desktop) struct Panel {
    shared: bool,
    snapshot: Option<Snapshot>,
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

fn amount(bytes: u64) -> String {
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
        let snapshot = panel
            .snapshot
            .get_or_insert_with(|| Snapshot::sample(&mut self.tabs, ctx, device));
        ctx.request_repaint_after(INTERVAL.saturating_sub(snapshot.sampled.elapsed()));
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::new("home_performance"))
            .backdrop_color(Color32::from_black_alpha(64))
            .frame(ui::modal_frame())
            .show(ctx, |ui| {
                ui.set_width(ui::dialog_width(ctx, 700.));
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
                summary(ui, snapshot);
                ui.add_space(12.);
                let pdf_label = format!("Open PDFs ({})", snapshot.rows.len());
                if let Some(choice) = ui::segmented(
                    ui,
                    &[&pdf_label, "Shared & other"],
                    usize::from(panel.shared),
                ) {
                    panel.shared = choice == 1;
                }
                ui.add_space(4.);
                if panel.shared {
                    shared_details(ui, snapshot);
                    return;
                }
                if snapshot.rows.is_empty() {
                    ui.weak("Open a PDF to see its estimated memory use here.");
                    return;
                }
                columns(ui, None, 0);
                ui.separator();
                let max = snapshot.rows[0].total().max(1);
                let height = (ctx.content_rect().height() - 336.).clamp(80., 360.);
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

fn summary(ui: &mut egui::Ui, snapshot: &Snapshot) {
    let process_label = if cfg!(windows) {
        "Ashina working set"
    } else {
        "Ashina memory"
    };
    egui::Frame::new()
        .fill(theme::accent_soft())
        .corner_radius(12)
        .inner_margin(12.)
        .show(ui, |ui| {
            ui.columns(3, |cells| {
                for (cell, (label, value)) in cells.iter_mut().zip([
                    (process_label, snapshot.process.total),
                    ("Open PDFs · est.", Some(snapshot.pdf_total)),
                    ("Shared & other · est.", snapshot.shared_total()),
                ]) {
                    cell.label(RichText::new(label).size(12.).color(theme::muted()));
                    cell.label(
                        RichText::new(value.map(amount).unwrap_or_else(|| "—".into()))
                            .strong()
                            .size(18.)
                            .color(theme::ink()),
                    );
                }
            });
        });
}

fn shared_details(ui: &mut egui::Ui, snapshot: &Snapshot) {
    let data = &snapshot.shared;
    let total = snapshot.shared_total();
    let remaining = data.remaining(total);
    let scale = total.filter(|&bytes| bytes > 0 && remaining.is_some());
    let height = (ui.ctx().content_rect().height() - 242.).max(80.);
    ui::dialog_body(ui, "performance_shared", height, |ui| {
        ui.spacing_mut().item_spacing.x = 40.;
        detail_pair(
            ui,
            [
                ("Interface fonts", Some(data.ui_fonts)),
                ("PDF & editing fonts", data.pdf_fonts),
            ],
            scale,
        );
        detail_pair(
            ui,
            [
                ("Text rendering cache", Some(data.glyphs)),
                ("Home thumbnails", Some(data.thumbnails)),
            ],
            scale,
        );
        detail_pair(
            ui,
            [
                ("Tool images & previews", Some(data.images)),
                ("Unattributed", remaining),
            ],
            scale,
        );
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
            detail_pair(ui, details, None);
            ui.label(RichText::new("These readings overlap the estimates above. A dash means a reading is unavailable.").size(12.).color(theme::muted()));
        }
    });
}

fn detail_pair(ui: &mut egui::Ui, entries: [(&str, Option<u64>); 2], scale: Option<u64>) {
    let columns = if ui.available_width() < 535. { 1 } else { 2 };
    for row in entries.chunks(columns) {
        ui.columns(columns, |cells| {
            for (cell, (label, bytes)) in cells.iter_mut().zip(row) {
                cell.spacing_mut().item_spacing.x = 6.;
                let line = cell
                    .horizontal(|ui| {
                        ui.label(*label);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(bytes.map(amount).unwrap_or_else(|| "—".into()))
                                    .strong()
                                    .color(theme::ink()),
                            );
                        });
                    })
                    .response
                    .rect;
                if let (Some(total), Some(bytes)) = (scale, bytes) {
                    let mut bar = Rect::from_min_size(
                        line.left_bottom() - vec2(0., 2.),
                        vec2(line.width(), 3.),
                    );
                    cell.painter().rect_filled(bar, 1.5, theme::track());
                    bar.set_width(bar.width() * (*bytes as f32 / total as f32));
                    cell.painter().rect_filled(bar, 1.5, theme::accent());
                }
            }
        });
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
                        let (r, _) = ui.allocate_exact_size(
                            vec2((name - 74.).max(1.), 4.),
                            egui::Sense::hover(),
                        );
                        ui.painter().rect_filled(r, 2, theme::track());
                        ui.painter().rect_filled(
                            Rect::from_min_size(
                                r.min,
                                vec2(r.width() * row.total() as f32 / max as f32, r.height()),
                            ),
                            2,
                            theme::accent(),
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
                },
            );
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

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
