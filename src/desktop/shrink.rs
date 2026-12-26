//! Reduce File Size previews one quality at a time without modifying the session.
use super::*;
use mypdf_milestone0::{
    annotations,
    compress::{self, Level},
    security::Protection,
};
use std::sync::atomic::{AtomicBool, Ordering};

pub(super) fn size(bytes: usize) -> String {
    let kb = bytes as f64 / 1024.;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if kb < 1024. {
        format!("{kb:.0} KB")
    } else {
        format!("{:.1} MB", kb / 1024.)
    }
}

fn savings(before: usize, after: usize) -> String {
    let pct = 100. * before.saturating_sub(after) as f64 / before.max(1) as f64;
    if pct < 1. {
        "<1% smaller".into()
    } else if pct > 99. {
        ">99% smaller".into()
    } else {
        format!("{pct:.0}% smaller")
    }
}

type Key = (u64, u64);

#[derive(Clone)]
pub(super) struct Prepared {
    pub(super) level: Level,
    key: Key,
    bytes: Vec<u8>,
    before: usize,
    after: usize,
    protected: bool,
}

impl Prepared {
    fn displayed_size(&self) -> String {
        // Save applies fresh encryption, which can change the encoded length slightly.
        if self.protected {
            format!("≈ {}", size(self.after))
        } else {
            size(self.after)
        }
    }

    pub(super) fn apply(self, key: Key) -> anyhow::Result<(Vec<u8>, String)> {
        anyhow::ensure!(
            key == self.key,
            "This PDF has changed. Open Reduce File Size again."
        );
        let message = format!(
            "Reduced from {} to {} ({}). Save to keep it.",
            size(self.before),
            self.displayed_size(),
            savings(self.before, self.after)
        );
        Ok((self.bytes, message))
    }
}

enum Preview {
    Reduced(Prepared),
    Unchanged(usize),
}

type Outcome = Result<Preview, String>;

struct Job {
    rx: mpsc::Receiver<Outcome>,
    cancel: Arc<AtomicBool>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

pub(super) struct Dialog {
    key: Key,
    level: Level,
    job: Option<Job>,
    result: Option<Outcome>,
}

// Like Save, include outstanding annotations and the document's existing
// protection. The preview itself is only held in memory and stays editable.
fn output_len(bytes: &[u8], protection: Option<&Protection>) -> anyhow::Result<usize> {
    match protection {
        Some(policy) => Ok(policy.save(bytes)?.len()),
        None => Ok(bytes.len()),
    }
}

fn preview(
    key: Key,
    level: Level,
    bytes: &[u8],
    protection: Option<&Protection>,
    cancel: &AtomicBool,
) -> anyhow::Result<Preview> {
    let cancelled = || cancel.load(Ordering::Relaxed);
    let before = output_len(bytes, protection)?;
    let Some((compressed, _)) = compress::reduce_with_cancel(bytes, level, cancelled)? else {
        return Ok(Preview::Unchanged(before));
    };
    anyhow::ensure!(!cancelled(), "Compression cancelled");
    // A document edit reloads its annotations, and Save serializes them.
    // Measure that final representation, including regenerated appearances.
    let marks = annotations::load(&lopdf::Document::load_mem(&compressed)?);
    let after = output_len(&annotations::export(&compressed, &marks)?, protection)?;
    if after >= before {
        return Ok(Preview::Unchanged(before));
    }
    Ok(Preview::Reduced(Prepared {
        level,
        key,
        bytes: compressed,
        before,
        after,
        protected: protection.is_some(),
    }))
}

impl Dialog {
    #[cfg(test)]
    pub(super) fn ready(&self) -> bool {
        self.result.is_some()
    }

    fn choose(&mut self, level: Level) {
        if self.level != level {
            self.level = level;
            self.result = None;
            if let Some(job) = &self.job {
                job.cancel.store(true, Ordering::Relaxed);
            }
        }
    }

    fn update(&mut self, tab: &Tab, ctx: &egui::Context) {
        if let Some(job) = &self.job {
            let outcome = match job.rx.try_recv() {
                Ok(outcome) => outcome,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => Err("Could not calculate the compressed size.".into()),
            };
            // A fast click through several levels only starts the last choice.
            if !job.cancel.load(Ordering::Relaxed) {
                self.result = Some(outcome);
            }
            self.job = None;
        }
        if self.result.is_some() {
            return;
        }
        let Some(session) = &tab.session else { return };
        let (key, level) = (self.key, self.level);
        let source = session.source.clone();
        let marks = (key.1 != 0).then(|| session.annotations.clone());
        let protection = tab.protection.clone();
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        self.job = Some(Job {
            rx,
            cancel: cancel.clone(),
        });
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let current = match marks {
                    Some(marks) => std::borrow::Cow::Owned(annotations::export(&source, &marks)?),
                    None => std::borrow::Cow::Borrowed(source.as_ref()),
                };
                preview(key, level, &current, protection.as_ref(), &cancel)
            }))
            .map_err(|_| "Could not compress this PDF. Your document is unchanged.".to_owned())
            .and_then(|r| r.map_err(|error| format!("{error:#}")));
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }

    fn summary(&self, ui: &mut egui::Ui, original: usize) {
        let (before, after) = match &self.result {
            Some(Ok(Preview::Reduced(p))) => (p.before, Some(p.displayed_size())),
            Some(Ok(Preview::Unchanged(bytes))) => (*bytes, Some(size(*bytes))),
            _ => (original, None),
        };
        egui::Frame::new()
            .fill(theme::accent_soft())
            .inner_margin(14)
            .corner_radius(12)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let w = ui.available_width();
                let (r, response) = ui.allocate_exact_size(vec2(w, 45.), egui::Sense::hover());
                response.widget_info(|| {
                    let mut text = format!("Current size {}", size(before));
                    if let Some(label) = &after {
                        text.push_str(&format!(", after compression {label}"));
                    }
                    egui::WidgetInfo::labeled(egui::WidgetType::Label, true, text)
                });
                let p = ui.painter();
                let left = r.left() + w * 0.225;
                let right = r.left() + w * 0.775;
                for (x, label) in [(left, "Current size"), (right, "After compression")] {
                    p.text(
                        pos2(x, r.top()),
                        egui::Align2::CENTER_TOP,
                        label,
                        FontId::proportional(12.),
                        theme::muted(),
                    );
                }
                let y = r.bottom() - 13.;
                p.text(
                    pos2(left, y),
                    egui::Align2::CENTER_CENTER,
                    size(before),
                    ui::strong(ui, 20.),
                    theme::ink(),
                );
                p.text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    "→",
                    FontId::proportional(21.),
                    theme::muted(),
                );
                if let Some(label) = after {
                    p.text(
                        pos2(right, y),
                        egui::Align2::CENTER_CENTER,
                        label,
                        ui::strong(ui, 20.),
                        theme::accent(),
                    );
                } else if self.result.is_none() {
                    ui.put(
                        Rect::from_center_size(pos2(right, y), vec2(18., 18.)),
                        egui::Spinner::new().size(18.),
                    );
                } else {
                    p.text(
                        pos2(right, y),
                        egui::Align2::CENTER_CENTER,
                        "—",
                        ui::strong(ui, 20.),
                        theme::muted(),
                    );
                }
            });
        ui.vertical_centered(|ui| match &self.result {
            None => ui.label(RichText::new("Calculating compressed size…").color(theme::muted())),
            Some(Ok(Preview::Reduced(p))) => ui
                .label(
                    RichText::new(format!(
                        "Save {}  ·  {}",
                        size(p.before - p.after),
                        savings(p.before, p.after)
                    ))
                    .strong()
                    .color(theme::success()),
                )
                .on_hover_text(if p.protected {
                    "The protected file size may vary slightly when saved.".to_owned()
                } else {
                    format!("{} bytes → {} bytes", p.before, p.after)
                }),
            Some(Ok(Preview::Unchanged(_))) => {
                ui.label(RichText::new("No size reduction at this quality.").color(theme::muted()))
            }
            Some(Err(message)) => ui.label(RichText::new(message).color(theme::danger())),
        });
    }

    fn options(&mut self, ui: &mut egui::Ui) {
        for choice in Level::ALL {
            let selected = self.level == choice;
            let (rect, response) =
                ui.allocate_exact_size(vec2(ui.available_width(), 45.), egui::Sense::click());
            response.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::RadioButton,
                    ui.is_enabled(),
                    selected,
                    choice.label(),
                )
            });
            let p = ui.painter();
            let bg = if selected {
                theme::accent_soft()
            } else if response.hovered() {
                theme::control_hover()
            } else {
                theme::surface()
            };
            let border = if selected || response.has_focus() {
                theme::accent()
            } else {
                theme::line()
            };
            p.rect(
                rect,
                9,
                bg,
                Stroke::new(1., border),
                egui::StrokeKind::Inside,
            );
            let center = rect.left_center() + vec2(19., 0.);
            p.circle_stroke(
                center,
                6.5,
                Stroke::new(
                    1.5,
                    if selected {
                        theme::accent()
                    } else {
                        theme::muted()
                    },
                ),
            );
            if selected {
                p.circle_filled(center, 3.5, theme::accent());
            }
            p.text(
                rect.min + vec2(36., 5.),
                egui::Align2::LEFT_TOP,
                choice.label(),
                ui::strong(ui, 13.5),
                theme::ink(),
            );
            p.text(
                rect.min + vec2(36., 23.),
                egui::Align2::LEFT_TOP,
                choice.detail(),
                FontId::proportional(12.),
                theme::muted(),
            );
            if response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                self.choose(choice);
                ui.ctx().request_repaint();
            }
        }
    }
}

impl Viewer {
    fn shrink_key(&self) -> Option<Key> {
        let tab = self.tabs.get(self.active)?;
        let session = tab.session.as_ref()?;
        (session.editable && tab.signed_original.is_none()).then_some((tab.id, session.revision()))
    }

    pub(super) fn request_shrink(&mut self) {
        let Some(key) = self.shrink_key() else {
            self.status = Some((
                "This PDF is read-only or signed. Compression would rewrite it.".into(),
                true,
            ));
            return;
        };
        if !self.can_save_document() || self.pending_document_edits(&self.tabs[self.active]) {
            self.status = Some((
                "Finish the current edit or save before reducing the file size.".into(),
                false,
            ));
            return;
        }
        self.shrink = Some(Dialog {
            key,
            level: Level::Medium,
            job: None,
            result: None,
        });
    }

    pub(super) fn shrink_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.shrink.take() else {
            return;
        };
        if self.shrink_key() != Some(dialog.key)
            || self.home.visible
            || self.pending_document_edits(&self.tabs[self.active])
        {
            return;
        }
        let tab = &self.tabs[self.active];
        dialog.update(tab, ctx);
        let mut apply = false;
        let mut cancel = false;
        let modal = egui::Modal::new(egui::Id::new("reduce_file_size"))
            .backdrop_color(Color32::from_black_alpha(64))
            .frame(ui::modal_frame())
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 76.).clamp(270., 390.));
                ui::modal_close(ui, true);
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(36., 36.), egui::Sense::hover());
                    ui::badge(
                        ui.painter(),
                        r,
                        Icon::Extract,
                        ui::Fill::Brand,
                        Color32::WHITE,
                    );
                    ui.add_space(4.);
                    ui.vertical(|ui| {
                        ui::title(ui, "Reduce file size", 17.);
                        ui.label(
                            RichText::new("Text and vector graphics stay sharp.")
                                .size(12.)
                                .color(theme::muted()),
                        );
                    });
                });
                ui.add_space(8.);
                dialog.summary(ui, tab.session.as_ref().unwrap().source.len());
                ui.add_space(6.);
                egui::ScrollArea::vertical()
                    .id_salt("quality")
                    .max_height((ctx.content_rect().height() - 282.).max(96.))
                    .show(ui, |ui| {
                        dialog.options(ui);
                    });
                ui.add_space(10.);
                let half = (ui.available_width() - 10.) / 2.;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.;
                    ui.allocate_ui(vec2(half, 32.), |ui| {
                        cancel =
                            ui::dialog_button(ui, "Cancel", ui::DialogTone::Secondary).clicked();
                    });
                    ui.allocate_ui(vec2(half, 32.), |ui| {
                        let enabled = matches!(dialog.result, Some(Ok(Preview::Reduced(_))))
                            && self.can_save_document();
                        ui.add_enabled_ui(enabled, |ui| {
                            apply =
                                ui::dialog_button(ui, "Reduce", ui::DialogTone::Primary).clicked();
                        });
                    });
                });
            });
        if cancel || modal.should_close() {
            return;
        }
        if apply && let Some(Ok(Preview::Reduced(prepared))) = dialog.result {
            self.content_change(ctx, content::Edit::ReduceSize(prepared));
            return;
        }
        self.shrink = Some(dialog);
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use eframe::App;

    pub(in crate::desktop) fn sample_pdf() -> Vec<u8> {
        let image = image::RgbImage::from_fn(400, 300, |x, y| {
            image::Rgb([(x % 251) as u8, (y % 241) as u8, ((x * y) % 239) as u8])
        });
        let mut png = std::io::Cursor::new(vec![]);
        image.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let blank = mypdf_milestone0::convert::blank(595., 842.).unwrap();
        mypdf_milestone0::content::add_image(&blank, 1, [40., 40., 555., 426.], &png.into_inner())
            .unwrap()
    }

    #[test]
    fn a_cancelled_job_or_an_outdated_preview_cannot_edit_the_document() {
        let bytes = sample_pdf();
        let flag = AtomicBool::new(true);
        assert!(preview((1, 0), Level::High, &bytes, None, &flag).is_err());
        flag.store(false, Ordering::Relaxed);
        let Preview::Reduced(p) = preview((1, 0), Level::Small, &bytes, None, &flag).unwrap()
        else {
            panic!()
        };
        assert!(p.clone().apply((1, 1)).is_err());
        assert!(p.apply((2, 0)).is_err());
        let blank = mypdf_milestone0::convert::blank(595., 842.).unwrap();
        let optimized = compress::reduce(&blank, Level::Medium)
            .map(|p| p.0)
            .unwrap_or(blank);
        assert!(
            matches!(preview((1,1),Level::Medium,&optimized,None,&flag).unwrap(),Preview::Unchanged(n) if n==optimized.len())
        );
    }

    #[test]
    fn protected_preview_counts_the_password_protected_output() {
        let policy = Protection::new(zeroize::Zeroizing::new("test-only".to_owned()));
        let Preview::Reduced(p) = preview(
            (1, 0),
            Level::Smaller,
            &sample_pdf(),
            Some(&policy),
            &AtomicBool::new(false),
        )
        .unwrap() else {
            panic!()
        };
        assert!(p.displayed_size().starts_with('≈'));
        let mut session = annotations::Session::new(sample_pdf().into(), vec![], true);
        session.commit_document(p.bytes).unwrap();
        let saved = policy.save(&session.snapshot_bytes().unwrap()).unwrap();
        // Encryption writes fresh random data for each save. The rounded
        // size must still match, including the overhead of the protection.
        assert_eq!(size(p.after), size(saved.len()));
        assert!(p.after > session.snapshot_bytes().unwrap().len());
        assert!(mypdf_milestone0::security::needs_password(&saved));
    }

    #[test]
    fn reducing_the_file_size_is_an_edit_that_says_how_much() {
        let photo = sample_pdf();
        let before = photo.len();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Photo.pdf");
        std::fs::write(&path, &photo).unwrap();
        app.open(path.clone(), &ctx);
        let input = |app: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1100., 800.))),
                    ..Default::default()
                },
                |ctx| app.update(ctx, &mut eframe::Frame::_new_kittest()),
            )
        };
        let frame = |app: &mut Viewer| {
            let _ = input(app, vec![]);
        };
        let click = |app: &mut Viewer, label: &str| {
            let output = input(app, vec![]);
            let rect = output
                .platform_output
                .accesskit_update
                .unwrap()
                .nodes
                .into_iter()
                .find(|(_, node)| node.label() == Some(label))
                .unwrap_or_else(|| panic!("Missing {label}"))
                .1
                .bounds()
                .unwrap();
            let pos = pos2(
                ((rect.x0 + rect.x1) / 2.) as f32,
                ((rect.y0 + rect.y1) / 2.) as f32,
            );
            for pressed in [true, false] {
                let _ = input(
                    app,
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
        };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while app.tabs[0].session.as_ref().is_none_or(|s| !s.editable) {
            assert!(std::time::Instant::now() < deadline);
            frame(&mut app);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let session = app.tabs[0].session.as_mut().unwrap();
        session
            .commit(vec![annotations::Annotation::new(
                0,
                [15., 450., 135., 480.],
                annotations::Kind::Rectangle,
                Default::default(),
            )])
            .unwrap();
        let revision = session.revision();
        app.request_shrink();
        assert_eq!(app.shrink.as_ref().unwrap().level, Level::Medium);
        frame(&mut app);
        frame(&mut app);
        click(&mut app, "Cancel");
        assert!(app.shrink.is_none());
        assert_eq!(app.tabs[0].session.as_ref().unwrap().revision(), revision);
        app.action("shrink", &ctx);
        frame(&mut app);
        frame(&mut app);
        click(&mut app, Level::Smaller.label());
        assert_eq!(app.shrink.as_ref().unwrap().level, Level::Smaller);
        click(&mut app, Level::Minimum.label());
        while app.shrink.as_ref().unwrap().result.is_none() {
            assert!(std::time::Instant::now() < deadline);
            frame(&mut app);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let Ok(Preview::Reduced(prepared)) = app.shrink.as_ref().unwrap().result.as_ref().unwrap()
        else {
            panic!("Expected savings")
        };
        assert_eq!(prepared.level, Level::Minimum);
        let shown = prepared.after;
        assert_eq!(app.tabs[0].session.as_ref().unwrap().revision(), revision);
        assert_eq!(std::fs::read(&path).unwrap(), photo);
        click(&mut app, "Reduce");
        assert!(app.shrink.is_none());
        while app.content.busy || app.tabs[0].session.as_ref().unwrap().revision() == revision {
            assert!(std::time::Instant::now() < deadline, "{:?}", app.status);
            frame(&mut app);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let after = app.tabs[0].session.as_ref().unwrap().source.len();
        assert_eq!(
            shown,
            app.tabs[0]
                .session
                .as_ref()
                .unwrap()
                .snapshot_bytes()
                .unwrap()
                .len()
        );
        assert!(after < before, "{after} {before}");
        let (message, error) = app.status.clone().unwrap();
        assert!(!error && message.starts_with("Reduced from"), "{message}");
        app.action("save", &ctx);
        while app.saving_tab.is_some() {
            assert!(std::time::Instant::now() < deadline);
            frame(&mut app);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let on_disk = std::fs::read(&path).unwrap();
        assert_eq!(on_disk.len(), shown);
        assert_eq!(
            annotations::load(&lopdf::Document::load_mem(&on_disk).unwrap()).len(),
            1
        );
        let session = app.tabs[0].session.as_mut().unwrap();
        session.undo();
        assert_eq!(session.revision(), revision);
        assert_eq!(session.source.as_ref(), photo);
        assert_eq!(size(830 * 1024), "830 KB");
        assert_eq!(size(12_400_000), "11.8 MB");
    }
}
