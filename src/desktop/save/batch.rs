//! One review for the requested documents. Save serially and defer *all* closes
//! until every selected file has succeeded and its revision is still current.
use super::*;

pub(in crate::desktop) enum Purpose {
    All,
    Tabs(Vec<u64>),
    Quit,
}
impl Purpose {
    fn includes(&self, id: u64) -> bool {
        match self {
            Self::Tabs(ids) => ids.contains(&id),
            _ => true,
        }
    }
}

struct Item {
    id: u64,
    revision: u64,
    save: bool,
}

pub(in crate::desktop) struct Batch {
    purpose: Purpose,
    items: Vec<Item>,
    next: usize,
}

impl Batch {
    // A document that has already been written must remain clean. Only the
    // original reviewed edits may still be pending or marked for discard.
    fn still_current(&self, tab: &Tab) -> bool {
        !save::modified(tab)
            || self.items.iter().enumerate().any(|(index, item)| {
                item.id == tab.id
                    && (index >= self.next || !item.save)
                    && item.revision == tab.session.as_ref().map_or(0, |s| s.revision())
            })
    }
}

impl Viewer {
    pub(in crate::desktop) fn begin_save_batch(&mut self, purpose: Purpose, ctx: &egui::Context) {
        if self.save_batch.is_some()
            || self.close_intent.is_some()
            || self.close_after_save.is_some()
        {
            return;
        }
        if self.saving_tab.is_some()
            || self.digital.busy
            || self.signature_busy
            || self.editor.asset_busy
            || self.content.busy
            || self.organizer.busy
        {
            self.status = Some((
                "Wait for the current operation before saving or closing.".into(),
                false,
            ));
            return;
        }
        let targets: Vec<_> = self
            .tabs
            .iter()
            .map(|t| t.id)
            .filter(|id| purpose.includes(*id))
            .collect();
        if let Some(id) = targets.iter().find(|id| self.pending_form_edits(**id)) {
            self.focus_pending_form_edits(*id);
            self.status = Some((
                "Apply or discard the pending form changes first.".into(),
                false,
            ));
            return;
        }
        if self
            .content
            .pending_text()
            .is_some_and(|id| targets.contains(&id))
        {
            self.content.after_text = Some(content::AfterText::SaveBatch(purpose));
            self.content.new_commit = true;
            self.finish_new_text(ctx);
            return;
        }
        if targets.iter().any(|id| self.unfinished_edit(Some(*id)))
            || (self
                .tabs
                .get(self.active)
                .is_some_and(|t| purpose.includes(t.id))
                && !self.apply_pending_annotation())
        {
            return;
        }
        self.remember_reading(ctx, true);
        let items: Vec<_> = self
            .tabs
            .iter()
            .filter(|t| purpose.includes(t.id) && save::modified(t))
            .map(|t| Item {
                id: t.id,
                revision: t.session.as_ref().map_or(0, |s| s.revision()),
                save: true,
            })
            .collect();
        let review = !matches!(purpose, Purpose::All) && !items.is_empty();
        let batch = Batch {
            purpose,
            items,
            next: 0,
        };
        if review {
            self.save_batch = Some(batch);
        } else {
            self.advance_save_batch(batch, ctx);
        }
    }

    fn advance_save_batch(&mut self, mut batch: Batch, ctx: &egui::Context) {
        // A native picker, another editor, or a pending worker may have
        // produced a later edit since review. Never discard an unseen version.
        if self.content.busy
            || self.organizer.busy
            || self.signature_busy
            || self.digital.busy
            || self
                .tabs
                .iter()
                .filter(|t| batch.purpose.includes(t.id))
                .any(|t| {
                    self.pending_document_edits(t)
                        || self.has_unfinished_shape(t.id)
                        || !batch.still_current(t)
                })
        {
            self.status = Some((
                "A document changed. Review your open PDFs before continuing.".into(),
                true,
            ));
            return;
        }
        while let Some(item) = batch.items.get(batch.next) {
            batch.next += 1;
            if !item.save {
                continue;
            }
            let Some(index) = self.tabs.iter().position(|t| t.id == item.id) else {
                self.status = Some((
                    "An open document is unavailable. Saving stopped.".into(),
                    true,
                ));
                return;
            };
            let tab = &self.tabs[index];
            if tab.session.is_none() {
                self.status = Some((
                    format!("Wait for {} to open before saving.", tab.name()),
                    false,
                ));
                return;
            }
            self.save_intent = Intent::Automatic;
            self.write_document(index, ctx, None);
            // Cancellation or a missing baseline leaves all tabs open.
            if self.saving_tab == Some(item.id) {
                self.save_batch = Some(batch);
            }
            return;
        }
        match batch.purpose {
            Purpose::All => {
                let message = match batch.items.len() {
                    0 => "All documents are already saved.".to_owned(),
                    1 => "Saved 1 document.".to_owned(),
                    count => format!("Saved {count} documents."),
                };
                self.status = Some((message, false));
            }
            Purpose::Quit => self.approve_exit(ctx),
            Purpose::Tabs(ids) => {
                for i in (0..self.tabs.len()).rev() {
                    if ids.contains(&self.tabs[i].id) {
                        self.close(i);
                    }
                }
            }
        }
    }

    pub(in crate::desktop) fn save_batch_dialog(&mut self, ctx: &egui::Context) {
        let Some(batch) = self.save_batch.as_mut() else {
            return;
        };
        let mut cancel = false;
        let mut proceed = false;
        // Keep the same controls and hit targets for the completion frame.
        // The worker can finish between pressing and releasing Cancel.
        let progress = batch.next.checked_sub(1).map(|i| batch.items[i].id);
        let modal = egui::Modal::new(egui::Id::new("save_batch"))
            .frame(ui::modal_frame())
            .show(ctx, |ui| {
                ui.set_width(ui::dialog_width(ctx, 440.));
                ui::modal_close(ui, true);
                if let Some(id) = progress {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.heading("Saving documents…");
                    });
                    if let Some(t) = self.tabs.iter().find(|t| t.id == id) {
                        ui.add(egui::Label::new(t.name()).truncate());
                    }
                    ui.small("Cancel stops after this file and keeps the documents open.");
                    cancel = ui.button("Cancel").clicked();
                    return;
                }
                ui.heading(format!("Save changes to {} PDFs?", batch.items.len()));
                ui.add_space(6.);
                ui.label("Unchecked changes will be discarded when closing.");
                ui.add_space(4.);
                ui::dialog_scroll(ui, "save_batch_files", 340., 278., |ui| {
                    for item in &mut batch.items {
                        let Some(t) = self.tabs.iter().find(|t| t.id == item.id) else {
                            continue;
                        };
                        ui.push_id(item.id, |ui| {
                            ui.horizontal(|ui| {
                                let checkbox = ui.checkbox(&mut item.save, "");
                                ui.vertical(|ui| {
                                    let name = ui.add(
                                        egui::Label::new(t.name())
                                            .truncate()
                                            .sense(egui::Sense::click()),
                                    );
                                    checkbox.labelled_by(name.id);
                                    if name.clicked() {
                                        item.save = !item.save;
                                    }
                                    let location = if t.has_destination {
                                        t.path
                                            .parent()
                                            .unwrap_or_else(|| std::path::Path::new("."))
                                            .display()
                                            .to_string()
                                    } else {
                                        "Choose a location when saving".into()
                                    };
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&location).small().color(theme::muted()),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(location);
                                });
                            });
                        });
                    }
                });
                ui.add_space(8.);
                let count = batch.items.iter().filter(|item| item.save).count();
                let (label, tone) = if count == 0 {
                    ("Don’t Save", ui::DialogTone::Destructive)
                } else if count == batch.items.len() {
                    ("Save All", ui::DialogTone::Primary)
                } else {
                    ("Save Selected", ui::DialogTone::Primary)
                };
                ui.columns(2, |columns| {
                    let primary = usize::from(!cfg!(target_os = "windows"));
                    cancel = ui::dialog_button(
                        &mut columns[1 - primary],
                        "Cancel",
                        ui::DialogTone::Secondary,
                    )
                    .clicked();
                    proceed = ui::dialog_button(&mut columns[primary], label, tone).clicked();
                });
            });
        let completed =
            progress.is_some() && self.saving_tab.is_none() && !ctx.input(|i| i.pointer.any_down());
        if cancel || ui::cancelled(&modal) {
            self.save_batch = None;
        } else if (proceed || completed)
            && let Some(batch) = self.save_batch.take()
        {
            self.advance_save_batch(batch, ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::tests::{click_event, test_button_center};
    use mypdf_milestone0::annotations::{self, Annotation, Kind};
    use std::time::{Duration, Instant};

    fn wait(app: &mut Viewer, ctx: &egui::Context, ready: impl Fn(&Viewer) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(15);
        while !ready(app) {
            assert!(Instant::now() < deadline, "{:?}", app.status);
            app.events(ctx);
            if app.save_batch.is_some() && app.saving_tab.is_none() {
                dialog(app, ctx, vec![]);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    fn add_mark(tab: &mut Tab) {
        let session = tab.session.as_mut().unwrap();
        let mut marks = session.annotations.clone();
        marks.push(Annotation::new(
            0,
            [12., 30., 38., 95.],
            Kind::Rectangle,
            Default::default(),
        ));
        session.commit(marks).unwrap();
    }
    fn fixture() -> (tempfile::TempDir, Viewer, egui::Context) {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        for name in ["First.pdf", "Second.pdf", "Clean.pdf"] {
            let file = dir.path().join(name);
            std::fs::write(&file, mypdf_milestone0::convert::blank(500., 700.).unwrap()).unwrap();
            app.open(file, &ctx);
        }
        wait(&mut app, &ctx, |a| {
            a.tabs.iter().all(|t| t.session.is_some())
        });
        add_mark(&mut app.tabs[0]);
        add_mark(&mut app.tabs[1]);
        (dir, app, ctx)
    }
    fn count_marks(tab: &Tab) -> usize {
        annotations::load(&lopdf::Document::load(&tab.path).unwrap()).len()
    }

    fn dialog(app: &mut Viewer, ctx: &egui::Context, events: Vec<egui::Event>) -> egui::FullOutput {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(720., 480.))),
                events,
                ..Default::default()
            },
            |ctx| app.close_dialog(ctx),
        )
    }
    fn click(app: &mut Viewer, ctx: &egui::Context, label: &str) {
        for _ in 0..3 {
            dialog(app, ctx, vec![]);
        }
        let output = dialog(app, ctx, vec![]);
        let at = if label == "first checkbox" {
            let nodes = &output
                .platform_output
                .accesskit_update
                .as_ref()
                .unwrap()
                .nodes;
            let r = nodes
                .iter()
                .filter(|(_, n)| n.role() == egui::accesskit::Role::CheckBox)
                .filter_map(|(_, n)| n.bounds())
                .min_by(|a, b| a.y0.total_cmp(&b.y0))
                .unwrap();
            pos2(((r.x0 + r.x1) / 2.) as f32, ((r.y0 + r.y1) / 2.) as f32)
        } else {
            test_button_center(&output, label)
        };
        assert!(at.y > 0. && at.y < 480., "{label}: {at:?}");
        for pressed in [true, false] {
            dialog(app, ctx, click_event(at, pressed));
        }
    }
    #[test]
    fn save_all_writes_only_modified_documents_without_changing_tabs() {
        let (_dir, mut app, ctx) = fixture();
        // Replacing a clean file must neither trigger a write nor block the other saves.
        std::fs::write(&app.tabs[2].path, b"changed elsewhere").unwrap();
        app.action("save_all", &ctx);
        wait(&mut app, &ctx, |a| a.saving_tab.is_none());
        assert!(app.save_batch.is_none() && !app.exit_approved);
        assert_eq!(app.active, 2);
        assert_eq!(app.tabs.len(), 3);
        assert!(app.tabs.iter().all(|t| !app.document_needs_save(t)));
        assert_eq!(
            [count_marks(&app.tabs[0]), count_marks(&app.tabs[1])],
            [1, 1]
        );
        assert_eq!(
            std::fs::read(&app.tabs[2].path).unwrap(),
            b"changed elsewhere"
        );
    }

    #[test]
    fn single_quit_dialog_saves_only_checked_documents() {
        let (_dir, mut app, ctx) = fixture();
        for label in ["Close dialog", "Cancel"] {
            app.request_close(None, &ctx);
            click(&mut app, &ctx, label);
            assert!(!app.exit_approved && app.save_batch.is_none() && app.saving_tab.is_none());
            assert_eq!(app.tabs.len(), 3);
        }
        app.request_close(None, &ctx);
        click(&mut app, &ctx, "first checkbox");
        assert!(!app.save_batch.as_ref().unwrap().items[0].save);
        click(&mut app, &ctx, "Save Selected");
        wait(&mut app, &ctx, |a| a.saving_tab.is_none());
        assert!(app.exit_approved);
        assert_eq!(
            [count_marks(&app.tabs[0]), count_marks(&app.tabs[1])],
            [0, 1]
        );
    }

    #[test]
    fn failed_save_keeps_checked_unchecked_and_clean_tabs_open() {
        let (_dir, mut app, ctx) = fixture();
        std::fs::write(&app.tabs[1].path, b"other editor").unwrap();
        let ids = app.tabs.iter().map(|t| t.id).collect();
        app.begin_save_batch(Purpose::Tabs(ids), &ctx);
        click(&mut app, &ctx, "first checkbox");
        click(&mut app, &ctx, "Save Selected");
        wait(&mut app, &ctx, |a| a.saving_tab.is_none());
        assert!(!app.exit_approved && app.save_batch.is_none());
        assert_eq!(app.tabs.len(), 3);
        assert!(app.tabs[..2].iter().all(|t| app.document_needs_save(t)));
        assert_eq!(count_marks(&app.tabs[0]), 0);
        assert_eq!(std::fs::read(&app.tabs[1].path).unwrap(), b"other editor");
        assert!(app.status.as_ref().unwrap().0.contains("changed outside"));
    }

    #[test]
    fn cancelling_progress_finishes_at_most_the_current_write_and_keeps_tabs_open() {
        let (_dir, mut app, ctx) = fixture();
        app.request_close(None, &ctx);
        click(&mut app, &ctx, "Save All");
        assert!(app.saving_tab.is_some());
        click(&mut app, &ctx, "Cancel");
        wait(&mut app, &ctx, |a| a.saving_tab.is_none());
        assert!(app.save_batch.is_none() && !app.exit_approved);
        assert_eq!(app.tabs.len(), 3);
        assert_eq!(
            [count_marks(&app.tabs[0]), count_marks(&app.tabs[1])],
            [1, 0]
        );
        assert!(app.document_needs_save(&app.tabs[1]));
    }

    #[test]
    fn cancellation_wins_when_the_last_save_completes_in_the_same_frame() {
        for label in ["Cancel", "Close dialog", "Escape"] {
            let (_dir, mut app, ctx) = fixture();
            app.request_close(None, &ctx);
            click(&mut app, &ctx, "first checkbox");
            click(&mut app, &ctx, "Save Selected");
            for _ in 0..3 {
                dialog(&mut app, &ctx, vec![]);
            }
            let output = dialog(&mut app, &ctx, vec![]);
            let at = (label != "Escape").then(|| test_button_center(&output, label));
            let deadline = Instant::now() + Duration::from_secs(15);
            while app.saving_tab.is_some() {
                assert!(Instant::now() < deadline);
                app.events(&ctx);
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(!app.exit_approved);
            if let Some(at) = at {
                dialog(&mut app, &ctx, click_event(at, true));
                assert!(!app.exit_approved);
                dialog(&mut app, &ctx, click_event(at, false));
            } else {
                dialog(
                    &mut app,
                    &ctx,
                    vec![egui::Event::Key {
                        key: egui::Key::Escape,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }],
                );
            }
            assert!(app.save_batch.is_none() && !app.exit_approved, "{label}");
            assert_eq!(app.tabs.len(), 3);
            assert!(app.document_needs_save(&app.tabs[0]));
            assert_eq!(
                [count_marks(&app.tabs[0]), count_marks(&app.tabs[1])],
                [0, 1]
            );
        }
    }

    #[test]
    fn newer_edits_during_multi_save_are_never_closed_or_overwritten() {
        let (_dir, mut app, ctx) = fixture();
        app.request_close(None, &ctx);
        click(&mut app, &ctx, "Save All");
        assert!(app.saving_tab.is_some());
        add_mark(&mut app.tabs[0]);
        wait(&mut app, &ctx, |a| a.saving_tab.is_none());
        assert!(app.save_batch.is_none() && !app.exit_approved);
        assert_eq!(app.tabs.len(), 3);
        assert!(app.tabs[..2].iter().all(|t| app.document_needs_save(t)));
        assert_eq!(
            [count_marks(&app.tabs[0]), count_marks(&app.tabs[1])],
            [1, 0]
        );
    }
}
