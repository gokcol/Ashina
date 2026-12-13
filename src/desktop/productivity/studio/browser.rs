//! Function discovery is driven by the same declarations as the Rhai bindings.
use super::*;
use mypdf_milestone0::automation::{FUNCTIONS, Function};

#[derive(Default)]
pub(super) struct Browser {
    query: String,
    group: Option<&'static str>,
    selected: usize,
    focused: bool,
}

fn group_icon(group: &str) -> Icon {
    match group {
        "Inspect" => Icon::Search,
        "Pages" => Icon::Document,
        "Text & OCR" => Icon::Text,
        "Review" => Icon::Note,
        "Forms" => Icon::Form,
        "Images" => Icon::FieldImage,
        "Privacy" => Icon::Shield,
        "Navigation" => Icon::Sidebar,
        "Headers & marks" => Icon::HeaderFooter,
        "Compare" => Icon::Split,
        _ => Icon::Info,
    }
}

impl Browser {
    fn results(&self) -> Vec<usize> {
        let q = self.query.to_lowercase();
        let q = q.trim().trim_start_matches("doc.").trim_end_matches("()");
        let mut rows: Vec<_> = FUNCTIONS
            .iter()
            .enumerate()
            .filter_map(|(i, f)| {
                if self.group.is_some_and(|group| group != f.group) {
                    return None;
                }
                let mut words = q.split_whitespace();
                let found = words.all(|s| {
                    f.name.contains(s)
                        || f.group.to_lowercase().contains(s)
                        || f.description.to_lowercase().contains(s)
                });
                found.then_some(i)
            })
            .collect();
        if !q.trim().is_empty() {
            rows.sort_by_key(|&i| {
                (
                    !FUNCTIONS[i].name.starts_with(q.trim()),
                    !FUNCTIONS[i].name.contains(q.trim()),
                )
            });
        }
        rows
    }

    fn list(&mut self, ui: &mut egui::Ui, rows: &[usize], height: f32) -> bool {
        let mut insert = false;
        panel().show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::vertical()
                .id_salt(("functions", self.group, &self.query))
                .auto_shrink([false, false])
                .max_height(height)
                .show(ui, |ui| {
                    if rows.is_empty() {
                        ui.weak("No matches. Try a different category or search term.");
                    }
                    for &i in rows {
                        let f = &FUNCTIONS[i];
                        let active = i == self.selected;
                        let (rect, response) = ui.allocate_exact_size(
                            vec2(ui.available_width(), 34.),
                            egui::Sense::click(),
                        );
                        response.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::WidgetType::Button,
                                ui.is_enabled(),
                                active,
                                f.name,
                            )
                        });
                        if ui.is_rect_visible(rect) {
                            let painter = ui.painter();
                            if active || response.hovered() {
                                painter.rect_filled(
                                    rect,
                                    8,
                                    if active {
                                        theme::accent_soft()
                                    } else {
                                        theme::hover()
                                    },
                                );
                            }
                            if response.has_focus() {
                                painter.rect_stroke(
                                    rect,
                                    8,
                                    Stroke::new(1., theme::accent()),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            let pos = rect.left_center();
                            let ink = if active {
                                theme::accent()
                            } else {
                                theme::ink()
                            };
                            painter.text(
                                pos + vec2(9., 0.),
                                egui::Align2::LEFT_CENTER,
                                format!(
                                    "{}({})",
                                    f.name,
                                    if f.parameters.is_empty() { "" } else { "…" }
                                ),
                                egui::FontId::monospace(12.5),
                                ink,
                            );
                            if rect.width() > 314. {
                                painter.text(
                                    rect.right_center() - vec2(9., 0.),
                                    egui::Align2::RIGHT_CENTER,
                                    f.group,
                                    egui::FontId::proportional(11.5),
                                    theme::muted(),
                                );
                            }
                        }
                        if response.clicked() {
                            self.selected = i;
                        }
                        if response.double_clicked() {
                            self.selected = i;
                            insert = true;
                        }
                    }
                });
        });
        insert
    }

    fn detail(ui: &mut egui::Ui, f: &Function) {
        panel().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(32., 32.), egui::Sense::hover());
                ui::badge(
                    ui.painter(),
                    rect,
                    group_icon(f.group),
                    ui::Fill::Brand,
                    Color32::WHITE,
                );
                ui::title(ui, f.group, 17.);
            });
            ui.add_space(6.);
            ui.add(
                egui::Label::new(
                    RichText::new(f.signature())
                        .monospace()
                        .strong()
                        .color(theme::accent()),
                )
                .wrap(),
            );
            ui.label(f.description);
            ui.add_space(6.);
            ui::caption(ui, "Example");
            egui::Frame::new()
                .fill(theme::surface())
                .inner_margin(10.)
                .corner_radius(8)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(egui::Label::new(RichText::new(f.statement()).monospace()).wrap());
                });
            if f.parameters.iter().any(|(k, _)| *k == "x") {
                ui.weak("Coordinates start at the top left. 72 points = 1 inch.");
            }
            if f.parameters
                .iter()
                .any(|(k, _)| matches!(*k, "page" | "pages" | "index" | "before" | "order"))
            {
                ui.weak("Pages and item numbers start at 1.");
            }
        });
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        editor: bool,
        can_insert: bool,
    ) -> Option<Option<Function>> {
        let mut close = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        ui.horizontal(|ui| {
            ui::title(ui, "Function Browser", 20.);
            ui.weak(format!("{} functions", FUNCTIONS.len()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close |= ui
                    .add(ActionButton::new(Icon::Close, "Close function browser").compact())
                    .clicked();
            });
        });
        ui.separator();
        let mut enter = false;
        ui.horizontal_wrapped(|ui| {
            let search = ui.add(
                egui::TextEdit::singleline(&mut self.query)
                    .hint_text("Search by function or task…")
                    .desired_width((ui.available_width() - 202.).max(155.)),
            );
            if !self.focused {
                search.request_focus();
                self.focused = true;
            }
            enter = search.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            egui::ComboBox::from_id_salt("category")
                .width(168.)
                .selected_text(self.group.unwrap_or("All categories"))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.group, None, "All categories");
                    let mut last = None;
                    for f in FUNCTIONS {
                        if last != Some(f.group) {
                            last = Some(f.group);
                            ui.selectable_value(&mut self.group, last, f.group);
                        }
                    }
                });
        });
        let rows = self.results();
        if !rows.contains(&self.selected) {
            self.selected = rows.first().copied().unwrap_or_default();
        }
        let height = (ui.ctx().content_rect().height() - 240.).clamp(116., 380.);
        let mut insert = false;
        egui::ScrollArea::vertical()
            .id_salt("browser_main")
            .max_height(height + 32.)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                if ui.available_width() >= 600. {
                    ui.columns(2, |cols| {
                        insert = self.list(&mut cols[0], &rows, height);
                        if !rows.is_empty() {
                            Self::detail(&mut cols[1], &FUNCTIONS[self.selected]);
                        }
                    });
                } else {
                    insert = self.list(ui, &rows, 130.);
                    if !rows.is_empty() {
                        Self::detail(ui, &FUNCTIONS[self.selected]);
                    }
                }
            });
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if let Some(f) = FUNCTIONS.get(self.selected).filter(|_| !rows.is_empty()) {
                insert |= ui
                    .add_enabled(
                        can_insert,
                        ActionButton::new(
                            Icon::Plus,
                            if editor {
                                "Insert at cursor"
                            } else {
                                "Add as step"
                            },
                        )
                        .primary(),
                    )
                    .clicked();
                if ui
                    .add(ActionButton::new(Icon::Copy, "Copy example"))
                    .clicked()
                {
                    ui.ctx().copy_text(f.statement());
                }
                if !can_insert {
                    ui.weak("Remove a step or select a script to insert code.");
                }
            }
            close |= ui.button("Back to editor").clicked();
        });
        if close {
            Some(None)
        } else if (enter || insert) && can_insert && !rows.is_empty() {
            Some(Some(FUNCTIONS[self.selected]))
        } else {
            None
        }
    }
}

impl Studio {
    pub(super) fn browser_window(&mut self, ui: &mut egui::Ui) {
        let editing = self.code_id.is_some();
        let Some(action) = self.browser.as_mut().unwrap().show(
            ui,
            editing,
            editing || self.flow.steps.len() < MAX_STEPS,
        ) else {
            return;
        };
        self.browser = None;
        if let Some(func) = action {
            if let (Some(id), Some(Step::Script { code: text })) =
                (self.code_id, self.flow.steps.get_mut(self.selected))
            {
                code::insert_function(ui.ctx(), id, text, func);
            } else {
                self.previous = Some(self.flow.clone());
                self.selected = self.flow.steps.len();
                self.flow.steps.push(Step::Script {
                    code: func.statement(),
                });
                self.view = View::Split;
                self.epoch += 1;
            }
        }
        if let Some(id) = self.code_id {
            ui.ctx().memory_mut(|m| m.request_focus(id));
        }
        ui.ctx().request_repaint();
    }
}
