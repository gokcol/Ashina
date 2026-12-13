//! Paths are chosen by the user. Only bounded, immutable byte snapshots
//! cross the workflow boundary. Never persist inputs in the script catalog.
use super::*;
use mypdf_milestone0::automation::Inputs;
use zeroize::Zeroizing;

// UI hint only. Actual access always requires a resource chosen by the user.
#[derive(Default, Clone, Copy)]
pub(super) struct Requested {
    reference: bool,
    image: bool,
    password: bool,
}

impl Requested {
    pub(super) fn for_flow(flow: &Flow) -> Self {
        let mut needs = Self::default();
        for step in &flow.steps {
            let Step::Script { code } = step else {
                continue;
            };
            for name in code.split(|c: char| !c.is_alphanumeric() && c != '_') {
                match name {
                    "has_reference" | "compare_visual" | "compare_text" | "insert_pdf"
                    | "append_pdf" => needs.reference = true,
                    "has_image" | "add_image" | "replace_image" => needs.image = true,
                    "protect" => needs.password = true,
                    _ => {}
                }
            }
        }
        needs
    }
    pub(super) fn any(self) -> bool {
        self.reference || self.image || self.password
    }
}

#[derive(Default)]
pub(super) struct Resources {
    pub(super) requested: Requested,
    pub inputs: Inputs,
    reference: String,
    image: String,
    confirm: Zeroizing<String>,
    expanded: bool,
}

impl Resources {
    pub(super) fn ready(&self) -> anyhow::Result<Inputs> {
        anyhow::ensure!(
            self.inputs.password == self.confirm,
            "The two output passwords do not match."
        );
        Ok(self.inputs.clone())
    }

    fn summary(&self) -> String {
        let n = usize::from(self.inputs.reference.is_some())
            + usize::from(self.inputs.image.is_some())
            + usize::from(!self.inputs.password.is_empty());
        if n == 0 {
            "Resources".into()
        } else {
            format!("Resources · {n}")
        }
    }
}

fn password_box(ui: &mut egui::Ui, text: &mut String, label: &str) {
    let mut response = egui::TextEdit::singleline(text)
        .hint_text(label)
        .password(true)
        .char_limit(127)
        .desired_width(170.)
        .show(ui);
    response.state.clear_undoer();
    response.state.store(ui.ctx(), response.response.id);
}

impl State {
    pub(in super::super) fn resource_loaded(&mut self, is_pdf: bool, name: String, data: Vec<u8>) {
        let res = &mut self.studio.resources;
        if is_pdf {
            res.inputs.reference = Some(Arc::new(data));
            res.reference = name;
        } else {
            res.inputs.image = Some(Arc::new(data));
            res.image = name;
        }
        self.clear_result();
    }

    pub(super) fn resource_button(&mut self, ui: &mut egui::Ui) {
        let res = &mut self.studio.resources;
        if ui
            .add(ActionButton::new(Icon::Import, &res.summary()).dropdown())
            .on_hover_text(
                "Provide a reference PDF, an image or an output password for this workflow",
            )
            .clicked()
        {
            res.expanded = !res.expanded;
        }
    }

    pub(super) fn resources(&mut self, ui: &mut egui::Ui) {
        let res = &mut self.studio.resources;
        let editing = self.studio.screen == Screen::Editor;
        if editing && !res.expanded {
            return;
        }
        let mut load = None;
        panel().show(ui, |ui| {
            ui.set_width(ui.available_width());
            if editing || res.requested.reference || res.requested.image {
                ui.horizontal_wrapped(|ui| {
                    for (is_pdf, icon, label, slot, name) in [
                        (
                            true,
                            Icon::Document,
                            "Reference PDF…",
                            &mut res.inputs.reference,
                            &mut res.reference,
                        ),
                        (
                            false,
                            Icon::FieldImage,
                            "Image…",
                            &mut res.inputs.image,
                            &mut res.image,
                        ),
                    ] {
                        if !editing
                            && !(if is_pdf {
                                res.requested.reference
                            } else {
                                res.requested.image
                            })
                        {
                            continue;
                        }
                        if ui.add(ActionButton::new(icon, label)).clicked() {
                            let dialog = rfd::FileDialog::new();
                            let dialog = if is_pdf {
                                dialog.add_filter("PDF", &["pdf"])
                            } else {
                                dialog.add_filter(
                                    "Image",
                                    &["png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff", "gif"],
                                )
                            };
                            if let Some(path) = dialog.pick_file() {
                                load = Some((is_pdf, path));
                            }
                        }
                        if slot.is_some() {
                            ui.add_sized(
                                vec2(126., 24.),
                                egui::Label::new(name.as_str()).truncate(),
                            )
                            .on_hover_text(name.as_str());
                            if ui
                                .add(
                                    ActionButton::new(
                                        Icon::Close,
                                        if is_pdf {
                                            "Clear reference"
                                        } else {
                                            "Clear image"
                                        },
                                    )
                                    .compact(),
                                )
                                .clicked()
                            {
                                *slot = None;
                                name.clear();
                            }
                        }
                    }
                });
            }
            if editing || res.requested.password {
                ui.horizontal_wrapped(|ui| {
                    ui.strong("Output password");
                    password_box(ui, &mut res.inputs.password, "New password");
                    password_box(ui, &mut res.confirm, "Confirm password");
                    if ui.button("Clear").clicked() {
                        res.inputs.password = Default::default();
                        res.confirm = Default::default();
                    }
                });
            }
            if editing {
                ui.weak(
                    "Use doc.protect() to encrypt the result. Resources stay out of saved scripts.",
                );
            } else if self.studio.files.len() > 1 {
                ui.weak("These settings apply to all selected PDFs.");
            }
        });
        if let Some((is_pdf, path)) = load {
            self.job(ui.ctx(), "Reading resource…", move |cancel| {
                let name = path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                let bytes = read_bounded(
                    &path,
                    if is_pdf {
                        viewer::MAX_FILE_BYTES
                    } else {
                        32 * 1024 * 1024
                    },
                )?;
                cancel.check()?;
                if is_pdf {
                    mypdf_milestone0::content::editable(&bytes)?;
                } else {
                    mypdf_milestone0::content::decode_image(&bytes)?;
                }
                Ok(Event::Resource(is_pdf, name, bytes))
            });
        }
    }

    pub(super) fn export_images(&mut self, ui: &mut egui::Ui) {
        let Some(preview) = &self.preview else { return };
        let n = preview.images.len();
        if n > 0
            && ui
                .add(ActionButton::new(
                    Icon::Export,
                    &format!("Export PNGs ({n})…"),
                ))
                .clicked()
            && let Some(folder) = rfd::FileDialog::new()
                .set_title("Save extracted PNGs in a new subfolder")
                .pick_folder()
        {
            let images = preview.images.clone();
            self.job(ui.ctx(), "Exporting images…", move |cancel| {
                cancel.check()?;
                Ok(Event::SavedCopy(save_images(&folder, "Ashina", &images)?))
            });
        }
    }
}

pub(in super::super) fn save_images(
    folder: &Path,
    stem: &str,
    images: &[Vec<u8>],
) -> anyhow::Result<PathBuf> {
    // Atomic directory creation avoids reusing existing folders or symlinks.
    for n in 1..=1000 {
        let suffix = if n == 1 {
            String::new()
        } else {
            format!("-{n}")
        };
        let path = folder.join(format!("{stem}-images{suffix}"));
        match std::fs::create_dir(&path) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err.into()),
        }
        for (i, bytes) in images.iter().enumerate() {
            mypdf_milestone0::write_new(&path.join(format!("image-{:02}.png", i + 1)), bytes)?;
        }
        return Ok(path);
    }
    anyhow::bail!("Too many image folders with the same name")
}

#[test]
fn png_export_uses_new_directories_and_does_not_replace_files() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let first = save_images(dir.path(), "Review", &[vec![1], vec![2]])?;
    let next = save_images(dir.path(), "Review", &[vec![3]])?;
    assert_ne!(first, next);
    assert_eq!(std::fs::read(first.join("image-01.png"))?, [1]);
    assert_eq!(std::fs::read(first.join("image-02.png"))?, [2]);
    assert_eq!(std::fs::read(next.join("image-01.png"))?, [3]);
    Ok(())
}
