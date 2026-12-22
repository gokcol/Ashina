//! On-demand, read-only accounting. Never render a page, wake a tab, open
//! files, or clone a PDF to measure it. Cache only labels and byte counts.
use super::*;

const INTERVAL: Duration = Duration::from_secs(2);

pub(in crate::desktop) struct Snapshot {
    sampled: Instant,
    process: Option<u64>,
    rows: Vec<Row>,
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
    fn sample(tabs: &mut [Tab]) -> Self {
        let mut rows: Vec<_> = tabs.iter_mut().map(Row::measure).collect();
        rows.sort_by_key(|row| std::cmp::Reverse(row.total()));
        Self {
            sampled: Instant::now(),
            process: footprint(),
            rows,
        }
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
            self.memory.performance = Some(Snapshot::sample(&mut self.tabs));
        }
    }

    pub(in crate::desktop) fn performance_window(&mut self, ctx: &egui::Context) {
        let Some(snapshot) = &mut self.memory.performance else {
            return;
        };
        if snapshot.sampled.elapsed() >= INTERVAL || snapshot.rows.len() != self.tabs.len() {
            *snapshot = Snapshot::sample(&mut self.tabs);
        }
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
                        close = ui.add(ActionButton::new(Icon::Close, "Close performance").compact()).clicked();
                        ui.weak("Updates every 2 seconds");
                    });
                });
                ui.add_space(8.);
                summary(ui, snapshot);
                ui.add_space(12.);
                if snapshot.rows.is_empty() {
                    ui.weak("Open a PDF to see its estimated memory use here.");
                    return;
                }
                ui.strong(format!("Open PDFs ({}) · estimated memory", snapshot.rows.len()));
                columns(ui, None, 0);
                ui.separator();
                let max = snapshot.rows[0].total().max(1);
                let height = (ctx.content_rect().height() - 316.).clamp(80., 360.);
                ui::dialog_body(ui, "performance_rows", height, |ui| {
                    for row in &snapshot.rows {
                        columns(ui, Some(row), max);
                    }
                });
                ui.separator();
                ui.label(RichText::new("PDF estimates include undo history, indexed text and cached pages. Shared & other is the remaining memory, which can include graphics and temporary data.").size(12.).color(theme::muted()));
            });
        if close || modal.should_close() {
            self.memory.performance = None;
        }
    }
}

fn summary(ui: &mut egui::Ui, snapshot: &Snapshot) {
    let tracked: u64 = snapshot.rows.iter().map(|row| row.total() as u64).sum();
    let other = snapshot
        .process
        .and_then(|bytes| bytes.checked_sub(tracked));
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
                    (process_label, snapshot.process),
                    ("Open PDFs · est.", Some(tracked)),
                    ("Shared & other · est.", other),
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
        let snapshot = Snapshot::sample(&mut app.tabs);
        assert_eq!(snapshot.rows[0].document, 400);
        assert_eq!(snapshot.rows[1].document, 100);
        assert!(snapshot.rows[1].text >= 7);
        assert_eq!(snapshot.rows[0].images, 0);
        #[cfg(any(target_os = "macos", windows))]
        assert!(snapshot.process.is_some_and(|bytes| bytes > 0));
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
        let mut times = vec![];
        let mut bytes = 0;
        for _ in 0..100 {
            let start = Instant::now();
            let sample = Snapshot::sample(&mut app.tabs);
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
            "15 PDFs, 600 pages, snapshot storage {bytes} bytes, p95 {:?}",
            times[94]
        );
        assert!(bytes < 16 * 1024);
    }
}
