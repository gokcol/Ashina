//! Optional document checks. Keep results attached to the exact tab and revision.
use super::*;
use mypdf_milestone0::health::{Check, Finding, Report};
use std::sync::{
    Weak,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

pub(super) struct CheckWindow {
    tab: u64,
    revision: u64,
    source: Option<Weak<[u8]>>,
    cancel: Arc<AtomicBool>,
    progress: Arc<AtomicUsize>,
    rx: mpsc::Receiver<Report>,
    result: Option<Result<Report, ()>>,
}

impl Drop for CheckWindow {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

fn row(ui: &mut egui::Ui, finding: &Finding) -> Option<usize> {
    let icon = match finding.check {
        Check::Signature => Icon::Shield,
        Check::Required => Icon::Form,
        Check::Review => Icon::Note,
        Check::Attachment => Icon::Document,
        Check::Hidden => Icon::Lock,
        Check::Overflow => Icon::TextArea,
        Check::Font => Icon::Text,
    };
    let color = if matches!(
        finding.check,
        Check::Required | Check::Overflow | Check::Signature
    ) {
        theme::warning()
    } else {
        theme::accent()
    };
    let mut jump = None;
    ui.horizontal(|ui| {
        // show_rows assumes a fixed height, including document-wide rows
        // where there is no page button to reserve the control height.
        let (rect, _) =
            ui.allocate_exact_size(vec2(24., ui::control_height()), egui::Sense::hover());
        let icon_rect = Rect::from_center_size(rect.center(), vec2(18., 18.));
        ui::draw_icon(ui.painter(), icon_rect, icon, color);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(page) = finding.page
                && ui
                    .add_sized(
                        [78., ui::control_height()],
                        egui::Button::new(format!("Page {}", page + 1)),
                    )
                    .clicked()
            {
                jump = Some(page);
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let label = egui::Label::new(&finding.message).truncate();
                if let Some(page) = finding.page {
                    if ui
                        .add(label.sense(egui::Sense::click()))
                        .on_hover_text(&finding.message)
                        .clicked()
                    {
                        jump = Some(page);
                    }
                } else {
                    ui.add(label).on_hover_text(&finding.message);
                }
            });
        });
    });
    jump
}

fn results(ui: &mut egui::Ui, report: &Report) -> Option<usize> {
    let mut jump = None;
    ui.small("Checks common form, review, layout, font and privacy issues. Verify signatures separately.");
    if !report.incomplete.is_empty() {
        ui.collapsing("Partial check · show limitations", |ui| {
            egui::ScrollArea::vertical()
                .id_salt("health_limits")
                .max_height(68.)
                .show(ui, |ui| {
                    for message in &report.incomplete {
                        ui.small(*message);
                    }
                });
        });
    } else if report.findings.is_empty() {
        ui.strong("No issues found in the checks performed.");
    }
    if !report.findings.is_empty() {
        ui.strong("Review before signing or sharing");
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(
                ui,
                ui::control_height(),
                report.findings.len(),
                |ui, range| {
                    for finding in report.findings.iter().skip(range.start).take(range.len()) {
                        if let Some(page) = row(ui, finding) {
                            jump = Some(page);
                        }
                    }
                },
            );
    }
    jump
}

impl Viewer {
    fn health_blocked(&self, tab: &Tab) -> bool {
        self.content.busy
            || self.organizer.busy
            || self.signature_busy
            || self.digital.busy
            || self.pending_document_edits(tab)
            || self.table.has_editor(tab.id)
            || self.has_unfinished_shape(tab.id)
    }
    pub(super) fn open_health(&mut self, ctx: &egui::Context) {
        if self.home.visible || self.comparison.is_some() || self.xfa_text_view().is_some() {
            self.status = Some((
                "Open the original PDF view to check document health.".into(),
                false,
            ));
            return;
        }
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        if self.health_blocked(tab) {
            self.status = Some((
                "Finish the current edit or operation before checking document health.".into(),
                false,
            ));
            return;
        }
        let Some(session) = &tab.session else {
            self.status = Some((
                "Wait for the PDF to open before checking document health.".into(),
                false,
            ));
            return;
        };
        if self.health.as_ref().is_some_and(|state| {
            state.tab == tab.id
                && state.revision == session.revision()
                && state.result.is_none()
                && !state.cancel.load(Ordering::Relaxed)
        }) {
            return;
        }
        let signed =
            (tab.signed || tab.signed_original.is_some()) && !tab.signatures.no_active_signatures();
        let report = Report::current(&session.annotations, &tab.pages, signed);
        let bytes = session.source.clone();
        let (tx, rx) = mpsc::channel();
        let progress = Arc::new(AtomicUsize::new(0));
        let cancel = Arc::new(AtomicBool::new(false));
        self.health = Some(CheckWindow {
            tab: tab.id,
            revision: session.revision(),
            source: Some(Arc::downgrade(&bytes)),
            progress: progress.clone(),
            cancel: cancel.clone(),
            rx,
            result: None,
        });
        let wake = ctx.clone();
        std::thread::spawn(move || {
            if let Some(report) = report.inspect(bytes, |p| {
                progress.store(p, Ordering::Relaxed);
                !cancel.load(Ordering::Relaxed)
            }) {
                let _ = tx.send(report);
                wake.request_repaint();
            }
        });
    }

    pub(super) fn health_window(&mut self, ctx: &egui::Context) {
        let Some(mut state) = self.health.take() else {
            return;
        };
        let Some(tab) = self.tabs.get(self.active).filter(|t| t.id == state.tab) else {
            return;
        };
        if self.home.visible || self.comparison.is_some() || self.xfa_text_view().is_some() {
            return;
        }
        let stale = tab.session.as_ref().is_none_or(|s| {
            s.revision() != state.revision
                || state
                    .source
                    .as_ref()
                    .is_none_or(|old| !Weak::ptr_eq(old, &Arc::downgrade(&s.source)))
        });
        if stale {
            state.source = None;
            state.cancel.store(true, Ordering::Relaxed);
        }
        if !stale && state.result.is_none() {
            match state.rx.try_recv() {
                Ok(r) => state.result = Some(Ok(r)),
                Err(mpsc::TryRecvError::Disconnected) => state.result = Some(Err(())),
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(120))
                }
            }
        }
        let mut open = true;
        let mut jump = None;
        let mut recheck = false;
        let blocked = self.health_blocked(tab);
        let window = ui::window(ctx, "Document health")
            .open(&mut open)
            .collapsible(false)
            .default_size(vec2(450., 290.))
            .min_size(vec2(320., 205.));
        panels::utility(ctx, "health", window, |ui| {
            ui.add(egui::Label::new(RichText::new(tab.name()).color(theme::muted())).truncate());
            ui.separator();
            if blocked {
                ui.label("Finish the current edit or operation to review results.");
            } else if stale || matches!(state.result, Some(Err(()))) {
                ui.label(if stale {
                    "The document has changed."
                } else {
                    "The check could not finish."
                });
                recheck = ui
                    .add(ActionButton::new(Icon::Reload, "Check again"))
                    .clicked();
            } else if let Some(Ok(report)) = &state.result {
                jump = results(ui, report);
            } else {
                ui.horizontal(|ui| {
                    ui.spinner();
                    let page = state.progress.load(Ordering::Relaxed) + 1;
                    ui.label(format!("Checking page {page} of {}…", tab.pages.len()));
                });
            }
        });
        if open {
            self.health = Some(state);
            if recheck {
                self.open_health(ctx);
            }
            if let Some(page) = jump
                && page < self.tabs[self.active].pages.len()
            {
                if self.editor.mode == editing::Mode::Pages {
                    self.editor.mode = editing::Mode::Read;
                }
                self.tabs[self.active].jump(page);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_rows_match_the_scroll_height_even_without_a_page() {
        let ctx = egui::Context::default();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                for page in [None, Some(0), None] {
                    let before = ui.cursor().min.y;
                    row(
                        ui,
                        &Finding {
                            check: Check::Hidden,
                            page,
                            message: "Review".into(),
                        },
                    );
                    let step = ui.cursor().min.y - before;
                    assert!(
                        (step - ui::control_height() - ui.spacing().item_spacing.y).abs() < 0.5,
                        "{page:?}: {step}"
                    );
                }
            });
        });
    }
}
