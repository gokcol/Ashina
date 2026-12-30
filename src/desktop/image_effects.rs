use super::*;
use mypdf_milestone0::image_effects::{self, RasterOptions, RasterPreview};

struct Source {
    png: Arc<Vec<u8>>,
    preview: RasterPreview,
}

enum Load {
    Loading(mpsc::Receiver<Result<Source, String>>),
    Ready(Source),
    Failed(String),
}

/// Keep a single shared PNG for the adjustment session, never a hidden copy
/// in the edited PDF. Successful saves retire the corresponding recipes.
#[derive(Clone)]
pub(super) struct Adjustment {
    original: String,
    png: Arc<Vec<u8>>,
    options: RasterOptions,
    revision: u64,
}

#[derive(Default)]
pub(super) struct Adjustments(HashMap<u64, HashMap<String, Adjustment>>);

impl Adjustments {
    pub fn saved(&mut self, tab: u64, revision: u64) {
        if let Some(images) = self.0.get_mut(&tab) {
            images.retain(|_, item| item.revision > revision);
            if images.is_empty() {
                self.0.remove(&tab);
            }
        }
    }

    pub fn record(&mut self, change: Applied, revision: u64) {
        if change.options != RasterOptions::default() {
            self.0.entry(change.key.0).or_default().insert(
                change.replacement,
                Adjustment {
                    original: change.resource,
                    png: change.png,
                    options: change.options,
                    revision,
                },
            );
        }
    }

    pub fn get(&self, tab: u64, name: &str) -> Option<&Adjustment> {
        self.0.get(&tab)?.get(name)
    }
}

#[derive(Clone)]
pub(super) struct Applied {
    pub key: Key,
    pub index: usize,
    pub options: RasterOptions,
    resource: String,
    replacement: String,
    png: Arc<Vec<u8>>,
}

#[derive(Clone)]
pub(in crate::desktop) struct Apply {
    pub(super) change: Applied,
}

impl Apply {
    pub(super) fn write(self, pdf: &[u8]) -> anyhow::Result<(Vec<u8>, Applied)> {
        let change = self.change;
        let reset = change.options == RasterOptions::default();
        let png = if reset {
            change.png.as_ref().clone()
        } else {
            image_effects::raster(&change.png, change.options)?
        };
        let edit = content::ImageEdit::Appearance {
            original: change.resource.clone(),
            replacement: if reset && !change.resource.contains(char::REPLACEMENT_CHARACTER) {
                change.resource.clone()
            } else {
                change.replacement.clone()
            },
            png: Some(png),
        };
        let bytes = content::edit_image(pdf, change.key.2 as u32 + 1, change.index, &edit)?;
        Ok((bytes, change))
    }
}

pub(super) struct EmbeddedEffects {
    pub key: (Key, usize),
    source: Load,
    resource: String,
    max_border: u32,
    options: RasterOptions,
    applied: RasterOptions,
    applied_revision: u64,
    preview: Option<(RasterOptions, TextureHandle)>,
}

impl EmbeddedEffects {
    pub fn new(
        ctx: &egui::Context,
        key: Key,
        image: &content::ImageObject,
        pdf: Arc<[u8]>,
        previous: Option<&Adjustment>,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let wake = ctx.clone();
        let (resource, applied, applied_revision) = match previous {
            Some(a) => (a.original.clone(), a.options, a.revision),
            None => (image.name.clone(), RasterOptions::default(), key.1),
        };
        let selected = image.clone();
        let previous = previous.map(|a| a.png.clone());
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(|| -> anyhow::Result<Source> {
                let png = match previous {
                    Some(png) => png,
                    None => Arc::new(content::image_resource_png(
                        &pdf,
                        key.2 as u32 + 1,
                        &selected,
                    )?),
                };
                let preview = RasterPreview::new(&png)?;
                Ok(Source { png, preview })
            })
            .map_err(|_| "Could not process this image".to_owned())
            .and_then(|r| r.map_err(|e| e.to_string()));
            if tx.send(result).is_ok() {
                wake.request_repaint();
            }
        });
        let [w, h] = image.pixels;
        Self {
            key: (key, image.index),
            source: Load::Loading(rx),
            resource,
            max_border: (w.min(h) / 2).clamp(0, 100) as u32,
            options: applied,
            applied,
            applied_revision,
            preview: None,
        }
    }

    // The original is the baseline for all edits of this image. Only a
    // successful PDF commit advances the last-applied settings.
    pub fn committed(&mut self, revision: u64, options: RasterOptions) {
        let ((_, current, _), _) = &mut self.key;
        *current = revision;
        self.applied = options;
        self.applied_revision = revision;
    }

    pub fn saved_by(&self, tab: u64, revision: u64) -> bool {
        (self.key.0).0 == tab && self.applied_revision <= revision
    }

    fn refresh(&mut self, ctx: &egui::Context, options: RasterOptions) {
        if let Load::Loading(rx) = &self.source {
            self.source = match rx.try_recv() {
                Ok(Ok(source)) => Load::Ready(source),
                Ok(Err(error)) => Load::Failed(error),
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Load::Failed("Could not read this image".into())
                }
            };
        }
        if let Load::Ready(source) = &mut self.source
            && self
                .preview
                .as_ref()
                .is_none_or(|(last, _)| *last != options)
        {
            let image = match source.preview.render(options) {
                Ok(image) => image,
                Err(e) => {
                    self.preview = None;
                    self.source = Load::Failed(e.to_string());
                    return;
                }
            };
            let pixels = egui::ColorImage::from_rgba_premultiplied(
                [image.width() as usize, image.height() as usize],
                image.as_raw(),
            );
            if let Some((last, texture)) = &mut self.preview {
                texture.set(pixels, egui::TextureOptions::LINEAR);
                *last = options;
            } else {
                self.preview = Some((
                    options,
                    ctx.load_texture(
                        "embedded_image_effects",
                        pixels,
                        egui::TextureOptions::LINEAR,
                    ),
                ));
            }
        }
    }

    pub fn panel(&mut self, ui: &mut egui::Ui) -> Option<Apply> {
        ui::caption(ui, "Image appearance");
        let (rect, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), 130.), egui::Sense::hover());
        ui::numeric_slider(
            ui,
            egui::Slider::new(&mut self.options.opacity, 0.0..=1.)
                .step_by(0.01)
                .fixed_decimals(2)
                .text("Opacity"),
        );
        ui::numeric_slider(
            ui,
            egui::Slider::new(&mut self.options.blur, 0.0..=32.)
                .step_by(0.5)
                .fixed_decimals(1)
                .text("Blur · px"),
        );
        ui::numeric_slider(
            ui,
            egui::Slider::new(&mut self.options.border, 0..=self.max_border).text("Border · px"),
        );
        ui.horizontal(|ui| {
            ui.add_enabled_ui(self.options.border > 0, |ui| {
                ui.label("Border color");
                ui::color_swatch_srgb(ui, &mut self.options.color, "Border color");
            });
        });

        // Paint after reading this frame's controls. The preview and the Apply
        // button always refer to exactly the same settings.
        let options = self.options.effective();
        self.refresh(ui.ctx(), options);
        match &self.source {
            Load::Loading(_) => egui::Spinner::new()
                .paint_at(ui, Rect::from_center_size(rect.center(), vec2(22., 22.))),
            Load::Failed(message) => {
                ui.colored_label(theme::danger(), message);
                return None;
            }
            Load::Ready(_) => {
                if let Some((_, texture)) = &self.preview {
                    paint_preview(ui, rect, texture);
                }
            }
        }
        ui.weak(if options.opacity == 0. {
            "Invisible at 0%. Raise opacity before saving to keep the image visible."
        } else {
            "Apply to update the page. You can adjust the image again until you save."
        });
        if ui
            .add_enabled(
                self.applied != options && self.preview.is_some(),
                ActionButton::new(Icon::Check, "Apply image appearance"),
            )
            .clicked()
            && let Load::Ready(source) = &self.source
        {
            return Some(Apply {
                change: Applied {
                    key: self.key.0,
                    index: self.key.1,
                    options,
                    resource: self.resource.clone(),
                    png: source.png.clone(),
                    // A fresh PDF resource name distinguishes even two versions
                    // of the same image on opposite sides of Undo.
                    replacement: format!("AshinaIm{:016x}", rand::random::<u64>()),
                },
            });
        }
        None
    }
}

fn paint_preview(ui: &egui::Ui, rect: Rect, texture: &TextureHandle) {
    let painter = ui.painter().with_clip_rect(rect);
    for y in 0..11 {
        for x in 0..32 {
            painter.rect_filled(
                Rect::from_min_size(
                    rect.min + vec2(x as f32 * 12., y as f32 * 12.),
                    vec2(12., 12.),
                ),
                0.,
                if (x + y) % 2 == 0 {
                    Color32::from_gray(220)
                } else {
                    Color32::WHITE
                },
            );
        }
    }
    let scale = (rect.width() / texture.size_vec2().x).min(rect.height() / texture.size_vec2().y);
    painter.image(
        texture.id(),
        Rect::from_center_size(rect.center(), texture.size_vec2() * scale),
        Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
        Color32::WHITE,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saving_only_finishes_adjustments_in_the_saved_tab_and_revision() {
        let mut adjustments = Adjustments::default();
        for (tab, page, revision, name, opacity) in [
            (1, 0, 1, "first", 0.),
            (1, 1, 2, "second", 0.8),
            (1, 0, 3, "later", 0.4),
            (2, 0, 1, "first", 0.5),
        ] {
            adjustments.record(
                Applied {
                    key: (tab, revision - 1, page),
                    index: 0,
                    options: RasterOptions {
                        opacity,
                        ..Default::default()
                    },
                    resource: "Im0".into(),
                    png: Arc::new(vec![]),
                    replacement: name.into(),
                },
                revision,
            );
        }
        assert_eq!(adjustments.get(1, "first").unwrap().options.opacity, 0.);
        assert_eq!(adjustments.get(1, "second").unwrap().options.opacity, 0.8);
        adjustments.saved(1, 2);
        assert!(adjustments.get(1, "first").is_none());
        assert!(adjustments.get(1, "second").is_none());
        assert_eq!(adjustments.get(1, "later").unwrap().options.opacity, 0.4);
        assert_eq!(adjustments.get(2, "first").unwrap().options.opacity, 0.5);
    }
}
