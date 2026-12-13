//! Run from the named menu or use the four Quick Batch controls. The editor
//! is opt-in. Both paths use the same preview, validation and batch writer.
use super::*;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(in super::super) enum Screen {
    #[default]
    Editor,
    Library,
    Batch,
    Run,
    Recorded,
}

pub(in super::super) fn recipe(options: &BatchOptions) -> Flow {
    let mut steps = vec![];
    if options.ocr {
        steps.push(Step::Ocr);
    }
    if options.numbers {
        steps.push(Step::PageNumbers);
    }
    if !options.watermark.trim().is_empty() {
        steps.push(Step::Watermark {
            text: options.watermark.clone(),
            percent: (options.opacity * 100.).round() as u8,
        });
    }
    if let Some(i) = options.compression
        && let Some(q) = Quality::ALL.get(i)
    {
        steps.push(Step::Compress { quality: *q });
    }
    Flow {
        version: 1,
        name: "Quick Batch".into(),
        steps,
    }
}

impl State {
    pub(super) fn batch_controls(&mut self, ui: &mut egui::Ui) {
        let recipe = &mut self.prefs.recipe;
        let before = recipe.clone();
        panel().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.add_enabled(
                    mypdf_milestone0::ocr::available(),
                    egui::Checkbox::new(&mut recipe.ocr, "Recognize text"),
                )
                .on_hover_text("Offline OCR for pages without searchable text");
                ui.separator();
                ui.checkbox(&mut recipe.numbers, "Number pages")
                    .on_hover_text("Page and total at the bottom center");
            });
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.label("Watermark");
                ui.add(
                    egui::TextEdit::singleline(&mut recipe.watermark)
                        .hint_text("Optional text")
                        .char_limit(128),
                );
                if !recipe.watermark.is_empty() {
                    ui.add(
                        egui::Slider::new(&mut recipe.opacity, 0.05..=1.)
                            .fixed_decimals(2)
                            .text("Opacity"),
                    );
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Compression");
                egui::ComboBox::from_id_salt("compression_level")
                    .selected_text(
                        recipe
                            .compression
                            .and_then(|i| Quality::ALL.get(i))
                            .map_or("Off", |q| q.level().label()),
                    )
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut recipe.compression, None, "Off");
                        for (i, q) in Quality::ALL.iter().enumerate() {
                            ui.selectable_value(
                                &mut recipe.compression,
                                Some(i),
                                q.level().label(),
                            );
                        }
                    });
            });
        });
        if before != *recipe {
            self.studio.flow = self.studio.batch_flow(recipe);
            self.clear_result();
            self.save();
        }
    }

    pub(super) fn simple_header(&mut self, ui: &mut egui::Ui) {
        let studio = &mut self.studio;
        let recording = studio.screen == Screen::Recorded;
        let batch = studio.screen == Screen::Batch;
        let item = studio.linked.and_then(|id| studio.library.catalog.get(id));
        let icon = item.map_or(if batch { Icon::Group } else { Icon::Sparkle }, |e| {
            command::icon(e.symbol())
        });
        ui.horizontal_wrapped(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(32., 32.), egui::Sense::hover());
            ui::badge(ui.painter(), rect, icon, ui::Fill::Brand, Color32::WHITE);
            let title = if batch {
                "Quick Batch"
            } else {
                &studio.flow.name
            };
            if recording {
                ui.add(
                    egui::TextEdit::singleline(&mut studio.flow.name)
                        .char_limit(80)
                        .desired_width(210.)
                        .hint_text("Workflow name"),
                );
            } else {
                ui.add(egui::Label::new(RichText::new(title).strong().size(18.)).truncate())
                    .on_hover_text(title);
            }
        });
    }

    pub(super) fn simple_body(&mut self, ui: &mut egui::Ui) {
        let studio = &self.studio;
        match studio.screen {
            Screen::Batch => self.batch_controls(ui),
            Screen::Recorded => {
                panel().show(ui, |ui| {
                    ui::caption(ui, "Recorded actions");
                    for (i, s) in studio.flow.steps.iter().enumerate() {
                        ui.label(format!("{}. {}", i + 1, super::catalog::step_name(s)));
                    }
                });
            }
            _ => {
                if let Some(e) = studio.linked.and_then(|id| studio.library.catalog.get(id)) {
                    ui.add(egui::Label::new(e.summary()).wrap());
                }
            }
        }
    }
    pub(super) fn simple_footer(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let has_pdf = self.source.is_some() || !self.studio.files.is_empty();
        let ready = !self.studio.flow.steps.is_empty();
        let recorded = self.studio.screen == Screen::Recorded;
        let batch = self.studio.screen == Screen::Batch;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    ready,
                    ActionButton::new(
                        Icon::Pen,
                        if batch {
                            "Edit as workflow"
                        } else {
                            "Edit script"
                        },
                    ),
                )
                .clicked()
            {
                self.studio.screen = Screen::Editor;
                self.clear_result();
                return;
            }
            if recorded
                && ui
                    .add_enabled(
                        self.studio.dirty(),
                        ActionButton::new(Icon::Save, "Save to library"),
                    )
                    .clicked()
            {
                self.message = match self.studio.save() {
                    Ok(()) => "Saved to Script Library.".into(),
                    Err(e) => format!("{e:#}"),
                }
            }
            if ui
                .add_enabled(
                    ready && has_pdf && self.studio.enabled(),
                    ActionButton::new(Icon::Sparkle, "Run preview").primary(),
                )
                .clicked()
            {
                self.automation_preview(ctx, false);
            }
            ui.weak(if !ready {
                "Choose at least one action."
            } else {
                "Your original stays unchanged."
            });
        });
    }
}

impl Studio {
    fn batch_flow(&self, options: &BatchOptions) -> Flow {
        let mut flow = recipe(options);
        flow.name = self.library.catalog.unique_name(&flow.name);
        flow
    }
    pub(in super::super) fn quick_batch(&mut self, options: &BatchOptions) {
        self.begin(self.batch_flow(options), None);
        self.screen = Screen::Batch;
    }
    pub(super) fn prepare_run(&mut self, id: u64) {
        self.select(id);
        self.screen = Screen::Run;
        self.resources.requested = resources::Requested::for_flow(&self.flow);
    }

    pub(super) fn resources_visible(&self) -> bool {
        self.screen == Screen::Editor
            || (self.screen == Screen::Run && self.resources.requested.any())
    }
}
