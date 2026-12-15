//! Local copy workflows and placement settings. All long PDF work runs off the UI thread.
use super::*;
use mypdf_milestone0::workflows::{self, BatchOptions, Template};
use serde::{Deserialize, Serialize};
mod studio;
#[derive(Default, Clone, Copy)]
pub(super) struct ScriptMenu<'a> {
    pub items: &'a [Shortcut],
    pub recording: bool,
}
impl State {
    pub(super) fn script_menu(&self) -> ScriptMenu<'_> {
        ScriptMenu {
            items: self.shortcuts(),
            recording: self.recording(),
        }
    }
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Shortcut {
    pub id: u64,
    pub name: String,
    pub symbol: &'static str,
    pub favorite: bool,
}
pub(super) use studio::recorder;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Preferences {
    guides: bool,
    recipe: BatchOptions,
}
#[derive(Clone, Copy, PartialEq)]
enum Panel {
    Settings,
    Templates,
    Automations,
}
struct Rendered {
    bytes: Vec<u8>,
    image: egui::ColorImage,
    summary: String,
    images: Vec<Vec<u8>>,
    protected: bool,
}
struct Preview {
    images: Arc<Vec<Vec<u8>>>,
    protected: bool,
    bytes: Arc<Vec<u8>>,
    texture: egui::TextureHandle,
    summary: String,
}
enum Event {
    Failure(String),
    Snapshot(Result<Vec<u8>, String>),
    TemplateSaved(Template),
    TemplateOpened(Template, Vec<u8>),
    Preview(Result<Rendered, String>),
    Resource(bool, String, Vec<u8>),
    Interact(
        mypdf_milestone0::automation::Request,
        mpsc::Sender<mypdf_milestone0::automation::Reply>,
    ),
    Row(String),
    Done,
    SavedCopy(PathBuf),
}
pub(super) struct State {
    studio: studio::Studio,
    record: Option<recorder::Recording>,
    prefs: Preferences,
    panel: Option<Panel>,
    templates: Vec<Template>,
    name: String,
    delete: Option<String>,
    preview: Option<Preview>,
    source: Option<Arc<Vec<u8>>>,
    source_style: Option<workflows::TextDefaults>,
    busy: bool,
    cancel: Arc<mypdf_milestone0::ocr::Cancellation>,
    tx: mpsc::Sender<Event>,
    rx: mpsc::Receiver<Event>,
    message: String,
    results: Vec<String>,
}
fn root() -> PathBuf {
    #[cfg(test)]
    {
        std::env::temp_dir().join(format!("mypdf-productivity-tests-{}", std::process::id()))
    }
    #[cfg(not(test))]
    {
        mypdf_milestone0::assets::data_directory()
    }
}
impl Default for State {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        let prefs = preferences::load(&root(), "workflow-settings.json");
        let templates = preferences::load(&root(), "templates.json");
        let message = prefs
            .as_ref()
            .err()
            .or(templates.as_ref().err())
            .map(|e| format!("Could not load workflow settings: {e:#}"))
            .unwrap_or_default();
        Self {
            studio: studio::Studio::loaded(),
            record: None,
            prefs: prefs.unwrap_or_default(),
            templates: templates.unwrap_or_default(),
            panel: None,
            name: String::new(),
            delete: None,
            preview: None,
            source: None,
            source_style: None,
            busy: false,
            cancel: Arc::default(),
            tx,
            rx,
            message,
            results: vec![],
        }
    }
}
impl Drop for State {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}
impl State {
    #[cfg(test)]
    pub(super) fn is_busy(&self) -> bool {
        self.busy
    }
    pub(super) fn owns_input(&self) -> bool {
        self.panel.is_some()
    }
    fn save(&mut self) {
        if let Err(e) = preferences::save(&root(), "workflow-settings.json", &self.prefs) {
            self.message = format!("Could not save settings: {e:#}");
        }
    }
    fn save_templates(&mut self) -> anyhow::Result<()> {
        preferences::save(&root(), "templates.json", &self.templates)
    }
    fn job(
        &mut self,
        ctx: &egui::Context,
        message: &str,
        task: impl FnOnce(Arc<mypdf_milestone0::ocr::Cancellation>) -> anyhow::Result<Event>
        + Send
        + 'static,
    ) {
        self.busy = true;
        self.message = message.into();
        self.cancel = Arc::default();
        let cancel = self.cancel.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let event = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| task(cancel)))
                .unwrap_or_else(|_| {
                    Err(anyhow::anyhow!(
                        "Could not process this PDF; originals are unchanged"
                    ))
                })
                .unwrap_or_else(|e| Event::Failure(format!("{e:#}")));
            let _ = tx.send(event);
            ctx.request_repaint();
        });
    }
    fn run_files(
        &mut self,
        ctx: &egui::Context,
        files: Vec<PathBuf>,
        destination: PathBuf,
        process: impl Fn(
            Vec<u8>,
            Arc<mypdf_milestone0::ocr::Cancellation>,
        ) -> anyhow::Result<(Vec<u8>, Vec<Vec<u8>>)>
        + Send
        + 'static,
    ) {
        self.busy = true;
        self.results.clear();
        self.message = "Processing saved files…".into();
        self.cancel = Arc::default();
        let cancel = self.cancel.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            for path in files {
                if cancel.is_cancelled() {
                    break;
                }
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                    || -> anyhow::Result<PathBuf> {
                        let bytes =
                            mypdf_milestone0::convert::read_bounded(&path, viewer::MAX_FILE_BYTES)?;
                        let (out, images) = process(bytes, cancel.clone())?;
                        cancel.check()?;
                        let saved = workflows::batch_output(&path, &destination, &out)?;
                        if !images.is_empty() {
                            let stem = saved.file_stem().unwrap_or_default().to_string_lossy();
                            studio::resources::save_images(&destination, &stem, &images).map_err(
                                |e| {
                                    anyhow::anyhow!(
                                        "PDF saved at {} but PNG export failed: {e}",
                                        saved.display()
                                    )
                                },
                            )?;
                        }
                        Ok(saved)
                    },
                ))
                .unwrap_or_else(|_| {
                    Err(anyhow::anyhow!(
                        "This PDF could not be processed; original unchanged"
                    ))
                });
                let line = match result {
                    Ok(out) => format!("✓ {}", out.display()),
                    Err(e) => format!("{}: {e:#}", path.display()),
                };
                let _ = tx.send(Event::Row(line));
                ctx.request_repaint();
            }
            let _ = tx.send(Event::Done);
            ctx.request_repaint();
        });
    }
}
impl State {
    fn settings_ui(&mut self, ui: &mut egui::Ui) {
        if ui.checkbox(&mut self.prefs.guides, "Snap to detected table edges and text baselines")
            .on_hover_text("Optional placement guides while dragging. Vector table edges only; scanned table lines are not detected.")
            .changed()
        {
            self.save();
        }
    }

    fn templates_ui(&mut self, ui: &mut egui::Ui, template_open: &mut Option<Template>) {
        ui.label("Templates store this document's pages, forms, placed artwork and current Add text style. Opening one always creates a new, unsaved copy.");
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.name)
                    .hint_text("Template name")
                    .char_limit(80),
            );
            if ui
                .add_enabled(
                    self.source.is_some() && self.templates.len() < 100,
                    egui::Button::new("Save current as template"),
                )
                .clicked()
            {
                let name = self.name.clone();
                let source = self.source.clone().unwrap();
                let style = self.source_style.clone();
                self.job(ui.ctx(), "Saving template…", move |cancel| {
                    cancel.check()?;
                    let mut item =
                        workflows::save_template(&root().join("templates"), &name, &source)?;
                    item.text_defaults = style;
                    Ok(Event::TemplateSaved(item))
                });
            }
        });
        ui.separator();
        let mut dirty = false;
        let mut remove = None;
        for item in &mut self.templates {
            ui.push_id(item.id.clone(), |ui| {
                ui.horizontal(|ui| {
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut item.name)
                            .char_limit(80)
                            .desired_width(240.),
                    );
                    dirty |= response.changed();
                    if ui.button("New copy").clicked() {
                        *template_open = Some(item.clone());
                    }
                    if ui.button("Delete…").clicked() {
                        self.delete = Some(item.id.clone());
                    }
                });
                if self.delete.as_ref() == Some(&item.id) {
                    ui.horizontal(|ui| {
                        ui.label("Delete this template from the library?");
                        if ui.button("Delete template").clicked() {
                            remove = Some(item.clone());
                        }
                        if ui.button("Keep").clicked() {
                            self.delete = None;
                        }
                    });
                }
            });
        }
        if let Some(item) = remove {
            match workflows::delete_template(&root().join("templates"), &item) {
                Ok(()) => {
                    self.templates.retain(|t| t.id != item.id);
                    dirty = true;
                    self.delete = None;
                }
                Err(e) => self.message = format!("{e:#}"),
            }
        }
        if dirty && let Err(e) = self.save_templates() {
            self.message = format!("Could not save template names: {e:#}");
        }
        if self.templates.is_empty() {
            ui.weak("No templates yet. Open a document to save your first one.");
        }
    }
}

impl Viewer {
    pub(super) fn productivity_action(&mut self, action: &str, ctx: &egui::Context) -> bool {
        let script_id = action
            .strip_prefix("run_script:")
            .and_then(|s| s.split(':').next()?.parse::<u64>().ok());
        let panel = match action {
            _ if script_id.is_some() => Panel::Automations,
            "script_editor" => Panel::Automations,
            #[cfg(test)]
            "preview_editor" => Panel::Automations,
            "workflow_settings" => Panel::Settings,
            "templates" => Panel::Templates,
            "batch" => Panel::Automations,
            "scripts" | "automations" | "record_workflow" => Panel::Automations,
            "sharing_copy" => {
                self.request_sharing();
                return true;
            }
            _ => return false,
        };
        if self.productivity.panel.is_some()
            || self.productivity.busy
            || self.content.busy
            || self.organizer.busy
            || self.signature_busy
        {
            self.status = Some((
                "Wait for the current workflow or cancel it first".into(),
                true,
            ));
            return true;
        }
        if matches!(panel, Panel::Templates | Panel::Automations)
            && (self.content.pending_text().is_some()
                || self
                    .tabs
                    .get(self.active)
                    .is_some_and(|tab| self.table.has_changes(tab.id)))
        {
            self.status = Some((
                "Finish the current text or table edit before creating a copy".into(),
                true,
            ));
            return true;
        }
        if action == "record_workflow" {
            self.toggle_recording(ctx);
            return true;
        }
        self.productivity.panel = Some(panel);
        self.productivity.preview = None;
        self.productivity.source = None;
        self.productivity.source_style = Some(self.content.text_defaults());
        self.productivity.message.clear();
        if panel == Panel::Automations {
            self.productivity.start_automation(action, script_id);
        }
        if matches!(panel, Panel::Templates | Panel::Automations)
            && let Some(tab) = self.tabs.get(self.active).filter(|_| !self.home.visible)
        {
            if panel == Panel::Automations {
                if tab.signed
                    || tab.signed_original.is_some()
                    || tab.protection.is_some()
                    || tab.locked.is_some()
                {
                    self.productivity.message =
                        "Choose an unsigned, unencrypted PDF for automation.".into();
                    return true;
                }
                self.productivity.studio.current = tab
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
            }
            let Some(session) = &tab.session else {
                return true;
            };
            let source = session.source.clone();
            let annotations = session.annotations.clone();
            let revision = session.revision();
            self.productivity
                .job(ctx, "Preparing document snapshot…", move |cancel| {
                    cancel.check()?;
                    let bytes = if revision == 0 {
                        source.to_vec()
                    } else {
                        mypdf_milestone0::annotations::export(&source, &annotations)?
                    };
                    cancel.check()?;
                    Ok(Event::Snapshot(Ok(bytes)))
                });
        }
        true
    }
    pub(super) fn productivity_windows(&mut self, ctx: &egui::Context) {
        let mut opened = None;
        let events: Vec<_> = self.productivity.rx.try_iter().collect();
        for event in events {
            match event {
                Event::Failure(error) => {
                    self.productivity.busy = false;
                    self.productivity.message = error;
                }
                Event::Snapshot(result) => {
                    self.productivity.busy = false;
                    match result {
                        Ok(bytes) => {
                            self.productivity.source = Some(Arc::new(bytes));
                            self.productivity.message.clear();
                            self.productivity.snapshot_ready(ctx);
                        }
                        Err(e) => self.productivity.message = e,
                    }
                }
                Event::TemplateSaved(item) => {
                    self.productivity.busy = false;
                    self.productivity.templates.push(item.clone());
                    if let Err(e) = self.productivity.save_templates() {
                        self.productivity.templates.pop();
                        let _ = workflows::delete_template(&root().join("templates"), &item);
                        self.productivity.message = format!("Could not save template index: {e:#}");
                    } else {
                        self.productivity.name.clear();
                        self.productivity.message = "Template saved".into();
                    }
                }
                Event::TemplateOpened(item, bytes) => {
                    self.productivity.busy = false;
                    opened = Some((item, bytes));
                }
                Event::Resource(is_pdf, name, data) => {
                    self.productivity.busy = false;
                    self.productivity.resource_loaded(is_pdf, name, data);
                }
                Event::Preview(result) => {
                    self.productivity.busy = false;
                    match result {
                        Ok(Rendered {
                            bytes,
                            image,
                            summary,
                            images,
                            protected,
                        }) => {
                            self.productivity.preview = Some(Preview {
                                images: Arc::new(images),
                                protected,
                                bytes: Arc::new(bytes),
                                texture: ctx.load_texture(
                                    "workflow_preview",
                                    image,
                                    Default::default(),
                                ),
                                summary,
                            });
                            self.productivity.message.clear();
                        }
                        Err(e) => self.productivity.message = e,
                    }
                }
                Event::Interact(req, reply) => self.productivity.interaction_request(req, reply),
                Event::Row(row) => self.productivity.results.push(row),
                Event::SavedCopy(path) => {
                    self.productivity.busy = false;
                    self.productivity.message = format!("Saved {}", path.display());
                }
                Event::Done => {
                    self.productivity.busy = false;
                    self.productivity.message = if self.productivity.cancel.is_cancelled() {
                        "Canceled. Completed copies remain in the output folder."
                    } else {
                        "Batch finished. Review the per-file results below."
                    }
                    .into();
                }
            }
        }
        let guides = self.productivity.prefs.guides;
        if self.content.layout_guides != guides {
            self.content.set_layout_guides(guides);
            for tab in &mut self.tabs {
                tab.placement_guides = None;
            }
        }
        let Some(panel) = self.productivity.panel else {
            return;
        };
        if panel == Panel::Automations {
            if let Some(bytes) = self
                .productivity
                .automation_window(ctx, self.workspace.can_open(self.tabs.len()))
            {
                let name = (self.next_id + 1..)
                    .map(|n| PathBuf::from(format!("Automation preview {n}.pdf")))
                    .find(|p| !self.tabs.iter().any(|t| t.path == *p) && !p.exists())
                    .expect("unique preview name");
                self.open_memory(name, bytes, ctx);
            }
            return;
        }
        let mut open = !ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
            || self.productivity.busy;
        let mut template_open = None;
        let title = match panel {
            Panel::Settings => "Workflow settings",
            Panel::Templates => "Document templates",
            Panel::Automations => unreachable!(),
        };
        let state = &mut self.productivity;
        egui::Modal::new(egui::Id::new("productivity_window")).show(ctx, |ui| {
            ui.set_width(ui::dialog_width(ctx, 780.));
            ui.set_max_height((ctx.content_rect().height() - 60.).max(200.));
            ui.spacing_mut().item_spacing.y = 6.;
            ui.horizontal(|ui| {
                ui.heading(title);
                if ui
                    .add_enabled(!state.busy, egui::Button::new("Done"))
                    .clicked()
                {
                    open = false;
                }
            });
            ui.separator();
            if state.busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(&state.message);
                    if ui.button("Cancel").clicked() {
                        state.cancel.cancel();
                        state.message = "Canceling after the current operation…".into();
                    }
                });
            }
            egui::ScrollArea::vertical()
                .max_height((ctx.content_rect().height() - 180.).max(180.))
                .show(ui, |ui| {
                    ui.add_enabled_ui(!state.busy, |ui| match panel {
                        Panel::Settings => state.settings_ui(ui),
                        Panel::Templates => state.templates_ui(ui, &mut template_open),
                        Panel::Automations => unreachable!(),
                    });
                    if !state.message.is_empty() {
                        ui.label(&state.message);
                    }
                });
        });
        if !open {
            if state.busy {
                state.message = "Cancel the current operation before closing".into();
            } else {
                state.panel = None;
                state.preview = None;
                state.source = None;
            }
        }
        let guides = state.prefs.guides;
        if self.content.layout_guides != guides {
            self.content.set_layout_guides(guides);
            for tab in &mut self.tabs {
                tab.placement_guides = None;
            }
        }
        if let Some(item) = template_open {
            self.productivity
                .job(ctx, "Opening template copy…", move |cancel| {
                    cancel.check()?;
                    let bytes = workflows::read_template(&root().join("templates"), &item)?;
                    cancel.check()?;
                    Ok(Event::TemplateOpened(item, bytes))
                });
        }
        if let Some((item, bytes)) = opened {
            self.productivity.panel = None;
            self.productivity.source = None;
            self.productivity.preview = None;
            if let Some(style) = &item.text_defaults {
                self.content.apply_text_defaults(style);
            }
            let name = item.name.replace(['/', '\\'], "-");
            self.open_memory(
                PathBuf::from(format!("{}.pdf", name.trim_end_matches(".pdf"))),
                bytes,
                ctx,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    pub(super) fn fixture() -> (Viewer, egui::Context) {
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.new_blank(&ctx);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while app.tabs[0].session.is_none() {
            app.events(&ctx);
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        app.home.visible = false;
        (app, ctx)
    }
    #[test]
    fn sharing_preview_and_dialog_commands_never_edit_source() {
        let (mut app, ctx) = fixture();
        let note = mypdf_milestone0::annotations::Annotation::new(
            0,
            [50., 50., 80., 80.],
            mypdf_milestone0::annotations::Kind::Note {
                text: "Private review".into(),
            },
            Default::default(),
        );
        app.tabs[0]
            .session
            .as_mut()
            .unwrap()
            .commit(vec![note])
            .unwrap();
        let before = app.tabs[0]
            .session
            .as_ref()
            .unwrap()
            .snapshot_bytes()
            .unwrap();
        let revision = app.tabs[0].session.as_ref().unwrap().revision();
        app.productivity_action("sharing_copy", &ctx);
        assert!(app.workbench_owns_shortcuts());
        app.action("undo", &ctx);
        app.action("new", &ctx);
        assert_eq!(app.tabs.len(), 1);
        assert!(app.sharing.is_open());
        assert_eq!(
            app.tabs[0]
                .session
                .as_ref()
                .unwrap()
                .snapshot_bytes()
                .unwrap(),
            before
        );
        assert_eq!(app.tabs[0].session.as_ref().unwrap().revision(), revision);
    }
    #[test]
    fn batch_reports_each_file_and_creates_new_outputs_only() {
        let root = tempfile::tempdir().unwrap();
        let dest = root.path().join("out");
        std::fs::create_dir(&dest).unwrap();
        let bytes = mypdf_milestone0::convert::blank(300., 400.).unwrap();
        let files: Vec<_> = (0..50)
            .map(|i| root.path().join(format!("input-{i}.pdf")))
            .collect();
        let input = |i: usize| {
            if i.is_multiple_of(10) {
                b"broken PDF".as_slice()
            } else {
                &bytes
            }
        };
        for (i, path) in files.iter().enumerate() {
            std::fs::write(path, input(i)).unwrap();
        }
        let previous = dest.join("input-1-processed.pdf");
        std::fs::write(&previous, b"earlier export").unwrap();
        let mut state = State::default();
        state.prefs.recipe.numbers = true;
        let flow = studio::quick::recipe(&state.prefs.recipe);
        state.run_files(
            &egui::Context::default(),
            files.clone(),
            dest.clone(),
            move |bytes, cancel| {
                let out = flow.run(bytes, cancel)?;
                Ok((out.bytes, out.images))
            },
        );
        let mut rows = vec![];
        loop {
            match state
                .rx
                .recv_timeout(std::time::Duration::from_secs(20))
                .unwrap()
            {
                Event::Row(row) => rows.push(row),
                Event::Done => break,
                _ => panic!("unexpected preview"),
            }
        }
        assert_eq!(rows.len(), files.len());
        assert_eq!(std::fs::read(&previous).unwrap(), b"earlier export");
        assert_eq!(std::fs::read_dir(&dest).unwrap().count(), 46);
        for (i, path) in files.iter().enumerate() {
            assert_eq!(std::fs::read(path).unwrap(), input(i));
            let suffix = if i == 1 { "-2" } else { "" };
            let out = dest.join(format!("input-{i}-processed{suffix}.pdf"));
            if i.is_multiple_of(10) {
                assert!(rows[i].contains(&format!("input-{i}.pdf")));
                assert!(!out.exists());
            } else {
                assert!(rows[i].starts_with('✓'));
                let processed = std::fs::read(out).unwrap();
                assert_ne!(processed, bytes);
                assert_eq!(
                    lopdf::Document::load_mem(&processed)
                        .unwrap()
                        .get_pages()
                        .len(),
                    1
                );
            }
        }
    }

    #[test]
    fn cancelling_a_completed_batch_step_never_publishes_the_pending_copy() {
        let root = tempfile::tempdir().unwrap();
        let dest = root.path().join("out");
        std::fs::create_dir(&dest).unwrap();
        let path = root.path().join("source.pdf");
        let bytes = mypdf_milestone0::convert::blank(300., 400.).unwrap();
        std::fs::write(&path, &bytes).unwrap();
        let mut state = State::default();
        state.run_files(
            &egui::Context::default(),
            vec![path.clone(), path.clone()],
            dest.clone(),
            |bytes, cancel| {
                cancel.cancel();
                Ok((bytes, vec![]))
            },
        );
        let receive = || {
            state
                .rx
                .recv_timeout(std::time::Duration::from_secs(10))
                .unwrap()
        };
        assert!(matches!(receive(),Event::Row(row) if !row.starts_with('✓')));
        assert!(matches!(receive(), Event::Done));
        assert_eq!(std::fs::read_dir(dest).unwrap().count(), 0);
        assert_eq!(std::fs::read(path).unwrap(), bytes);
    }
}
