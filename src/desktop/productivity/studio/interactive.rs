//! Preview workers wait on a private reply channel. A paused script owns only
//! the preview copy, and never blocks repaint or the Cancel command.
use super::*;
use mypdf_milestone0::automation::{InputKind, Interaction, Reply, Request};
use std::{collections::BTreeSet, time::Duration};

#[derive(Default)]
pub(super) struct Inspector {
    pub debug: bool,
    source: String,
    points: BTreeSet<usize>,
    waiting: Option<(Request, mpsc::Sender<Reply>)>,
    answer: String,
    error: String,
    focus: bool,
}

impl Inspector {
    pub fn open(&mut self, source: String) {
        if self.source != source {
            self.source = source;
            self.points.clear();
        }
        self.debug = true;
    }
    pub fn breakpoints(&self) -> Option<BTreeSet<usize>> {
        self.debug.then(|| self.points.clone())
    }
    pub fn runner(
        breakpoints: Option<BTreeSet<usize>>,
        ctx: egui::Context,
        tx: mpsc::Sender<Event>,
        cancel: Arc<mypdf_milestone0::ocr::Cancellation>,
    ) -> Interaction {
        Interaction {
            breakpoints,
            respond: Box::new(move |request| {
                cancel.check()?;
                let (reply, rx) = mpsc::channel();
                tx.send(Event::Interact(request, reply))
                    .map_err(|_| anyhow::anyhow!("Preview closed"))?;
                ctx.request_repaint();
                loop {
                    cancel.check()?;
                    match rx.recv_timeout(Duration::from_millis(100)) {
                        Ok(reply) => return Ok(reply),
                        Err(mpsc::RecvTimeoutError::Disconnected) => {
                            anyhow::bail!("Workflow canceled")
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                    }
                }
            }),
        }
    }
    fn resume(&mut self, reply: Reply) {
        if let Some((_, tx)) = self.waiting.take() {
            let _ = tx.send(reply);
        }
        self.answer.clear();
        self.error.clear();
    }
    fn lines(&mut self, ui: &mut egui::Ui, line: Option<usize>) {
        let height = (ui.ctx().content_rect().height() - 245.).clamp(110., 430.);
        let row = ui.text_style_height(&egui::TextStyle::Monospace) + 7.;
        let lines: Vec<_> = self.source.lines().collect();
        let mut scroll = egui::ScrollArea::both()
            .id_salt("debug_lines")
            .max_height(height)
            .auto_shrink([false, true]);
        if self.focus
            && let Some(n) = line
        {
            scroll = scroll.vertical_scroll_offset(
                (n.saturating_sub(4) as f32) * (row + ui.spacing().item_spacing.y),
            );
            self.focus = false;
        }
        scroll.show_rows(ui, row, lines.len(), |ui, visible| {
            for idx in visible {
                let n = idx + 1;
                let here = line == Some(n);
                let point = self.points.contains(&n);
                let text = lines[idx];
                ui.horizontal(|ui| {
                    let button = egui::Button::new(
                        RichText::new(format!("{} {n:>3}", if point { "●" } else { "·" }))
                            .monospace()
                            .color(if point {
                                theme::danger()
                            } else {
                                theme::muted()
                            }),
                    )
                    .frame(false);
                    if ui
                        .add_enabled(
                            !text.trim().is_empty() && !text.trim_start().starts_with("//"),
                            button.min_size(vec2(62., row)),
                        )
                        .on_hover_text(if point {
                            "Remove breakpoint"
                        } else {
                            "Add breakpoint"
                        })
                        .clicked()
                        && !self.points.remove(&n)
                    {
                        self.points.insert(n);
                    }
                    let label = RichText::new(text).monospace();
                    ui.add(
                        egui::Label::new(if here {
                            label
                                .color(theme::accent())
                                .background_color(theme::accent_soft())
                                .strong()
                        } else {
                            label
                        })
                        .extend(),
                    );
                });
            }
        });
    }
}

impl State {
    pub(in super::super) fn interaction_request(&mut self, req: Request, tx: mpsc::Sender<Reply>) {
        if self.cancel.is_cancelled() {
            return;
        }
        let p = &mut self.studio.inspector;
        p.waiting = Some((req, tx));
        p.answer.clear();
        p.error.clear();
        p.focus = true;
    }

    fn cancel_run(&mut self) {
        self.cancel.cancel();
        self.studio.inspector.waiting = None;
        self.studio.inspector.answer.clear();
        self.message = "Canceling…".into();
    }

    // Replace the modal body only while a question or debugger is active.
    pub(super) fn interaction_window(&mut self, ui: &mut egui::Ui) -> bool {
        let p = &mut self.studio.inspector;
        let escape = || {
            ui.ctx()
                .input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        };
        if let Some((Request::Ask(q, count), _)) = &p.waiting {
            let cancel = escape();
            ui.set_width(ui::dialog_width(ui.ctx(), 420.));
            ui::title(ui, "Script input", 19.);
            ui.add(egui::Label::new(&self.studio.flow.name).truncate());
            ui.separator();
            ui.strong(&q.label);
            let hint = match q.kind {
                InputKind::Text => "Enter text".to_string(),
                InputKind::Date => "YYYY-MM-DD".into(),
                InputKind::Number => "Whole number".into(),
                InputKind::Pages => format!("1, 3-5  ·  {count} pages"),
            };
            let mut entry = egui::TextEdit::singleline(&mut p.answer)
                .hint_text(hint)
                .id_salt(("script_value", &q.label))
                .char_limit(1024)
                .desired_width(f32::INFINITY)
                .show(ui);
            entry.state.clear_undoer();
            entry.state.store(ui.ctx(), entry.response.id);
            if p.focus {
                entry.response.request_focus();
                p.focus = false;
            }
            ui.weak("The script can read this value. Never enter a password.");
            if self.studio.files.len() > 1 {
                ui.weak("This answer will apply to every PDF in the batch.");
            }
            if !p.error.is_empty() {
                ui.colored_label(theme::danger(), &p.error);
            }
            let mut submit =
                entry.response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let mut cancel = cancel;
            ui.horizontal(|ui| {
                cancel |= ui.button("Cancel").clicked();
                submit |= ui
                    .add(ActionButton::new(Icon::Forward, "Continue").primary())
                    .clicked();
            });
            if cancel {
                self.cancel_run();
            } else if submit {
                match q.validate(&p.answer, *count) {
                    Ok(()) => {
                        self.studio
                            .resources
                            .inputs
                            .answers
                            .insert(q.clone(), p.answer.clone());
                        p.resume(Reply::Answer(p.answer.clone()));
                    }
                    Err(e) => {
                        p.error = format!("{e:#}");
                        p.focus = true;
                    }
                }
            }
            return true;
        }
        if !p.debug || self.preview.is_some() {
            return false;
        }
        let mut back = escape();
        ui.set_width(ui::dialog_width(ui.ctx(), 868.));
        let mut run = false;
        let mut next = None;
        ui.horizontal_wrapped(|ui| {
            ui::title(ui, "Debug script", 19.);
            ui.separator();
            ui.label("Click a line number to set a breakpoint.");
            if !p.points.is_empty() && ui.button("Clear breakpoints").clicked() {
                p.points.clear();
            }
        });
        let line = match &p.waiting {
            Some((Request::Paused(pause), _)) => Some(pause.line),
            _ => None,
        };
        ui.horizontal_top(|ui| {
            let width = ui.available_width();
            let wide = width > 550.;
            ui.allocate_ui(vec2(if wide { width * 0.64 } else { width }, 0.), |ui| {
                panel().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    p.lines(ui, line);
                });
            });
            if wide {
                variables(ui, p);
            }
        });
        if ui.available_width() <= 550. {
            variables(ui, p);
        }
        if !self.busy && !self.message.is_empty() {
            ui.add(egui::Label::new(&self.message).truncate())
                .on_hover_text(&self.message);
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if self.busy {
                back |= ui.button("Stop").clicked();
                if line.is_some() {
                    if ui.add(ActionButton::new(Icon::Forward, "Step")).clicked() {
                        next = Some(Reply::Step);
                    }
                    if ui
                        .add(ActionButton::new(Icon::Sparkle, "Continue").primary())
                        .clicked()
                    {
                        next = Some(Reply::Continue(p.points.clone()));
                    }
                } else {
                    ui.spinner();
                    ui.label(&self.message);
                }
            } else {
                back |= ui
                    .add(ActionButton::new(Icon::Back, "Back to editor"))
                    .clicked();
                let label = if p.points.is_empty() {
                    "Step into script"
                } else {
                    "Run to breakpoint"
                };
                run = ui
                    .add(ActionButton::new(Icon::Forward, label).primary())
                    .clicked();
            }
        });
        if back {
            p.debug = false;
            if self.busy {
                self.cancel_run();
            }
        } else if run {
            self.automation_preview(ui.ctx(), false);
        } else if let Some(r) = next {
            p.resume(r);
        }
        true
    }
}

fn variables(ui: &mut egui::Ui, p: &Inspector) {
    let Some((Request::Paused(pause), _)) = &p.waiting else {
        ui.weak("When paused, you’ll see variables and changes here.");
        return;
    };
    ui.vertical(|ui| {
        ui.strong(format!("Paused at line {}", pause.line));
        ui.weak(format!("{} pages · {} changes", pause.pages, pause.changes));
        ui.separator();
        ui::caption(ui, "Variables");
        let h = (ui.ctx().content_rect().height() - 370.).clamp(75., 280.);
        egui::ScrollArea::vertical()
            .id_salt("debug_vars")
            .max_height(h)
            .show(ui, |ui| {
                if pause.variables.is_empty() {
                    ui.weak("No variables yet.");
                }
                for (name, value) in &pause.variables {
                    ui.add(
                        egui::Label::new(RichText::new(name).monospace().color(theme::accent()))
                            .truncate(),
                    )
                    .on_hover_text(name);
                    ui.add(egui::Label::new(value).wrap());
                }
                if let Some(line) = &pause.last_log {
                    ui.separator();
                    ui::caption(ui, "Latest message");
                    ui.label(line);
                }
            });
    });
}
