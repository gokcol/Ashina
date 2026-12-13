//! Script catalog browser. Selecting an entry shows its summary and actions. Source stays in the editor.
//! Running always goes through the same snapshot and preview as the editor.
use super::*;
use catalog::{Catalog, Entry};

#[derive(Default)]
pub(super) struct Library {
    pub catalog: Catalog,
    pub error: Option<String>,
    query: String,
    filter: usize,
    selected: Option<u64>,
    prompt: Option<Prompt>,
}

enum Prompt {
    Rename(String),
    Delete,
    Restore,
}

pub(super) enum Action {
    Edit(u64),
    Run(u64),
    New,
    Message(String),
}

fn row(ui: &mut egui::Ui, item: &Entry, selected: bool) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), 44.), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::Button,
            ui.is_enabled(),
            selected,
            &item.flow.name,
        )
    });
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let fill = if selected {
            theme::accent_soft()
        } else if response.hovered() {
            theme::hover()
        } else {
            theme::paper()
        };
        painter.rect_filled(rect, 9., fill);
        if response.has_focus() {
            painter.rect_stroke(
                rect,
                9.,
                Stroke::new(1., theme::accent()),
                egui::StrokeKind::Inside,
            );
        }
        let symbol = Rect::from_center_size(rect.left_center() + vec2(23., 0.), vec2(32., 32.));
        let tint = if !item.enabled {
            theme::muted()
        } else if item.built_in() {
            theme::accent()
        } else {
            theme::success()
        };
        painter.rect_filled(symbol, 9., tint.gamma_multiply(0.12));
        ui::draw_icon(
            painter,
            symbol.shrink(7.),
            command::icon(item.symbol()),
            tint,
        );
        let origin = rect.left_top() + vec2(49., 5.);
        let mut title = egui::text::LayoutJob::simple_singleline(
            item.flow.name.clone(),
            ui::strong(ui, 13.),
            if item.enabled {
                theme::ink()
            } else {
                theme::muted()
            },
        );
        title.wrap = egui::text::TextWrapping::truncate_at_width((rect.width() - 64.).max(1.));
        let galley = ui.fonts_mut(|f| f.layout_job(title));
        painter.galley(origin, galley, theme::ink());
        let kind = if item.favorite {
            "★ Favorite"
        } else if item.built_in() {
            "Built-in"
        } else {
            "My script"
        };
        let count = item.flow.steps.len();
        let detail = if !item.enabled {
            "Disabled".into()
        } else if count > 1 {
            format!("{count} steps")
        } else {
            "1 step".into()
        };
        painter.text(
            origin + vec2(0., 19.),
            egui::Align2::LEFT_TOP,
            format!("{kind}  ·  {detail}"),
            egui::FontId::proportional(11.5),
            theme::muted(),
        );
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(&item.flow.name)
}

impl Library {
    pub fn open(path: PathBuf) -> Self {
        match Catalog::load(path) {
            Ok(catalog) => Self {
                catalog,
                ..Default::default()
            },
            Err(e) => Self {
                error: Some(format!(
                    "Could not open the script library. The saved file is unchanged. {e:#}"
                )),
                ..Default::default()
            },
        }
    }

    pub fn focus(&mut self, id: Option<u64>) {
        self.selected = id;
        self.filter = 0;
        self.query.clear();
        self.prompt = None;
    }

    fn list(&mut self, ui: &mut egui::Ui, height: f32) {
        ui.set_width(ui.available_width());
        ui.add(
            egui::TextEdit::singleline(&mut self.query)
                .hint_text("Search scripts…")
                .desired_width(f32::INFINITY)
                .margin(egui::Margin::symmetric(9, 6)),
        );
        if let Some(filter) = ui::segmented(ui, &["All", "Enabled", "Disabled"], self.filter) {
            self.filter = filter;
        }
        let needle = self.query.trim().to_lowercase();
        let items: Vec<_> = self
            .catalog
            .entries()
            .iter()
            .filter(|e| match self.filter {
                1 => e.enabled,
                2 => !e.enabled,
                _ => true,
            })
            .filter(|e| {
                needle.is_empty()
                    || e.flow.name.to_lowercase().contains(&needle)
                    || e.flow
                        .steps
                        .iter()
                        .any(|s| s.label().to_lowercase().contains(&needle))
            })
            .collect();
        let before = self.selected;
        if !items.iter().any(|e| Some(e.id) == self.selected) {
            self.selected = items.first().map(|e| e.id);
        }
        ui.spacing_mut().item_spacing.y = 3.;
        egui::ScrollArea::vertical()
            .id_salt(("scripts", self.filter))
            .max_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if items.is_empty() {
                    ui.weak("No matching scripts.");
                }
                for item in items {
                    if ui
                        .push_id(item.id, |ui| row(ui, item, self.selected == Some(item.id)))
                        .inner
                        .clicked()
                    {
                        self.selected = Some(item.id);
                    }
                }
            });
        if self.selected != before {
            self.prompt = None;
        }
    }

    fn prompt(&mut self, ui: &mut egui::Ui, id: u64) -> anyhow::Result<Option<Action>> {
        let Some(prompt) = self.prompt.as_mut() else {
            return Ok(None);
        };
        let (label, icon) = match prompt {
            Prompt::Rename(name) => {
                ui.label("Script name");
                ui.add(
                    egui::TextEdit::singleline(name)
                        .char_limit(80)
                        .desired_width(f32::INFINITY),
                );
                ("Save name", Icon::Check)
            }
            Prompt::Delete => {
                ui.label("Delete this script from your library? Your PDFs and exported files will stay on disk.");
                ("Delete script", Icon::Trash)
            }
            Prompt::Restore => {
                ui.label("Replace your edits with the original built-in script? Its enabled setting will stay the same.");
                ("Restore original", Icon::Reload)
            }
        };
        let mut cancel = false;
        let confirm = ui
            .horizontal_wrapped(|ui| {
                cancel = ui.button("Cancel").clicked();
                ui.add(ActionButton::new(icon, label).primary()).clicked()
            })
            .inner;
        if confirm {
            let message = match prompt {
                Prompt::Rename(name) => {
                    self.catalog.rename(id, name)?;
                    self.focus(Some(id));
                    "Script renamed."
                }
                Prompt::Delete => {
                    self.catalog.remove(id)?;
                    self.selected = None;
                    "Script deleted."
                }
                Prompt::Restore => {
                    self.catalog.restore(id)?;
                    self.focus(Some(id));
                    "Original script restored."
                }
            };
            self.prompt = None;
            return Ok(Some(Action::Message(message.into())));
        }
        if cancel {
            self.prompt = None;
        }
        Ok(None)
    }

    fn details(&mut self, ui: &mut egui::Ui, height: f32) -> anyhow::Result<Option<Action>> {
        ui.set_width(ui.available_width());
        let Some(item) = self.selected.and_then(|id| self.catalog.get(id)) else {
            ui.weak("Choose a script or create a new one.");
            return Ok(None);
        };
        let id = item.id;
        let mut enabled = item.enabled;
        let mut favorite = false;
        ui.horizontal(|ui| {
            ui::caption(
                ui,
                if item.built_in() {
                    "Built-in script"
                } else {
                    "My script"
                },
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                favorite = ui
                    .add_enabled(
                        self.prompt.is_none(),
                        ActionButton::new(Icon::Star, "Favorite")
                            .compact()
                            .selected(item.favorite),
                    )
                    .on_hover_text("Show first in Tools → Automations")
                    .clicked();
                ui.add_enabled(
                    self.prompt.is_none(),
                    egui::Checkbox::new(&mut enabled, "Enable script"),
                )
                .on_hover_text("Disabled scripts can still be edited, but cannot run.");
            });
        });
        ui.add(
            egui::Label::new(
                RichText::new(&item.flow.name)
                    .size(19.)
                    .family(ui::semibold()),
            )
            .truncate(),
        )
        .on_hover_text(&item.flow.name);
        if favorite {
            self.catalog.favorite(id)?;
            return Ok(None);
        }
        if enabled != item.enabled {
            self.catalog.toggle(id)?;
            return Ok(Some(Action::Message(
                if enabled {
                    "Script enabled."
                } else {
                    "Script disabled."
                }
                .into(),
            )));
        }
        if self.prompt.is_some() {
            return self.prompt(ui, id);
        }
        ui.add(egui::Label::new(RichText::new(item.summary()).color(theme::muted())).wrap());
        let mut duplicate = false;
        let mut export = None;
        ui.horizontal_wrapped(|ui| {
            if ui.add(ActionButton::new(Icon::Text, "Rename")).clicked() {
                self.prompt = Some(Prompt::Rename(item.flow.name.clone()));
            }
            duplicate = ui.add(ActionButton::new(Icon::Copy, "Duplicate")).clicked();
            export = export_menu(ui, true);
            if item.built_in() {
                if ui
                    .add(ActionButton::new(Icon::Reload, "Restore built-in script").compact())
                    .clicked()
                {
                    self.prompt = Some(Prompt::Restore);
                }
            } else if ui
                .add(ActionButton::new(Icon::Trash, "Delete").compact())
                .clicked()
            {
                self.prompt = Some(Prompt::Delete);
            }
        });
        if duplicate {
            let copy = self.catalog.duplicate(id)?;
            self.focus(Some(copy));
            return Ok(Some(Action::Message("Copy added to your library.".into())));
        }
        if let Some(kind) = export
            && export_file(&item.flow, kind)?
        {
            return Ok(Some(Action::Message("Script exported.".into())));
        }
        ui.separator();
        if !enabled {
            ui.weak("Choose Edit script to review the source before enabling.");
        }
        if item.flow.steps.len() > 1 {
            ui::caption(ui, "Actions");
            egui::ScrollArea::vertical()
                .id_salt(("summary", id))
                .max_height((height - 140.).max(64.))
                .show(ui, |ui| {
                    for step in &item.flow.steps {
                        ui.horizontal(|ui| {
                            let (rect, _) =
                                ui.allocate_exact_size(vec2(17., 17.), egui::Sense::hover());
                            ui::draw_icon(ui.painter(), rect, editor::icon(step), theme::accent());
                            ui.label(super::catalog::step_name(step));
                        });
                    }
                });
        }
        Ok(None)
    }

    pub fn body(&mut self, ui: &mut egui::Ui) -> anyhow::Result<Option<Action>> {
        if let Some(error) = &self.error {
            ui.colored_label(theme::danger(), error);
            return Ok(None);
        }
        let height = (ui.ctx().content_rect().height() - 346.).clamp(168., 378.);
        let width = ui.available_width();
        if width < 580. {
            panel().show(ui, |ui| self.list(ui, 130.));
            return panel().show(ui, |ui| self.details(ui, height)).inner;
        }
        ui.horizontal_top(|ui| {
            let w = (width * 0.395).max(252.);
            ui.allocate_ui_with_layout(
                vec2(w, height + 100.),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(w);
                    panel().show(ui, |ui| self.list(ui, height));
                },
            );
            let remaining = ui.available_width();
            ui.allocate_ui_with_layout(
                vec2(remaining, height + 100.),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(remaining);
                    panel()
                        .show(ui, |ui| {
                            ui.set_min_height(height + 72.);
                            self.details(ui, height)
                        })
                        .inner
                },
            )
            .inner
        })
        .inner
    }

    pub fn buttons(&self, ui: &mut egui::Ui, has_pdf: bool) -> Option<Action> {
        if self.prompt.is_some() || self.error.is_some() {
            return None;
        }
        let item = self.selected.and_then(|id| self.catalog.get(id))?;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add(ActionButton::new(Icon::Pen, "Edit script"))
                .clicked()
            {
                return Some(Action::Edit(item.id));
            }
            if ui
                .add_enabled(
                    item.enabled && has_pdf,
                    ActionButton::new(Icon::Sparkle, "Run preview").primary(),
                )
                .clicked()
            {
                return Some(Action::Run(item.id));
            }
            ui.weak(if !item.enabled {
                "Disabled"
            } else if has_pdf {
                "Preview on a copy before saving."
            } else {
                "Choose PDFs above to run this script."
            });
            None
        })
        .inner
    }

    pub fn toolbar(&mut self, ui: &mut egui::Ui) -> anyhow::Result<Option<Action>> {
        ui.horizontal_wrapped(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(32., 32.), egui::Sense::hover());
            ui::badge(
                ui.painter(),
                rect,
                Icon::Sparkle,
                ui::Fill::Brand,
                Color32::WHITE,
            );
            ui::title(ui, "Script Library", 20.);
            ui.separator();
            if ui
                .add(ActionButton::new(Icon::Plus, "New script"))
                .clicked()
            {
                return Ok(Some(Action::New));
            }
            if ui
                .add_enabled(
                    self.error.is_none(),
                    ActionButton::new(Icon::Import, "Import…"),
                )
                .clicked()
                && let Some(mut flow) = pick_file()?
            {
                flow.name = self.catalog.unique_name(&flow.name);
                let id = self.catalog.save(None, flow, false)?;
                self.focus(Some(id));
                return Ok(Some(Action::Message(
                    "Imported as disabled. Review the code before enabling it.".into(),
                )));
            }
            Ok(None)
        })
        .inner
    }
}
