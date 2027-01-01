//! Workflow editor. Only explicit preview/run actions can start the interpreter.
use super::*;
use mypdf_milestone0::automation::{Flow, MAX_FILE, MAX_SOURCE, MAX_STEPS, Quality, Step};
use mypdf_milestone0::convert::read_bounded;
use std::path::Path;

mod browser;
mod catalog;
mod code;
mod completion;
mod editor;
mod interactive;
mod library;
pub(super) mod quick;
#[cfg(test)]
mod workflow_tests;
use quick::Screen;
pub(in crate::desktop) mod recorder;
pub(super) mod resources;

#[derive(Default, Clone, Copy, PartialEq)]
enum View {
    Visual,
    #[default]
    Split,
    Script,
}

#[derive(Default)]
pub(super) struct Studio {
    flow: Flow,
    resources: resources::Resources,
    browser: Option<browser::Browser>,
    code_id: Option<egui::Id>,
    library: library::Library,
    inspector: interactive::Inspector,
    linked: Option<u64>,
    screen: Screen,
    run_after_snapshot: bool,
    pending: Option<Destination>,
    selected: usize,
    view: View,
    previous: Option<Flow>,
    pub(super) current: String,
    files: Vec<PathBuf>,
    index: usize,
    showing_result: bool,
    partial: bool,
    batch_log: bool,
    epoch: u64,
}

fn panel() -> egui::Frame {
    egui::Frame::new()
        .fill(theme::paper())
        .stroke(Stroke::new(1., theme::line()))
        .inner_margin(12.)
        .corner_radius(12)
}

fn load_flow(path: &Path) -> anyhow::Result<Flow> {
    let bytes = read_bounded(path, MAX_FILE)?;
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("rhai"))
    {
        let flow = Flow {
            version: 1,
            name: path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .chars()
                .take(80)
                .collect(),
            steps: vec![Step::Script {
                code: String::from_utf8(bytes)?,
            }],
        };
        flow.validate()?;
        Ok(flow)
    } else {
        Flow::decode(&bytes)
    }
}

impl Studio {
    pub(super) fn loaded() -> Self {
        Self {
            library: library::Library::open(root()),
            ..Default::default()
        }
    }
    pub(super) fn reset_input(&mut self) {
        self.resources = Default::default();
        self.inspector = Default::default();
        self.browser = None;
        self.code_id = None;
        self.current.clear();
        self.run_after_snapshot = false;
        self.files.clear();
        self.index = 0;
        self.showing_result = false;
        self.partial = false;
        self.batch_log = false;
    }

    fn replace(&mut self, flow: Flow) {
        self.previous = Some(std::mem::replace(&mut self.flow, flow));
        self.selected = 0;
        self.view = View::Split;
        self.epoch += 1;
    }

    pub(super) fn start(&mut self, browsing: bool) {
        self.reset_input();
        self.library = library::Library::open(root());
        self.pending = None;
        if self.library.error.is_some() {
            self.new_script();
        } else if let Some(id) = self
            .library
            .catalog
            .entries()
            .iter()
            .find(|e| e.enabled)
            .map(|e| e.id)
        {
            self.select(id);
            self.library.focus(Some(id));
        } else {
            self.new_script();
        }
        self.screen = if browsing {
            Screen::Library
        } else {
            Screen::Editor
        };
    }

    fn begin(&mut self, flow: Flow, id: Option<u64>) {
        self.resources = Default::default();
        self.inspector = Default::default();
        self.replace(flow);
        self.previous = None;
        self.linked = id;
        self.screen = Screen::Editor;
    }

    fn new_script(&mut self) {
        let flow = Flow {
            version: 1,
            name: self.library.catalog.unique_name("Untitled"),
            steps: vec![],
        };
        self.begin(flow, None);
    }

    fn select(&mut self, id: u64) {
        if let Some(item) = self.library.catalog.get(id) {
            self.begin(item.flow.clone(), Some(id));
        }
    }

    fn enabled(&self) -> bool {
        self.linked.is_none_or(|id| {
            self.library
                .catalog
                .get(id)
                .is_some_and(|entry| entry.enabled)
        })
    }

    fn dirty(&self) -> bool {
        matches!(self.screen, Screen::Editor | Screen::Recorded)
            && self
                .linked
                .and_then(|id| self.library.catalog.get(id))
                .map_or_else(
                    || {
                        self.flow
                            .steps
                            .iter()
                            .any(|s| !matches!(s, Step::Script {code} if code.trim().is_empty()))
                    },
                    |e| e.flow != self.flow,
                )
    }

    fn save(&mut self) -> anyhow::Result<()> {
        let id = self
            .library
            .catalog
            .save(self.linked, self.flow.clone(), self.enabled())?;
        self.flow.name = self.flow.name.trim().into();
        self.linked = Some(id);
        self.library.focus(Some(id));
        Ok(())
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) -> anyhow::Result<Option<String>> {
        ui.horizontal_wrapped(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(32., 32.), egui::Sense::hover());
            ui::badge(
                ui.painter(),
                rect,
                Icon::Sparkle,
                ui::Fill::Brand,
                Color32::WHITE,
            );
            ui::title(ui, "Script Editor", 20.);
            ui.separator();
            if ui
                .add(ActionButton::new(Icon::Library, "Library"))
                .clicked()
            {
                self.pending = Some(Destination::Library);
            }
            ui.menu_button("Scripts", |ui| {
                if ui.button("Empty workflow").clicked() {
                    self.pending = Some(Destination::Empty);
                    ui.close();
                }
                ui.separator();
                ui::caption(ui, "Enabled scripts");
                egui::ScrollArea::vertical()
                    .max_height(280.)
                    .show(ui, |ui| {
                        ui.set_max_width(270.);
                        for item in self.library.catalog.entries().iter().filter(|e| e.enabled) {
                            if ui.button(&item.flow.name).clicked() {
                                self.pending = Some(Destination::Edit(item.id));
                                ui.close();
                            }
                        }
                    });
            });
            if ui
                .add(
                    ActionButton::new(Icon::Open, "Open…")
                        .compact()
                        .tooltip("Open a workflow or Rhai file for editing"),
                )
                .clicked()
                && let Some(flow) = pick_file()?
            {
                self.pending = Some(Destination::Import(flow));
            }
            let label = if self.linked.is_some() {
                "Save changes"
            } else {
                "Save to library"
            };
            let mut message = None;
            if ui
                .add_enabled(
                    self.dirty() && self.library.error.is_none(),
                    ActionButton::new(Icon::Save, label),
                )
                .clicked()
            {
                self.save()?;
                message = Some("Saved to Script Library.".into());
            }
            if let Some(kind) = export_menu(ui, false)
                && export_file(&self.flow, kind)?
            {
                message = Some("Script exported.".into());
            }
            let restore = ActionButton::new(Icon::Undo, "Restore previous workflow").compact();
            if ui.add_enabled(self.previous.is_some(), restore).clicked()
                && let Some(flow) = self.previous.take()
            {
                self.replace(flow);
            }
            Ok(message)
        })
        .inner
    }
}

enum Destination {
    Library,
    Edit(u64),
    Import(Flow),
    New,
    Empty,
    Close,
    OpenResult,
}

fn pick_file() -> anyhow::Result<Option<Flow>> {
    rfd::FileDialog::new()
        .add_filter("Workflow or script", &["ashflow", "rhai"])
        .pick_file()
        .as_deref()
        .map(load_flow)
        .transpose()
}

#[derive(Clone, Copy)]
enum ExportKind {
    Workflow,
    Rhai,
}

fn export_menu(ui: &mut egui::Ui, compact: bool) -> Option<ExportKind> {
    let button = ActionButton::new(Icon::Export, "Export script");
    let response = ui.add(if compact {
        button.compact()
    } else {
        button.dropdown()
    });
    let mut kind = None;
    egui::Popup::from_toggle_button_response(&response).show(|ui| {
        ui.set_min_width(208.);
        if ui
            .button("Ashina workflow (.ashflow)")
            .on_hover_text("Keep editable steps and Rhai code")
            .clicked()
        {
            kind = Some(ExportKind::Workflow);
        }
        if ui
            .button("Rhai source (.rhai)")
            .on_hover_text("Combine all steps into one text file")
            .clicked()
        {
            kind = Some(ExportKind::Rhai);
        }
    });
    kind
}

fn export_file(flow: &Flow, kind: ExportKind) -> anyhow::Result<bool> {
    let (name, ext, bytes) = match kind {
        ExportKind::Workflow => ("Ashina workflow", "ashflow", flow.encode()?),
        ExportKind::Rhai => {
            flow.validate()?;
            ("Rhai source", "rhai", flow.source().into_bytes())
        }
    };
    let safe = flow
        .name
        .replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "-");
    let Some(path) = rfd::FileDialog::new()
        .add_filter(name, &[ext])
        .set_file_name(format!("{safe}.{ext}"))
        .save_file()
    else {
        return Ok(false);
    };
    anyhow::ensure!(
        path.extension()
            .is_some_and(|s| s.eq_ignore_ascii_case(ext)),
        "Use the .{ext} extension"
    );
    mypdf_milestone0::write_new(&path, &bytes)?;
    Ok(true)
}

impl State {
    pub(in crate::desktop) fn automation_tutorial(&self) -> Option<&'static str> {
        if matches!(self.panel, Some(Panel::Automations)) {
            Some(
                if self.studio.screen == Screen::Batch || self.studio.batch_log {
                    "batch"
                } else {
                    "automations"
                },
            )
        } else {
            self.recording().then_some("automations")
        }
    }

    pub(in crate::desktop) fn shortcuts(&self) -> &[Shortcut] {
        &self.studio.library.catalog.shortcuts
    }
    pub(super) fn start_automation(&mut self, action: &str, id: Option<u64>) {
        let old = id.and_then(|id| self.studio.library.catalog.get(id).cloned());
        self.studio
            .start(matches!(action, "scripts" | "automations"));
        self.results.clear();
        if let Some(id) = id {
            let item = self.studio.library.catalog.get(id);
            if item.is_some_and(|e| e.enabled) && item == old.as_ref() {
                self.studio.prepare_run(id);
                self.studio.run_after_snapshot = !self.studio.resources_visible();
            } else {
                self.studio.screen = Screen::Library;
                self.message =
                    "This script changed. Review it in the library before running.".into();
            }
        } else if action == "batch" {
            self.studio.quick_batch(&self.prefs.recipe);
        } else if action == "script_editor" {
            self.navigate(Destination::New);
        }
    }
    #[cfg(test)]
    pub(in crate::desktop) fn show_browser_for_preview(&mut self) {
        self.studio.browser = Some(Default::default());
        self.studio.code_id = Some(egui::Id::new("preview"));
    }

    fn library_action(
        &mut self,
        ctx: &egui::Context,
        action: anyhow::Result<Option<library::Action>>,
    ) {
        use library::Action;
        match action {
            Err(e) => self.message = format!("{e:#}"),
            Ok(Some(Action::Message(msg))) => self.message = msg,
            Ok(Some(Action::New)) => self.studio.pending = Some(Destination::New),
            Ok(Some(Action::Edit(id))) => self.studio.pending = Some(Destination::Edit(id)),
            Ok(Some(Action::Run(id))) => {
                self.studio.prepare_run(id);
                if !self.studio.resources_visible() {
                    self.automation_preview(ctx, false);
                }
            }
            Ok(None) => {}
        }
    }

    pub(super) fn snapshot_ready(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.studio.run_after_snapshot) {
            self.automation_preview(ctx, false);
        }
    }

    fn navigate(&mut self, target: Destination) -> Option<Vec<u8>> {
        match target {
            Destination::Close | Destination::OpenResult => {
                let preview = self.preview.take();
                self.panel = None;
                self.source = None;
                self.studio.reset_input();
                self.results.clear();
                return if matches!(target, Destination::OpenResult) {
                    preview.map(|p| Arc::unwrap_or_clone(p.bytes))
                } else {
                    None
                };
            }
            Destination::Library => {
                self.studio.library.focus(self.studio.linked);
                self.studio.resources = Default::default();
                self.studio.screen = Screen::Library;
            }
            Destination::Empty => self.studio.new_script(),
            Destination::New => {
                self.studio.new_script();
                self.studio.flow.steps.push(Step::Script {
                    code: String::new(),
                });
            }
            Destination::Edit(id) => self.studio.select(id),
            Destination::Import(flow) => self.studio.begin(flow, None),
        }
        self.clear_result();
        None
    }

    fn confirm_navigation(&mut self, ui: &mut egui::Ui) -> bool {
        let mut proceed = false;
        ui.strong("Save your script changes to the library?");
        ui.label(&self.studio.flow.name);
        ui.horizontal_wrapped(|ui| {
            if ui.button("Cancel").clicked() {
                self.studio.pending = None;
            }
            if ui.button("Discard changes").clicked() {
                proceed = true;
            }
            if ui
                .add(ActionButton::new(Icon::Save, "Save to library").primary())
                .clicked()
            {
                match self.studio.save() {
                    Ok(()) => proceed = true,
                    Err(e) => self.message = format!("{e:#}"),
                }
            }
        });
        proceed
    }

    fn automation_preview(&mut self, ctx: &egui::Context, partial: bool) {
        if !self.studio.enabled() {
            self.message = "Enable this script in the library to run it.".into();
            return;
        }
        self.studio.run_after_snapshot = false;
        self.studio.resources.inputs.answers.clear();
        let inputs = match self.studio.resources.ready() {
            Ok(inputs) => inputs,
            Err(e) => {
                self.message = e.to_string();
                return;
            }
        };
        let mut flow = self.studio.flow.clone();
        if partial {
            flow.steps.truncate(self.studio.selected + 1);
        }
        let input = self.studio.files.get(self.studio.index).cloned();
        let source = self.source.clone();
        self.preview = None;
        self.results.clear();
        self.studio.partial = partial;
        self.studio.showing_result = true;
        let tx = self.tx.clone();
        let points = self.studio.inspector.breakpoints();
        let wake = ctx.clone();
        self.job(ctx, "Running on a temporary copy…", move |cancel| {
            let bytes = if let Some(path) = input {
                read_bounded(&path, viewer::MAX_FILE_BYTES)?
            } else {
                source
                    .ok_or_else(|| anyhow::anyhow!("Choose a PDF"))?
                    .as_ref()
                    .clone()
            };
            let before = bytes.len();
            let interaction =
                interactive::Inspector::runner(points, wake, tx.clone(), cancel.clone());
            let out = flow.run_interactive(bytes, cancel.clone(), &inputs, interaction)?;
            cancel.check()?;
            let clear = if out.protected {
                Some(mypdf_milestone0::security::unlock(
                    &out.bytes,
                    &inputs.password,
                )?)
            } else {
                None
            };
            let (size, rgba) = viewer::render_page(clear.as_ref().unwrap_or(&out.bytes), 0, 0.8)?;
            cancel.check()?;
            for line in out.log {
                let _ = tx.send(Event::Row(line));
            }
            let summary = format!(
                "{} PDF actions · {} KB → {} KB",
                out.changes,
                before.div_ceil(1024),
                out.bytes.len().div_ceil(1024)
            );
            Ok(Event::Preview(Ok(Rendered {
                bytes: out.bytes,
                images: out.images,
                protected: out.protected,
                image: egui::ColorImage::from_rgba_unmultiplied(size, &rgba),
                summary,
            })))
        });
    }

    fn clear_result(&mut self) {
        self.studio.inspector.debug = false;
        self.studio.resources.inputs.answers.clear();
        self.preview = None;
        self.results.clear();
        self.message.clear();
        self.studio.showing_result = false;
        self.studio.partial = false;
        self.studio.batch_log = false;
    }

    fn input_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if self.studio.screen == Screen::Editor && self.preview.is_none() {
                self.resource_button(ui);
                ui.separator();
            }
            ui::caption(ui, "Input");
            if self.source.is_some()
                && ui
                    .selectable_label(
                        self.studio.files.is_empty(),
                        if self.studio.screen == Screen::Recorded {
                            "Original snapshot"
                        } else {
                            "Current PDF"
                        },
                    )
                    .clicked()
            {
                self.studio.files.clear();
                self.studio.index = 0;
                self.clear_result();
            }
            if ui
                .add(ActionButton::new(Icon::Open, "Choose PDFs…"))
                .clicked()
                && let Some(files) = rfd::FileDialog::new()
                    .add_filter("PDF", &["pdf"])
                    .pick_files()
            {
                if (1..=50).contains(&files.len()) {
                    self.studio.files = files;
                    self.studio.index = 0;
                    self.clear_result();
                } else {
                    self.message = "Choose between 1 and 50 PDFs.".into();
                }
            }
            if self.studio.files.is_empty() {
                if self.source.is_some() {
                    ui.add(egui::Label::new(&self.studio.current).truncate());
                } else {
                    ui.weak("Choose an unsigned, unencrypted PDF.");
                }
            } else {
                let old = self.studio.index;
                let file_name = |p: &Path| {
                    p.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned()
                };
                ui.weak(format!("{} selected", self.studio.files.len()));
                egui::ComboBox::from_id_salt("automation_input")
                    .width(ui.available_width().clamp(130., 320.))
                    .truncate()
                    .selected_text(file_name(&self.studio.files[old]))
                    .show_ui(ui, |ui| {
                        for (index, file) in self.studio.files.iter().enumerate() {
                            ui.selectable_value(&mut self.studio.index, index, file_name(file))
                                .on_hover_text(file.display().to_string());
                        }
                    });
                if self.studio.index != old {
                    self.clear_result();
                }
            }
        });
    }

    fn result_ui(&self, ui: &mut egui::Ui) {
        if let Some(preview) = &self.preview {
            ui.columns(2, |cols| {
                panel().fill(theme::canvas()).show(&mut cols[0], |ui| {
                    ui::caption(ui, "First page");
                    ui.vertical_centered(|ui| {
                        let size = preview.texture.size_vec2();
                        let height = (ui.ctx().content_rect().height() * 0.36).clamp(156., 320.);
                        let scale = (ui.available_width() / size.x).min(height / size.y);
                        ui.add(egui::Image::new(&preview.texture).fit_to_exact_size(size * scale));
                    });
                });
                panel().show(&mut cols[1], |ui| {
                    ui.set_width(ui.available_width());
                    ui::caption(
                        ui,
                        if self.studio.batch_log {
                            "Batch results"
                        } else if self.studio.partial {
                            "Test through selected step"
                        } else if self.studio.screen != Screen::Editor {
                            "Preview"
                        } else {
                            "Preview log"
                        },
                    );
                    if !self.studio.batch_log {
                        ui.strong(&preview.summary);
                    }
                    ui.separator();
                    for line in &self.results {
                        ui.add(egui::Label::new(line).wrap());
                    }
                    if self.results.is_empty() {
                        ui.weak("Your copy is ready.");
                    }
                });
            });
        } else {
            for line in &self.results {
                ui.add(egui::Label::new(line).wrap());
            }
        }
    }

    fn workflow_footer(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        open_pdf: &mut bool,
        can_open: bool,
    ) {
        ui.separator();
        if self.busy {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(&self.message);
                if ui.button("Cancel").clicked() {
                    self.cancel.cancel();
                }
            });
            return;
        }
        if self.studio.screen == Screen::Library {
            let action = self
                .studio
                .library
                .buttons(ui, self.source.is_some() || !self.studio.files.is_empty());
            self.library_action(ctx, Ok(action));
            return;
        }
        if self.studio.screen != Screen::Editor && self.preview.is_none() {
            self.simple_footer(ui, ctx);
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if self.studio.showing_result && self.preview.is_some() {
                if ui
                    .add(ActionButton::new(
                        Icon::Back,
                        match self.studio.screen {
                            Screen::Run => "Back",
                            Screen::Batch => "Batch options",
                            Screen::Recorded => "Recorded actions",
                            _ => "Edit workflow",
                        },
                    ))
                    .clicked()
                {
                    self.clear_result();
                    return;
                }
                if self.studio.screen == Screen::Run
                    && ui
                        .add(ActionButton::new(Icon::Pen, "Edit script"))
                        .clicked()
                {
                    self.studio.screen = Screen::Editor;
                    self.clear_result();
                    return;
                }
                if self.preview.as_ref().unwrap().protected {
                    ui.colored_label(theme::success(), "Password protected");
                } else if ui
                    .add_enabled(can_open, ActionButton::new(Icon::Document, "Open in tab"))
                    .on_disabled_hover_text(
                        "Close a tab or change the tab limit in Settings → Appearance",
                    )
                    .on_hover_text("Open the result as a new unsaved PDF")
                    .clicked()
                {
                    *open_pdf = true;
                }
                let count = self.studio.files.len();
                let can_batch = self.studio.enabled() && !self.studio.partial && count > 1;
                if !can_batch
                    && ui
                        .add(ActionButton::new(Icon::SaveAs, "Save copy…").primary())
                        .clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("PDF", &["pdf"])
                        .set_file_name("Processed.pdf")
                        .save_file()
                {
                    let bytes = self.preview.as_ref().unwrap().bytes.clone();
                    self.job(ctx, "Saving a new PDF…", move |cancel| {
                        anyhow::ensure!(
                            path.extension()
                                .is_some_and(|s| s.eq_ignore_ascii_case("pdf")),
                            "Use the .pdf extension"
                        );
                        cancel.check()?;
                        mypdf_milestone0::write_new(&path, &bytes)?;
                        Ok(Event::SavedCopy(path))
                    });
                }
                self.export_images(ui);
                if can_batch
                    && ui
                        .add(
                            ActionButton::new(Icon::Library, &format!("Run on {count} PDFs…"))
                                .primary(),
                        )
                        .on_hover_text("Choose a separate output folder for all processed copies")
                        .clicked()
                    && let Some(destination) = rfd::FileDialog::new()
                        .set_title(
                            "Save processed PDFs and any extracted PNGs in a separate folder",
                        )
                        .pick_folder()
                {
                    let flow = self.studio.flow.clone();
                    let inputs = self.studio.resources.inputs.clone();
                    let allow_images = !self.preview.as_ref().unwrap().images.is_empty();
                    self.studio.batch_log = true;
                    self.run_files(
                        ctx,
                        self.studio.files.clone(),
                        destination,
                        move |bytes, cancel| {
                            let out = flow.run_with_inputs(bytes, cancel, &inputs)?;
                            anyhow::ensure!(
                                allow_images || out.images.is_empty(),
                                "Preview a file with PNG outputs before batch export"
                            );
                            Ok((out.bytes, out.images))
                        },
                    );
                }
            } else {
                let can_run = self.studio.enabled()
                    && (self.source.is_some() || !self.studio.files.is_empty());
                if ui
                    .add(ActionButton::new(Icon::Check, "Check syntax"))
                    .clicked()
                {
                    self.message = match self.studio.flow.check() {
                        Ok(()) => "Syntax checked. Preview to test the PDF actions.".into(),
                        Err(e) => format!("{e:#}"),
                    }
                }
                if ui
                    .add_enabled(
                        can_run && !self.studio.flow.steps.is_empty(),
                        ActionButton::new(Icon::Search, "Debug…"),
                    )
                    .on_hover_text("Step through Rhai, inspect variables and set breakpoints")
                    .clicked()
                {
                    self.message.clear();
                    self.studio.inspector.open(self.studio.flow.source());
                }
                if self.studio.view != View::Script
                    && self.studio.selected + 1 < self.studio.flow.steps.len()
                    && ui
                        .add_enabled(can_run, ActionButton::new(Icon::Forward, "Test to step"))
                        .on_hover_text("Preview through the selected step only")
                        .clicked()
                {
                    self.automation_preview(ctx, true);
                }
                if ui
                    .add_enabled(
                        can_run && !self.studio.flow.steps.is_empty(),
                        ActionButton::new(Icon::Sparkle, "Run preview").primary(),
                    )
                    .clicked()
                {
                    self.automation_preview(ctx, false);
                }
                if self.studio.enabled() {
                    ui.weak("Runs locally on a copy. Originals stay unchanged.");
                } else {
                    ui.colored_label(theme::warning(), "Disabled · Enable in Library to run.");
                }
            }
        });
    }

    pub(super) fn automation_window(
        &mut self,
        ctx: &egui::Context,
        can_open: bool,
    ) -> Option<Vec<u8>> {
        let mut close = false;
        let mut open_pdf = false;
        let mut proceed = false;
        egui::Modal::new(egui::Id::new("automation_studio")).show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 7.;
            if self.interaction_window(ui) {
                return;
            }
            let width = match self.studio.screen {
                Screen::Library | Screen::Editor => 868.,
                _ if self.preview.is_some() => 660.,
                _ => 550.,
            };
            ui.set_width(ui::dialog_width(ctx, width));
            if self.studio.browser.is_some() {
                self.studio.browser_window(ui);
                return;
            }
            if self.studio.pending.is_some() {
                if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                    self.studio.pending = None;
                    close = false;
                } else {
                    proceed = self.confirm_navigation(ui);
                    if !self.message.is_empty() {
                        ui.label(&self.message);
                    }
                }
                return;
            }
            ui.horizontal(|ui| {
                let width = ui.available_width() - ui::control_height() - 12.;
                ui.allocate_ui_with_layout(
                    vec2(width, 32.),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(width);
                        ui.add_enabled_ui(!self.busy, |ui| {
                            if self.studio.screen == Screen::Library {
                                let action = self.studio.library.toolbar(ui);
                                self.library_action(ctx, action);
                                return;
                            }
                            if self.studio.screen != Screen::Editor {
                                self.simple_header(ui);
                                return;
                            }
                            let epoch = self.studio.epoch;
                            let response = self.studio.toolbar(ui);
                            if epoch != self.studio.epoch {
                                self.clear_result();
                            }
                            match response {
                                Ok(Some(message)) => self.message = message,
                                Err(e) => self.message = format!("{e:#}"),
                                _ => {}
                            }
                        });
                    },
                );
                if ui
                    .add_enabled(
                        !self.busy,
                        ActionButton::new(Icon::Close, "Close automations").compact(),
                    )
                    .clicked()
                {
                    close = true;
                }
            });
            ui.separator();
            let height = (ctx.content_rect().height() - 210.).clamp(120., 560.);
            egui::ScrollArea::vertical()
                .id_salt((
                    "workflow_body",
                    self.studio.screen as u8,
                    self.studio.showing_result,
                ))
                .max_height(height)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.add_enabled_ui(!self.busy, |ui| {
                        self.input_bar(ui);
                        if self.studio.resources_visible() && self.preview.is_none() {
                            self.resources(ui);
                        }
                        ui.add_space(4.);
                        if self.studio.screen == Screen::Library {
                            let action = self.studio.library.body(ui);
                            self.library_action(ctx, action);
                        } else if self.studio.showing_result && self.preview.is_some() {
                            self.result_ui(ui);
                        } else if self.studio.screen != Screen::Editor {
                            self.simple_body(ui);
                        } else {
                            let old = self.studio.flow.clone();
                            self.studio.editor(ui);
                            if old != self.studio.flow {
                                self.clear_result();
                            }
                        }
                    });
                });
            if self.studio.screen != Screen::Library
                && let Some(error) = &self.studio.library.error
            {
                ui.colored_label(theme::danger(), error);
            }
            if !self.busy && !self.message.is_empty() {
                ui.add(egui::Label::new(RichText::new(&self.message).strong()).truncate());
            }
            self.workflow_footer(ui, ctx, &mut open_pdf, can_open);
            close |= !self.busy
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        });
        if close || open_pdf {
            self.studio.pending = Some(if open_pdf {
                Destination::OpenResult
            } else {
                Destination::Close
            });
        }
        if (proceed || !self.studio.dirty())
            && let Some(target) = self.studio.pending.take()
        {
            return self.navigate(target);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn import_reorder_and_batch_are_isolated_per_pdf() -> anyhow::Result<()> {
        let temp = tempfile::tempdir()?;
        let src = temp.path();
        let output = src.join("copies");
        std::fs::create_dir(&output)?;
        let path = src.join("sample.rhai");
        std::fs::write(&path, "doc.set_title(\"New title\");")?;
        let mut state = State::default();
        state.studio.replace(load_flow(&path)?);
        state.studio.flow.steps.push(Step::RemoveMetadata);
        state.studio.reorder(0, 1);
        assert_eq!(state.studio.selected, 1);
        let recipe = state.studio.flow.clone();
        let bytes = mypdf_milestone0::convert::blank(595., 842.)?;
        let original = src.join("test.pdf");
        let invalid = src.join("invalid.pdf");
        std::fs::write(&original, &bytes)?;
        std::fs::write(&invalid, b"broken")?;
        state.run_files(
            &egui::Context::default(),
            vec![original.clone(), invalid, original.clone()],
            output.clone(),
            move |bytes, cancel| Ok((recipe.run(bytes, cancel)?.bytes, vec![])),
        );
        let mut rows = vec![];
        loop {
            match state.rx.recv_timeout(std::time::Duration::from_secs(15))? {
                Event::Row(row) => rows.push(row),
                Event::Done => break,
                _ => panic!("unexpected workflow event"),
            }
        }
        assert_eq!(rows.len(), 3);
        assert!(rows[1].contains("invalid.pdf"));
        assert!(!output.join("invalid-processed.pdf").exists());
        for name in ["test-processed.pdf", "test-processed-2.pdf"] {
            let saved = std::fs::read(output.join(name))?;
            assert_eq!(
                mypdf_milestone0::properties::read(&saved)?.metadata.fields[0],
                "New title"
            );
        }
        assert_eq!(std::fs::read(original)?, bytes);
        Ok(())
    }

    #[test]
    fn script_library_controls_edit_toggle_and_protect_unsaved_work() -> anyhow::Result<()> {
        let tmp = tempfile::tempdir()?;
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let _app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        let mut state = State::default();
        state.studio.library = library::Library::open(tmp.path().into());
        state.studio.screen = Screen::Library;
        state.panel = Some(Panel::Automations);
        state.source = Some(Arc::new(mypdf_milestone0::convert::blank(595., 842.)?));
        let size = vec2(990., 710.);
        let frame = |state: &mut State, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    state.automation_window(ctx, true);
                },
            )
        };
        let click = |state: &mut State, label: &str| {
            for _ in 0..5 {
                frame(state, vec![]);
            }
            let output = frame(state, vec![]);
            let nodes = output.platform_output.accesskit_update.unwrap().nodes;
            let r = nodes
                .iter()
                .find(|(_, node)| node.label() == Some(label))
                .unwrap_or_else(|| {
                    panic!(
                        "Missing {label}: {:?}",
                        nodes
                            .iter()
                            .filter_map(|(_, n)| n.label())
                            .collect::<Vec<_>>()
                    )
                })
                .1
                .bounds()
                .unwrap();
            assert!(
                r.x0 >= 0. && r.x1 <= size.x as f64 && r.y0 >= 0. && r.y1 <= size.y as f64,
                "{label} out of bounds {r:?}"
            );
            let pos = pos2((r.x0 + r.x1) as f32 / 2., (r.y0 + r.y1) as f32 / 2.);
            for pressed in [true, false] {
                frame(
                    state,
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
        click(&mut state, "Review copy");
        click(&mut state, "Duplicate");
        let id = state.studio.library.catalog.entries()[0].id;
        assert!(!state.studio.library.catalog.get(id).unwrap().built_in());
        click(&mut state, "Enable script");
        assert!(!state.studio.library.catalog.get(id).unwrap().enabled);
        click(&mut state, "Run preview");
        assert!(!state.busy);
        click(&mut state, "Edit script");
        assert!(state.studio.screen != Screen::Library);
        assert!(!state.studio.enabled());
        state.automation_preview(&ctx, false);
        assert!(!state.busy);
        click(&mut state, "Function Browser");
        assert!(state.studio.browser.is_some());
        click(&mut state, "page_count");
        click(&mut state, "Insert at cursor");
        assert!(state.studio.browser.is_none());
        assert!(
            state
                .studio
                .flow
                .source()
                .contains("print(doc.page_count());")
        );
        state.studio.flow.check()?;
        state.studio.flow.name = "My edited script".into();
        click(&mut state, "Library");
        assert!(state.studio.pending.is_some());
        click(&mut state, "Save to library");
        assert!(state.studio.screen == Screen::Library);
        let saved = catalog::Catalog::load(tmp.path().into())?;
        assert_eq!(saved.get(id).unwrap().flow.name, "My edited script");
        assert!(!saved.get(id).unwrap().enabled);
        click(&mut state, "Delete");
        click(&mut state, "Delete script");
        assert!(catalog::Catalog::load(tmp.path().into())?.get(id).is_none());
        click(&mut state, "New script");
        for _ in 0..4 {
            frame(&mut state, vec![]);
        }
        let id = state.studio.code_id.unwrap();
        ctx.memory_mut(|m| m.request_focus(id));
        frame(&mut state, vec![egui::Event::Text("doc.set_t".into())]);
        click(&mut state, "set_title");
        assert_eq!(state.studio.flow.source(), r#"doc.set_title("Report");"#);
        click(&mut state, "Resources");
        click(&mut state, "Clear");
        Ok(())
    }
}
