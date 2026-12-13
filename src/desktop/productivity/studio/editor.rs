//! Reorder visual steps, inspect one action or edit the generated program.
use super::*;
use mypdf_milestone0::automation::Target;

#[derive(Clone, Copy)]
struct Drag(usize);

pub(super) fn icon(step: &Step) -> Icon {
    match step {
        Step::PageNumbers => Icon::HeaderFooter,
        Step::Watermark { .. } => Icon::Watermark,
        Step::Compress { .. } => Icon::Crop,
        Step::Ocr => Icon::Ocr,
        Step::Rotate { .. } => Icon::RotateRight,
        Step::RemoveMetadata => Icon::Shield,
        Step::SetTitle { .. } => Icon::Text,
        Step::SetAuthor { .. } => Icon::Person,
        Step::Ask { .. } => Icon::Form,
        Step::Script { .. } => Icon::Sparkle,
    }
}

fn step_menu(ui: &mut egui::Ui, button: &str) -> Option<Step> {
    let mut choice = None;
    ui.menu_button(button, |ui| {
        ui.set_min_width(184.);
        for step in [
            Step::PageNumbers,
            Step::Watermark {
                text: "DRAFT".into(),
                percent: 20,
            },
            Step::Rotate {
                pages: String::new(),
                clockwise: true,
            },
            Step::Ocr,
            Step::Compress {
                quality: Quality::Balanced,
            },
            Step::SetTitle {
                text: "Report".into(),
            },
            Step::SetAuthor {
                text: String::new(),
            },
            Step::RemoveMetadata,
            Step::Ask {
                target: Target::Author,
                label: "Author".into(),
            },
            Step::Script {
                code: "print(doc.page_count());".into(),
            },
        ] {
            if matches!(step, Step::Script { .. }) {
                ui.separator();
            }
            if ui
                .add(ActionButton::new(icon(&step), step.label()))
                .clicked()
            {
                choice = Some(step);
                ui.close();
            }
        }
    });
    choice
}

fn inspect(ui: &mut egui::Ui, step: &mut Step, id: egui::Id, code_id: &mut Option<egui::Id>) {
    match step {
        Step::Ask { target, label } => {
            ui.label("Use the answer for");
            let old = *target;
            egui::ComboBox::from_id_salt(id)
                .selected_text(target.name())
                .show_ui(ui, |ui| {
                    for t in Target::ALL {
                        ui.selectable_value(target, t, t.name());
                    }
                });
            if old != *target && *label == old.name() {
                *label = target.name().into();
            }
            ui.label("Prompt");
            ui.add(
                egui::TextEdit::singleline(label)
                    .char_limit(100)
                    .desired_width(f32::INFINITY),
            );
            ui.weak("A preview asks once for each input. The batch uses the same answers.");
        }
        Step::Watermark { text, percent } => {
            ui.label("Text");
            ui.add(
                egui::TextEdit::singleline(text)
                    .char_limit(256)
                    .desired_width(f32::INFINITY),
            );
            ui.label("Opacity");
            ui.add(egui::Slider::new(percent, 5..=100).suffix("%"));
        }
        Step::SetTitle { text } | Step::SetAuthor { text } => {
            ui.add(
                egui::TextEdit::singleline(text)
                    .char_limit(1024)
                    .hint_text("Leave empty to clear")
                    .desired_width(f32::INFINITY),
            );
        }
        Step::Compress { quality } => {
            egui::ComboBox::from_id_salt(id)
                .selected_text(quality.level().label())
                .show_ui(ui, |ui| {
                    for q in Quality::ALL {
                        ui.selectable_value(quality, q, q.level().label());
                    }
                });
            ui.weak(quality.level().detail());
        }
        Step::Rotate { pages, clockwise } => {
            ui.label("Pages");
            ui.add(
                egui::TextEdit::singleline(pages)
                    .char_limit(256)
                    .hint_text("All pages or 1, 3-5"),
            );
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(clockwise, false, "90° left");
                ui.selectable_value(clockwise, true, "90° right");
            });
        }
        Step::Ocr => {
            ui.weak("Run offline OCR on pages with fewer than 20 non-space characters.");
        }
        Step::RemoveMetadata => {
            ui.weak("Remove document metadata. Page content, comments and attachments remain.");
        }
        Step::PageNumbers => {
            ui.weak("Add the page number and total at the bottom center of each page.");
        }
        Step::Script { code } => {
            *code_id = Some(id);
            code::editor(ui, id, code);
        }
    }
}

impl Studio {
    pub(super) fn reorder(&mut self, from: usize, to: usize) {
        if from != to && from < self.flow.steps.len() && to < self.flow.steps.len() {
            let step = self.flow.steps.remove(from);
            self.flow.steps.insert(to, step);
            self.selected = to;
            self.epoch += 1;
        }
    }

    fn list(&mut self, ui: &mut egui::Ui, inline: bool) {
        ui.horizontal(|ui| {
            ui::caption(ui, &format!("Steps · {}", self.flow.steps.len()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let choice = ui
                    .add_enabled_ui(self.flow.steps.len() < MAX_STEPS, |ui| {
                        step_menu(ui, "+ Add action")
                    })
                    .inner;
                if let Some(step) = choice {
                    self.selected = self.flow.steps.len();
                    self.flow.steps.push(step);
                    self.epoch += 1;
                }
            });
        });
        ui.add_space(4.);
        if self.flow.steps.is_empty() {
            ui.weak("Choose Add action to begin.");
        }
        let mut move_to = None;
        let mut remove = None;
        let count = self.flow.steps.len();
        for (i, step) in self.flow.steps.iter_mut().enumerate() {
            let selected = self.selected == i;
            let row = ui
                .push_id(("step", self.epoch, i), |ui| {
                    egui::Frame::new()
                        .inner_margin(6.)
                        .corner_radius(10)
                        .fill(if selected {
                            theme::accent_soft()
                        } else {
                            theme::surface()
                        })
                        .stroke(Stroke::new(
                            1.,
                            if selected {
                                theme::accent_line()
                            } else {
                                theme::line()
                            },
                        ))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.dnd_drag_source(ui.id().with("drag"), Drag(i), |ui| {
                                    ui.label(
                                        RichText::new(format!("{:02}", i + 1))
                                            .color(theme::muted())
                                            .size(12.),
                                    );
                                })
                                .response
                                .on_hover_text("Drag to reorder");
                                if ui
                                    .add(ActionButton::new(icon(step), step.label()))
                                    .clicked()
                                {
                                    self.selected = i;
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui
                                            .add(
                                                ActionButton::new(Icon::Trash, "Remove step")
                                                    .compact(),
                                            )
                                            .clicked()
                                        {
                                            remove = Some(i);
                                        }
                                        for (symbol, tip, enabled, to) in [
                                            ("↓", "Move down", i + 1 < count, i + 1),
                                            ("↑", "Move up", i > 0, i.saturating_sub(1)),
                                        ] {
                                            if ui
                                                .add_enabled(
                                                    enabled,
                                                    egui::Button::new(symbol)
                                                        .frame(false)
                                                        .min_size(vec2(20., 28.)),
                                                )
                                                .on_hover_text(tip)
                                                .clicked()
                                            {
                                                move_to = Some((i, to));
                                            }
                                        }
                                    },
                                );
                            });
                            if inline && selected {
                                inspect(ui, step, ui.id().with("inline"), &mut self.code_id);
                            }
                        })
                        .response
                })
                .inner;
            if row.dnd_hover_payload::<Drag>().is_some() {
                ui.painter().rect_stroke(
                    row.rect,
                    10,
                    Stroke::new(2., theme::accent()),
                    egui::StrokeKind::Inside,
                );
            }
            if let Some(source) = row.dnd_release_payload::<Drag>() {
                move_to = Some((source.0, i));
            }
        }
        if let Some(i) = remove {
            self.previous = Some(self.flow.clone());
            self.flow.steps.remove(i);
            self.selected = self
                .selected
                .saturating_sub(usize::from(i < self.selected))
                .min(self.flow.steps.len().saturating_sub(1));
            self.epoch += 1;
        } else if let Some((from, to)) = move_to {
            self.reorder(from, to);
        }
        if count > 1 {
            ui.weak("Drag a step number or use the arrows to reorder.");
        }
    }

    fn detail(&mut self, ui: &mut egui::Ui) {
        let id = ui.id().with((self.epoch, self.selected));
        let Some(step) = self.flow.steps.get_mut(self.selected) else {
            ui.weak("Select a step to adjust its settings.");
            return;
        };
        ui::caption(
            ui,
            &format!("Step {}  /  {}", self.selected + 1, step.label()),
        );
        ui.add_space(4.);
        inspect(ui, step, id, &mut self.code_id);
        if !matches!(step, Step::Script { .. }) {
            ui.separator();
            ui::caption(ui, "Rhai");
            ui.monospace(step.source());
            if ui.button("Convert step to script").clicked() {
                let code = step.source();
                self.previous = Some(self.flow.clone());
                self.flow.steps[self.selected] = Step::Script { code };
                self.epoch += 1;
            }
        }
    }

    pub(super) fn editor(&mut self, ui: &mut egui::Ui) {
        let width = ui.available_width();
        self.code_id = None;
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.flow.name)
                    .char_limit(80)
                    .hint_text("Workflow name")
                    .desired_width((width - 475.).max(132.)),
            );
            if ui
                .add(ActionButton::new(Icon::ToolSearch, "Function Browser"))
                .clicked()
            {
                self.browser = Some(Default::default());
            }
            ui.allocate_ui_with_layout(
                vec2(280., 32.),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    if let Some(i) =
                        ui::segmented(ui, &["Visual", "Split", "Script"], self.view as usize)
                    {
                        self.view = [View::Visual, View::Split, View::Script][i];
                    }
                },
            );
        });
        ui.add_space(6.);
        match self.view {
            View::Visual => {
                panel().show(ui, |ui| self.list(ui, true));
            }
            View::Split if width >= 700. => {
                ui.columns(2, |columns| {
                    panel().show(&mut columns[0], |ui| self.list(ui, false));
                    panel().show(&mut columns[1], |ui| {
                        ui.set_width(ui.available_width());
                        self.detail(ui)
                    });
                });
            }
            View::Split => {
                panel().show(ui, |ui| self.list(ui, false));
                panel().show(ui, |ui| self.detail(ui));
            }
            View::Script => {
                panel().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui::caption(ui, "Rhai · complete workflow");
                    if let [Step::Script { code }] = self.flow.steps.as_mut_slice() {
                        let id = ui.id().with(("script", self.epoch));
                        self.code_id = Some(id);
                        code::editor(ui, id, code);
                    } else {
                        let source = self.flow.source();
                        let label = if source.is_empty() {
                            "Write a script"
                        } else {
                            "Edit as one script"
                        };
                        if ui
                            .button(label)
                            .on_hover_text(
                                "Combine all steps. Use Restore previous workflow to undo.",
                            )
                            .clicked()
                        {
                            self.previous = Some(self.flow.clone());
                            self.flow.steps = vec![Step::Script { code: source }];
                            self.selected = 0;
                            self.epoch += 1;
                        } else if !source.is_empty() {
                            egui::ScrollArea::both().max_height(300.).show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(RichText::new(source).monospace()).extend(),
                                );
                            });
                        }
                    }
                });
            }
        }
    }
}
