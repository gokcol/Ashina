//! Review threads stay with the annotation and share document Undo and safe saving.
use super::*;
use mypdf_milestone0::{annotations::Annotation, review_tools::is_comment};
#[derive(Default)]
pub(super) struct State {
    pub open: bool,
    pub selected: Option<String>,
    filter: String,
    status: usize,
    color: Option<[f32; 3]>,
    error: Option<String>,
    job: Option<std::sync::mpsc::Receiver<Result<JobResult, String>>>,
    pending: Option<PendingImport>,
}
enum JobResult {
    Saved,
    Import(PendingImport),
}
struct PendingImport {
    tab: u64,
    revision: u64,
    incoming: Vec<Annotation>,
    added: usize,
    conflicts: usize,
}
impl State {
    #[cfg(test)]
    pub(super) fn preview_import(&mut self, tab: &Tab) {
        self.pending = Some(PendingImport {
            tab: tab.id,
            revision: tab.session.as_ref().unwrap().revision(),
            incoming: Vec::new(),
            added: 1,
            conflicts: 0,
        });
    }

    pub(super) fn owns_input(&self) -> bool {
        self.pending.is_some()
    }
    fn filtered<'a>(&self, marks: &'a [Annotation]) -> Vec<&'a Annotation> {
        let author = self.filter.trim().to_lowercase();
        marks
            .iter()
            .filter(|a| {
                is_comment(a)
                    && self.color.is_none_or(|color| a.style.color == color)
                    && (author.is_empty()
                        || a.object.review.author.to_lowercase().contains(&author)
                        || a.object
                            .review
                            .replies
                            .iter()
                            .any(|reply| reply.author.to_lowercase().contains(&author)))
            })
            .collect()
    }

    fn has_filters(&self) -> bool {
        self.status != 0 || self.color.is_some() || !self.filter.is_empty()
    }

    fn clear_filters(&mut self) {
        self.status = 0;
        self.color = None;
        self.filter.clear();
    }

    fn filters(&mut self, ui: &mut egui::Ui, marks: &[Annotation]) -> egui::Response {
        ui.horizontal(|ui| {
            let clear = ActionButton::new(Icon::Reload, "Clear filters");
            let actions = ActionButton::new(Icon::More, "Review actions").dropdown();
            let clear = if ui.available_width() < 552. {
                clear.compact()
            } else {
                clear
            };
            let color_width = 126.;
            let space = clear.width(ui)
                + actions.width(ui)
                + color_width
                + 3. * ui.spacing().item_spacing.x;
            ui.add(
                egui::TextEdit::singleline(&mut self.filter)
                    .hint_text("Filter by author…")
                    .desired_width(
                        (ui.available_width() - space - 2. * ui::FIELD_MARGIN.x).max(24.),
                    )
                    .min_size(vec2(0., ui::control_height()))
                    .margin(ui::FIELD_MARGIN)
                    .vertical_align(egui::Align::Center),
            )
            .widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Filter by author")
            });
            egui::ComboBox::from_id_salt("review_color")
                .selected_text(self.color.map_or_else(|| "All colors".into(), color_label))
                .width(color_width)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.color, None, "All colors");
                    let mut colors = vec![];
                    for a in marks.iter().filter(|a| is_comment(a)) {
                        if !colors.contains(&a.style.color) {
                            colors.push(a.style.color);
                            ui.selectable_value(
                                &mut self.color,
                                Some(a.style.color),
                                color_label(a.style.color),
                            );
                        }
                    }
                });
            if ui.add_enabled(self.has_filters(), clear).clicked() {
                self.clear_filters();
            }
            ui.add_enabled(self.job.is_none() && self.pending.is_none(), actions)
        })
        .inner
    }

    fn comments<'a>(&mut self, ui: &mut egui::Ui, marks: &'a [Annotation]) -> Vec<&'a Annotation> {
        // Compute counts after author/color input but before narrowing by status.
        let mut shown = self.filtered(marks);
        let resolved = shown.iter().filter(|a| a.object.review.resolved).count();
        if let Some(status) = ui::segmented(
            ui,
            &[
                &format!("All ({})", shown.len()),
                &format!("Open ({})", shown.len() - resolved),
                &format!("Resolved ({resolved})"),
            ],
            self.status,
        ) {
            self.status = status;
        }
        if self.status != 0 {
            shown.retain(|a| a.object.review.resolved == (self.status == 2));
        }
        shown
    }
}

fn color_label(rgb: [f32; 3]) -> egui::WidgetText {
    let [r, g, b] = rgb.map(|c| (c * 255.).round() as u8);
    let mut label = egui::text::LayoutJob::default();
    let font = FontId::proportional(12.);
    label.append(
        "●",
        0.,
        egui::TextFormat::simple(font.clone(), Color32::from_rgb(r, g, b)),
    );
    label.append(
        &format!("#{r:02X}{g:02X}{b:02X}"),
        5.,
        egui::TextFormat::simple(font, theme::ink()),
    );
    label.into()
}

fn review_actions(button: &egui::Response, editable: bool, count: usize) -> Option<&'static str> {
    let mut action = None;
    egui::Popup::menu(button).show(|ui| {
        for (key, label) in [
            ("pdf", "Save PDF summary…"),
            ("csv", "Save CSV summary…"),
            ("export", "Export comments…"),
            ("import", "Import comments…"),
        ] {
            let import = key == "import";
            if ui
                .add_enabled(
                    if import { editable } else { count > 0 },
                    ActionButton::new(if import { Icon::Import } else { Icon::Export }, label),
                )
                .clicked()
            {
                action = Some(key);
                ui.close();
            }
        }
        ui.separator();
        ui.weak("Summaries and exports use the filtered list.");
        ui.weak("Comment exchange uses Ashina review files.");
    });
    action
}

fn comment_row(ui: &mut egui::Ui, a: &Annotation, selected: bool, height: f32) -> egui::Response {
    let review = &a.object.review;
    let author = review.author.trim();
    let author = if author.is_empty() {
        "Unknown author"
    } else {
        author
    };
    let status = if review.resolved { "Resolved" } else { "Open" };
    let summary = format!("Page {} · {status} · {author}", a.page + 1);
    let text = a.kind.text().unwrap_or("").trim();
    let text = if text.is_empty() {
        a.kind.label()
    } else {
        text.lines().next().unwrap_or_default()
    };
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::hover());
    let response = ui.interact(row, ui.id().with(&a.id), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::Button,
            true,
            selected,
            format!("{summary} · {text}"),
        )
    });
    if selected || response.hovered() {
        ui.painter().rect_filled(
            row,
            8.,
            if selected {
                theme::accent_soft()
            } else {
                theme::hover()
            },
        );
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            row,
            8.,
            Stroke::new(1.5, theme::accent()),
            egui::StrokeKind::Inside,
        );
    }
    let [r, g, b] = a.style.color.map(|c| (c * 255.).round() as u8);
    ui.painter().circle(
        row.left_top() + vec2(14., 16.),
        5.,
        Color32::from_rgb(r, g, b),
        Stroke::new(1., theme::line()),
    );
    for (value, y, font, color) in [
        (
            summary.as_str(),
            8.,
            FontId::proportional(12.),
            if selected {
                theme::accent()
            } else {
                theme::muted()
            },
        ),
        (text, 26., ui::strong(ui, 13.), theme::ink()),
    ] {
        let mut job = egui::text::LayoutJob::simple_singleline(value.into(), font, color);
        job.wrap = egui::text::TextWrapping::truncate_at_width((row.width() - 36.).max(1.));
        ui.painter().galley(
            row.left_top() + vec2(27., y),
            ui.painter().layout_job(job),
            color,
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn thread(
    ui: &mut egui::Ui,
    composer: &mut comment_thread::State,
    id: u64,
    a: &Annotation,
    editable: bool,
) -> Option<comment_thread::Action> {
    let review = &a.object.review;
    // Keep ordinary replies and both actions visible even at touch density. An
    // unusually long, unfinished reply can scroll independently of the thread.
    let reserve = ui::control_height() * 2. + 66.;
    let height = (ui.available_height() - reserve).max(60.);
    egui::ScrollArea::vertical()
        .id_salt(("review_replies", id, &a.id))
        .max_height(height)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.scope(|ui| {
                ui.spacing_mut().interact_size.y = 20.;
                ui.horizontal(|ui| {
                    if review.resolved {
                        pill(ui, "Resolved", theme::success());
                    } else {
                        pill(ui, "Open", theme::accent());
                    }
                    ui.label(
                        RichText::new(format!("{} · Page {}", a.kind.label(), a.page + 1)).strong(),
                    );
                });
                comment_thread::author_header(ui, &review.author, review.created);
            });
            if let Some(text) = a.kind.text().filter(|text| !text.is_empty()) {
                ui.add(egui::Label::new(text).wrap().selectable(true));
            }
            comment_thread::replies(ui, a);
        });
    ui.separator();
    egui::ScrollArea::vertical()
        .id_salt(("review_composer", id, &a.id))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            composer.composer(ui, id, a, editable && !a.object.locked)
        })
        .inner
}

impl Viewer {
    pub(super) fn review_window(&mut self, ctx: &egui::Context) {
        self.review_jobs(ctx);
        if !self.review.open {
            return;
        }
        let Some(t) = self.tabs.get(self.active) else {
            self.review.open = false;
            return;
        };
        let Some(s) = &t.session else { return };
        let id = t.id;
        let marks = &s.annotations;
        let editable = s.editable && !self.content.busy && !self.organizer.busy;
        let mut open = true;
        let mut change = None;
        let mut jump = None;
        let mut export = None;
        let max_size = (ctx.content_rect().size() - vec2(48., 112.)).max(vec2(480., 270.));
        let initial = vec2(700., 480.).min(max_size);
        let window = ui::window(ctx, "Review comments")
            .open(&mut open)
            .default_pos(ctx.content_rect().center() - (initial + vec2(26., 74.)) * 0.5)
            .frame(ui::title_frame(
                ctx,
                egui::Frame::window(&ctx.style()).inner_margin(12),
            ))
            .default_size(initial)
            .min_size(vec2(480., 320.).min(max_size))
            .max_size(max_size);
        panels::utility(ctx, "review", window, |ui| {
            ui.spacing_mut().item_spacing = vec2(8., 6.);
            let actions = self.review.filters(ui, marks);
            let filtered = self.review.comments(ui, marks);
            if let Some(action) = review_actions(&actions, editable, filtered.len()) {
                export = Some((action, filtered.iter().copied().cloned().collect()));
            }
            if self.review.job.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.weak("Processing comments…");
                });
            }
            if let Some(e) = &self.review.error {
                ui.colored_label(theme::danger(), e);
            }
            if filtered.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add_space(24.);
                    if self.review.has_filters() {
                        ui::title(ui, "No matching comments", 16.);
                        ui.weak("Clear filters to show all comments.");
                    } else {
                        ui::title(ui, "No comments yet", 16.);
                        ui.weak("Choose Annotate → Comment to add the first one.");
                    }
                });
                return;
            }
            // The detail pane and exports must always refer to the same list.
            // Keep the preferred ID so clearing a filter restores its draft.
            let mut selected = filtered
                .iter()
                .copied()
                .find(|a| Some(&a.id) == self.review.selected.as_ref())
                .unwrap_or(filtered[0]);
            ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
            ui.columns(2, |cols| {
                let row_height = ui::target_size(51.);
                egui::ScrollArea::vertical()
                    .id_salt(("review_list", id))
                    .auto_shrink([false, false])
                    .show_rows(&mut cols[0], row_height, filtered.len(), |ui, range| {
                        for &a in &filtered[range] {
                            if comment_row(ui, a, selected.id == a.id, row_height).clicked() {
                                self.review.selected = Some(a.id.clone());
                                selected = a;
                                jump = Some(a.page);
                            }
                        }
                    });
                if let Some(action) = thread(
                    &mut cols[1],
                    &mut self.editor.comment_thread,
                    id,
                    selected,
                    editable,
                ) {
                    change = Some((selected.id.clone(), action));
                }
            });
        });
        self.review.open = open;
        if let Some(t) = self.tabs.iter_mut().find(|t| t.id == id)
            && let Some(page) = jump
        {
            t.jump(page);
        }
        if let Some((note, action)) = change {
            // Flush a note editor before applying a reply to its latest revision.
            if self.apply_pending_annotation() {
                self.apply_comment_action(id, &note, action);
            }
        }
        if let Some((action, marks)) = export {
            self.review_action(action, marks);
        }
    }

    fn review_action(&mut self, action: &str, marks: Vec<Annotation>) {
        if !self.apply_pending_annotation() {
            return;
        }
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        if self.content.busy
            || self.organizer.busy
            || self.content.pending_text().is_some()
            || self.pending_form_edits(tab.id)
            || self.table.has_editor(tab.id)
        {
            self.review.error =
                Some("Finish the current edit before exchanging or summarizing comments.".into());
            return;
        }
        let Some(session) = &tab.session else { return };
        let tab_id = tab.id;
        let revision = session.revision();
        let bytes = match session.snapshot_bytes() {
            Ok(bytes) => bytes,
            Err(e) => {
                self.review.error = Some(e.to_string());
                return;
            }
        };
        let existing = session.annotations.clone();
        let path = menu::with_file_dialog(self._native_menu.as_ref(), || {
            if action == "import" {
                rfd::FileDialog::new()
                    .set_title("Import Ashina review comments")
                    .add_filter("Ashina review", &["mypdf-review"])
                    .pick_file()
            } else {
                let (name, extension) = match action {
                    "pdf" => ("Review summary.pdf", "pdf"),
                    "csv" => ("Review summary.csv", "csv"),
                    _ => ("Review comments.mypdf-review", "mypdf-review"),
                };
                rfd::FileDialog::new()
                    .set_title("Save review copy")
                    .set_file_name(name)
                    .add_filter("Review file", &[extension])
                    .save_file()
            }
        });
        let Some(path) = path else { return };
        let (sender, receiver) = std::sync::mpsc::channel();
        self.review.job = Some(receiver);
        self.review.error = None;
        let action = action.to_owned();
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                || -> anyhow::Result<JobResult> {
                    use mypdf_milestone0::{convert, review_tools};
                    if action == "import" {
                        let input = convert::read_bounded(&path, review_tools::MAX_EXCHANGE_BYTES)?;
                        let incoming = review_tools::import_comments(&bytes, &input)?;
                        let (_, added, conflicts) =
                            review_tools::merge_comments(&existing, &incoming);
                        return Ok(JobResult::Import(PendingImport {
                            tab: tab_id,
                            revision,
                            incoming,
                            added,
                            conflicts,
                        }));
                    }
                    let output = match action.as_str() {
                        "pdf" => review_tools::pdf_summary(&bytes, &marks, |_, _| true)?,
                        "csv" => mypdf_milestone0::review::csv(&marks).into_bytes(),
                        _ => review_tools::export_comments(&bytes, &marks)?,
                    };
                    viewer::save_copy(&path, &output)?;
                    Ok(JobResult::Saved)
                },
            ))
            .map_err(|_| "Could not process the review file. The document is unchanged.".to_owned())
            .and_then(|r| r.map_err(|e| e.to_string()));
            let _ = sender.send(result);
        });
    }
    fn review_jobs(&mut self, ctx: &egui::Context) {
        if let Some(job) = &self.review.job {
            match job.try_recv() {
                Ok(result) => {
                    self.review.job = None;
                    match result {
                        Ok(JobResult::Saved) => {
                            self.status = Some(("Review copy saved".into(), false))
                        }
                        Ok(JobResult::Import(pending)) => self.review.pending = Some(pending),
                        Err(e) => {
                            self.review.error = Some(e);
                            self.review.open = true;
                        }
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.review.job = None;
                    self.review.error = Some("Review operation did not finish.".into());
                    self.review.open = true;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
        }
        let Some(pending) = &self.review.pending else {
            return;
        };
        let mut import = false;
        let mut cancel = false;
        let modal = egui::Modal::new(egui::Id::new("review_import_preview")).frame(ui::modal_frame()).show(ctx,|ui|{
            ui.set_width(400.);
            ui::modal_close(ui, true);
            ui.heading("Import review comments");
            ui.label(format!("{} new comments · {} changed versions kept as separate comments",pending.added,pending.conflicts));
            ui.weak("Exact duplicates are skipped. Your existing comments stay unchanged. You can undo the entire import.");
            ui.horizontal(|ui|{cancel=ui.button("Cancel").clicked();import=ui.add_enabled(pending.added>0,ActionButton::new(Icon::Open,"Import comments").primary()).clicked();});
        });
        if import {
            let pending = self.review.pending.take().unwrap();
            let result = (|| -> anyhow::Result<()> {
                let tab = self
                    .tabs
                    .iter_mut()
                    .find(|t| t.id == pending.tab)
                    .ok_or_else(|| anyhow::anyhow!("The document was closed"))?;
                let session = tab
                    .session
                    .as_mut()
                    .ok_or_else(|| anyhow::anyhow!("The document is not ready"))?;
                anyhow::ensure!(
                    session.editable && session.revision() == pending.revision,
                    "The document changed. Import again to compare with the latest edits."
                );
                let (merged, _, _) = mypdf_milestone0::review_tools::merge_comments(
                    &session.annotations,
                    &pending.incoming,
                );
                session.commit(merged)?;
                session.name_last_change("Import review comments");
                Ok(())
            })();
            match result {
                Ok(()) => self.status = Some(("Review comments imported".into(), false)),
                Err(e) => self.review.error = Some(e.to_string()),
            }
        } else if cancel || ui::cancelled(&modal) {
            self.review.pending = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mypdf_milestone0::{
        annotations::{Kind, Style},
        review::Reply,
    };

    fn note(author: &str, message: &str, resolved: bool) -> Annotation {
        let mut note = Annotation::new(
            0,
            [40., 70., 62., 92.],
            Kind::Note {
                text: message.into(),
            },
            Style::default(),
        );
        note.object.review.author = author.into();
        note.object.review.resolved = resolved;
        note
    }

    #[test]
    fn matches_reply_authors_and_combines_author_and_color() {
        let mut first = note("Kai", "Draft", false);
        first.object.review.replies.push(Reply {
            author: "Sofia".into(),
            text: "Review".into(),
            created: 0,
        });
        let mut second = note("Sofia", "Done", true);
        second.style.color = [1., 0., 0.];
        let marks = [first, second, note("Kai", "Another comment", false)];
        let mut state = State {
            filter: " SOFIA ".into(),
            ..Default::default()
        };
        assert_eq!(state.filtered(&marks), [&marks[0], &marks[1]]);
        state.color = Some(marks[0].style.color);
        assert_eq!(state.filtered(&marks), [&marks[0]]);
        state.clear_filters();
        assert_eq!(state.filtered(&marks).len(), 3);
    }

    #[test]
    fn review_actions_fit_and_filters_hide_threads_without_losing_drafts() {
        let original = theme::density();
        for density in theme::Density::ALL {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
            ui::set_density(&ctx, density).unwrap();
            app.new_blank(&ctx);
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
            while app.tabs[0].session.is_none() {
                app.events(&ctx);
                assert!(std::time::Instant::now() < deadline);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            let first = note("Kai", "First note", false);
            app.review.selected = Some(first.id.clone());
            let session = app.tabs[0].session.as_mut().unwrap();
            session
                .commit(vec![first, note("Sofia", "Second note", true)])
                .unwrap();
            let revision = session.revision();
            app.review.open = true;
            let frame = |app: &mut Viewer, events| {
                ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(720., 480.))),
                        events,
                        ..Default::default()
                    },
                    |ctx| app.review_window(ctx),
                )
            };
            let target = |output: &egui::FullOutput, label: &str| {
                let r = output
                    .platform_output
                    .accesskit_update
                    .as_ref()
                    .unwrap()
                    .nodes
                    .iter()
                    .find(|(_, node)| node.label() == Some(label))
                    .unwrap_or_else(|| panic!("Missing {label} at {density:?}"))
                    .1
                    .bounds()
                    .unwrap();
                assert!(
                    r.x0 >= 0. && r.y0 >= 0. && r.x1 <= 720. && r.y1 <= 480.,
                    "{label} at {density:?} {r:?}"
                );
                for shape in &output.shapes {
                    if let egui::Shape::Text(text) = &shape.shape
                        && text.galley.job.text == label
                    {
                        assert!(
                            shape.clip_rect.contains_rect(text.visual_bounding_rect()),
                            "{label} clipped at {density:?}: {:?} in {:?}",
                            text.visual_bounding_rect(),
                            shape.clip_rect
                        );
                    }
                }
                pos2(((r.x0 + r.x1) / 2.) as f32, ((r.y0 + r.y1) / 2.) as f32)
            };
            let click = |app: &mut Viewer, label: &str| {
                let pos = target(&frame(app, vec![]), label);
                for pressed in [true, false] {
                    frame(
                        app,
                        vec![
                            egui::Event::PointerMoved(pos),
                            egui::Event::PointerButton {
                                pos,
                                pressed,
                                button: egui::PointerButton::Primary,
                                modifiers: egui::Modifiers::NONE,
                            },
                        ],
                    );
                }
                frame(app, vec![])
            };
            let visible = |output: &egui::FullOutput, text: &str| {
                output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Text(t) if t.galley.job.text == text))
            };
            for _ in 0..4 {
                frame(&mut app, vec![]);
            }
            let output = frame(&mut app, vec![]);
            for label in [
                "All (2)",
                "Open (1)",
                "Resolved (1)",
                "Clear filters",
                "Review actions",
                "Resolve",
                "Post reply",
            ] {
                target(&output, label);
            }
            click(&mut app, "Write a reply");
            let draft = "Reply for first only";
            let output = frame(&mut app, vec![egui::Event::Text(draft.into())]);
            assert!(visible(&output, draft));
            let output = click(&mut app, "Resolved (1)");
            target(&output, "Reopen");
            assert!(!visible(&output, draft) && !visible(&output, "First note"));
            app.review.filter = "Nobody".into();
            let output = frame(&mut app, vec![]);
            assert!(visible(&output, "No matching comments"));
            assert!(!visible(&output, "Second note"));
            let output = click(&mut app, "Clear filters");
            assert!(!app.review.has_filters());
            assert!(visible(&output, draft));
            click(&mut app, "Review actions");
            let menu = frame(&mut app, vec![]);
            for label in [
                "Save PDF summary…",
                "Save CSV summary…",
                "Export comments…",
                "Import comments…",
            ] {
                target(&menu, label);
            }
            assert_eq!(app.tabs[0].session.as_ref().unwrap().revision(), revision);
        }
        theme::set_density(original);
    }
}
