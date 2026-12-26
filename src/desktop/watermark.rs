//! The Watermark dialog: text or a picture, its look, angle and pages, with a
//! preview of the page; and removing watermarks again.
use super::*;
use mypdf_milestone0::watermark::{Mark, PRESETS, Watermark};

/// Colours that suit watermarks.
const COLORS: [([f32; 3], &str); 4] = [
    ([0.75, 0.12, 0.12], "Red"),
    ([0.45, 0.47, 0.5], "Gray"),
    ([0.12, 0.3, 0.7], "Blue"),
    ([0.08, 0.08, 0.1], "Black"),
];

pub(super) struct Draft {
    tab: u64,
    revision: u64,
    text_mode: bool,
    text: String,
    color: [f32; 3],
    fit: bool,
    size: f32,
    /// A chosen picture: its name, bytes and preview.
    picture: Option<(String, Vec<u8>, Option<TextureHandle>, f32)>,
    width: f32,
    opacity: f32,
    angle: f32,
    behind: bool,
    all_pages: bool,
    from: usize,
    to: usize,
    preview: usize,
    layer: Option<PageLayer>,
    /// Pages that already carry an Ashina watermark.
    existing: usize,
    error: Option<String>,
}
impl Draft {
    fn watermark(&self) -> Result<Watermark, String> {
        let mark = if self.text_mode {
            Mark::Text {
                text: self.text.trim().to_owned(),
                color: self.color,
                font: None,
            }
        } else {
            let (_, bytes, _, _) = self.picture.as_ref().ok_or("Choose a picture first")?;
            Mark::Image {
                bytes: bytes.clone(),
                width: self.width,
            }
        };
        Ok(Watermark {
            mark,
            size: if self.fit { 0. } else { self.size },
            opacity: self.opacity,
            angle: self.angle,
            behind: self.behind,
            pages: (!self.all_pages)
                .then(|| (self.from.saturating_sub(1), self.to.saturating_sub(1))),
        })
    }
}

impl Viewer {
    pub(super) fn open_watermark(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let Some(session) = tab.session.as_ref().filter(|s| s.editable) else {
            self.status = Some(("This document cannot be changed here.".into(), true));
            return;
        };
        let existing = mypdf_milestone0::watermark::count(&session.source).unwrap_or(0);
        self.watermark = Some(Draft {
            tab: tab.id,
            revision: session.revision(),
            text_mode: true,
            text: PRESETS[0].into(),
            color: COLORS[0].0,
            fit: true,
            size: 72.,
            picture: None,
            width: 0.5,
            opacity: 0.25,
            angle: 45.,
            behind: false,
            all_pages: true,
            from: 1,
            to: tab.pages.len().max(1),
            preview: tab.page,
            layer: None,
            existing,
            error: None,
        });
    }

    pub(super) fn watermark_dialog(&mut self, ctx: &egui::Context) {
        let Some(draft) = &mut self.watermark else {
            return;
        };
        // Opening a file from Finder or Explorer can change tabs even while
        // the dialog is open. Never apply a preview to a different document.
        let Some(tab) = self.tabs.get(self.active).filter(|tab| {
            tab.id == draft.tab
                && tab
                    .session
                    .as_ref()
                    .is_some_and(|session| session.editable && session.revision() == draft.revision)
        }) else {
            self.watermark = None;
            return;
        };
        let count = tab.pages.len().max(1);
        let mut apply = false;
        let mut remove = false;
        let mut cancel = false;
        let mut choose = false;
        let mut focus = false;
        let modal = egui::Modal::new(egui::Id::new("watermark_dialog"))
            .backdrop_color(Color32::from_black_alpha(64))
            .frame(ui::modal_frame())
            .show(ctx, |ui| {
                ui.set_width(620.);
                ui::modal_close(ui, true);
                // Slider tracks stand out from the dialog's own background.
                ui.visuals_mut().widgets.inactive.bg_fill = theme::track();
                ui::title(ui, "Watermark", 17.);
                let hint = if draft.existing > 0 {
                    "Apply adds another watermark. To change the existing one, remove it first."
                } else {
                    "Add text or a picture across the middle of each page."
                };
                ui.label(RichText::new(hint).size(12.5).color(theme::muted()));
                ui.add_space(8.);
                ui::dialog_scroll(ui, "watermark_options", 630., 200., |ui| {
                    ui.horizontal_top(|ui| {
                        let (frame, painter) = ui
                            .vertical(|ui| {
                                ui.set_width(250.);
                                let (frame, _) =
                                    ui.allocate_exact_size(vec2(250., 300.), egui::Sense::hover());
                                ui.horizontal(|ui| {
                                    if ui
                                        .add_enabled(
                                            draft.preview > 0,
                                            ActionButton::new(Icon::Left, "Previous page")
                                                .compact(),
                                        )
                                        .clicked()
                                    {
                                        draft.preview -= 1;
                                    }
                                    ui.label(
                                        RichText::new(format!(
                                            "Page {} of {count}",
                                            draft.preview + 1
                                        ))
                                        .size(11.5)
                                        .color(theme::muted()),
                                    );
                                    if ui
                                        .add_enabled(
                                            draft.preview + 1 < count,
                                            ActionButton::new(Icon::Right, "Next page").compact(),
                                        )
                                        .clicked()
                                    {
                                        draft.preview += 1;
                                    }
                                });
                                (frame, ui.painter_at(frame))
                            })
                            .inner;
                        ui.add_space(12.);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 9.;
                            let current = if draft.text_mode { 0 } else { 1 };
                            if let Some(i) = ui::segmented(ui, &["Text", "Picture"], current) {
                                draft.text_mode = i == 0;
                            }
                            if draft.text_mode {
                                focus |= ui
                                    .add(
                                        egui::TextEdit::singleline(&mut draft.text)
                                            .margin(ui::FIELD_MARGIN)
                                            .desired_width(f32::INFINITY)
                                            .char_limit(200),
                                    )
                                    .has_focus();
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(6., 6.);
                                    for preset in PRESETS {
                                        if ui
                                            .selectable_label(draft.text == preset, preset)
                                            .clicked()
                                        {
                                            draft.text = preset.into();
                                        }
                                    }
                                });
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Color").color(theme::muted()));
                                    for (color, name) in COLORS {
                                        let (r, response) = ui.allocate_exact_size(
                                            vec2(22., 22.),
                                            egui::Sense::click(),
                                        );
                                        let fill = Color32::from_rgb(
                                            (color[0] * 255.) as u8,
                                            (color[1] * 255.) as u8,
                                            (color[2] * 255.) as u8,
                                        );
                                        ui.painter().circle_filled(r.center(), 9., fill);
                                        if draft.color == color {
                                            ui.painter().circle_stroke(
                                                r.center(),
                                                11.,
                                                Stroke::new(2., theme::accent()),
                                            );
                                        }
                                        if response.on_hover_text(name).clicked() {
                                            draft.color = color;
                                        }
                                    }
                                    ui::color_swatch_sized(
                                        ui,
                                        &mut draft.color,
                                        "Custom color",
                                        vec2(22., 22.),
                                    );
                                });
                                ui.horizontal(|ui| {
                                    ui.checkbox(&mut draft.fit, "Fit across the page");
                                    if !draft.fit {
                                        ui::numeric_value(
                                            ui,
                                            egui::DragValue::new(&mut draft.size)
                                                .range(6.0..=300.0)
                                                .suffix(" pt"),
                                        );
                                    }
                                });
                            } else {
                                ui.horizontal(|ui| {
                                    choose = ui
                                        .add(ActionButton::new(Icon::Import, "Choose picture…"))
                                        .clicked();
                                    if let Some((name, ..)) = &draft.picture {
                                        ui.label(
                                            RichText::new(name).size(12.).color(theme::muted()),
                                        );
                                    }
                                });
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Width").color(theme::muted()));
                                    let mut percent = draft.width * 100.;
                                    if ui::numeric_slider(
                                        ui,
                                        egui::Slider::new(&mut percent, 10.0..=100.0)
                                            .suffix(" % of the page"),
                                    )
                                    .changed()
                                    {
                                        draft.width = percent / 100.;
                                    }
                                });
                            }
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Opacity").color(theme::muted()));
                                let mut percent = draft.opacity * 100.;
                                if ui::numeric_slider(
                                    ui,
                                    egui::Slider::new(&mut percent, 5.0..=100.0).suffix(" %"),
                                )
                                .changed()
                                {
                                    draft.opacity = percent / 100.;
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Angle").color(theme::muted()));
                                let angles = [45., 0., 90., -45.];
                                let current = angles
                                    .iter()
                                    .position(|a| *a == draft.angle)
                                    .unwrap_or(usize::MAX);
                                if let Some(i) =
                                    ui::segmented(ui, &["45°", "0°", "90°", "−45°"], current)
                                {
                                    draft.angle = angles[i];
                                }
                                ui::numeric_value(
                                    ui,
                                    egui::DragValue::new(&mut draft.angle)
                                        .range(-180.0..=180.0)
                                        .suffix("°"),
                                );
                            });
                            let current = if draft.behind { 1 } else { 0 };
                            if let Some(i) = ui::segmented(
                                ui,
                                &["In front of the page", "Behind the page"],
                                current,
                            ) && i != current
                            {
                                draft.behind = i == 1;
                                ctx.request_discard(
                                    "Update watermark position and selected segment together",
                                );
                            }
                            ui.label(
                                RichText::new(
                                    "Scans and opaque images hide watermarks placed behind them.",
                                )
                                .size(11.5)
                                .color(theme::muted()),
                            );
                            ui.horizontal(|ui| {
                                ui.checkbox(&mut draft.all_pages, "All pages");
                                if !draft.all_pages {
                                    ui.label(RichText::new("Pages").color(theme::muted()));
                                    ui::numeric_value(
                                        ui,
                                        egui::DragValue::new(&mut draft.from).range(1..=count),
                                    );
                                    ui.label("to");
                                    ui::numeric_value(
                                        ui,
                                        egui::DragValue::new(&mut draft.to).range(1..=count),
                                    );
                                    draft.to = draft.to.max(draft.from);
                                }
                            });
                            if let Some(e) = &draft.error {
                                ui::callout(ui, ui::Tone::Danger, e);
                            }
                        });
                        // Paint after reading the controls so the preview follows this frame's edits.
                        preview(&painter, frame, tab, draft);
                    });
                });
                ui.add_space(12.);
                ui.horizontal(|ui| {
                    if draft.existing > 0 {
                        remove = ui
                            .add(
                                ActionButton::new(Icon::Trash, "Remove watermarks")
                                    .tint(theme::danger()),
                            )
                            .on_hover_text(format!(
                                "Remove the watermarks Ashina added on {} page{}",
                                draft.existing,
                                if draft.existing == 1 { "" } else { "s" }
                            ))
                            .clicked();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.allocate_ui(vec2(120., 32.), |ui| {
                            apply =
                                ui::dialog_button(ui, "Apply", ui::DialogTone::Primary).clicked();
                        });
                        ui.allocate_ui(vec2(120., 32.), |ui| {
                            cancel = ui::dialog_button(ui, "Cancel", ui::DialogTone::Secondary)
                                .clicked();
                        });
                    });
                });
            });
        self.editor.text_editing |= focus;
        if ui::cancelled(&modal) {
            cancel = true;
        }
        if choose
            && let Some(path) = self.native_pick(
                rfd::FileDialog::new()
                    .set_title("Choose a watermark picture")
                    .add_filter("Pictures", &["png", "jpg", "jpeg"]),
            )
        {
            let picked = mypdf_milestone0::convert::read_bounded(&path, 32 * 1024 * 1024).and_then(
                |bytes| {
                    let image = mypdf_milestone0::content::decode_image(&bytes)?;
                    Ok((bytes, image))
                },
            );
            let draft = self.watermark.as_mut().unwrap();
            match picked {
                Ok((bytes, image)) => {
                    let aspect = image.width() as f32 / image.height().max(1) as f32;
                    let small =
                        image::imageops::thumbnail(&image, 256, (256. / aspect).max(1.) as u32);
                    let texture = ctx.load_texture(
                        "watermark_picture",
                        egui::ColorImage::from_rgba_unmultiplied(
                            [small.width() as usize, small.height() as usize],
                            &small,
                        ),
                        egui::TextureOptions::LINEAR,
                    );
                    let name = path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    draft.picture = Some((name, bytes, Some(texture), aspect));
                    draft.error = None;
                }
                Err(e) => draft.error = Some(format!("{e:#}")),
            }
        }
        if remove {
            self.watermark = None;
            self.content_change(ctx, content::Edit::RemoveWatermarks);
        } else if apply {
            let draft = self.watermark.as_mut().unwrap();
            match draft.watermark() {
                Ok(watermark) => {
                    self.watermark = None;
                    self.content_change(ctx, content::Edit::Watermark(watermark));
                }
                Err(e) => draft.error = Some(e),
            }
        } else if cancel {
            self.watermark = None;
        }
    }
}

/// One transparent page, reused for both positions and all style changes.
/// Dropping the dialog or changing pages also drops any pending reply.
struct PageLayer {
    key: RasterKey,
    reply: mpsc::Receiver<egui::ColorImage>,
    texture: Option<TextureHandle>,
}

fn preview(painter: &egui::Painter, frame: Rect, tab: &Tab, draft: &mut Draft) {
    let page = draft.preview.min(tab.pages.len().saturating_sub(1));
    let Some(size) = tab.pages.get(page).copied() else {
        return;
    };
    let factor = (frame.width() / size.width).min(frame.height() / size.height);
    let rect = Rect::from_center_size(frame.center(), vec2(size.width, size.height) * factor);
    ui::shadow(painter, rect, 4, 1);
    painter.rect_filled(rect, 2., Color32::WHITE);
    let ctx = painter.ctx();
    let key = viewer::raster_key(page, size, factor * ctx.pixels_per_point(), true);
    if draft.layer.as_ref().is_none_or(|layer| layer.key != key) {
        draft.layer = tab.worker.request_layer(key).map(|reply| PageLayer {
            key,
            reply,
            texture: None,
        });
    }
    if let Some(layer) = &mut draft.layer
        && layer.texture.is_none()
    {
        match layer.reply.try_recv() {
            Ok(image) => {
                layer.texture =
                    Some(ctx.load_texture("watermark_page", image, egui::TextureOptions::LINEAR));
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => {
                painter.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "Preview unavailable",
                    FontId::proportional(12.),
                    Color32::DARK_GRAY,
                );
                return;
            }
        }
    }
    let Some(texture) = draft
        .layer
        .as_ref()
        .and_then(|layer| layer.texture.as_ref())
    else {
        ctx.request_repaint_after(std::time::Duration::from_millis(25));
        return;
    };
    // Bare paper shows either position. Opaque ink (including white) covers a back mark.
    let shown = draft.all_pages || (draft.from..=draft.to).contains(&(page + 1));
    if shown && draft.behind {
        paint_mark(painter, rect, size, factor, draft);
    }
    painter.image(
        texture.id(),
        rect,
        Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
        Color32::WHITE,
    );
    if shown && !draft.behind {
        paint_mark(painter, rect, size, factor, draft);
    }
}

fn paint_mark(painter: &egui::Painter, rect: Rect, size: PageSize, factor: f32, draft: &Draft) {
    let alpha = (draft.opacity * 255.) as u8;
    // egui turns clockwise; the watermark angle is counterclockwise.
    let rot = egui::emath::Rot2::from_angle(-draft.angle.to_radians());
    let painter = painter.with_clip_rect(rect);
    if draft.text_mode {
        if draft.text.trim().is_empty() {
            return;
        }
        let mut galley = painter.layout_no_wrap(
            draft.text.trim().to_owned(),
            FontId::proportional(100.),
            Color32::WHITE,
        );
        let size_pt = if draft.fit {
            let (sin, cos) = draft.angle.to_radians().sin_cos();
            let reach = match (cos.abs() < 1e-3, sin.abs() < 1e-3) {
                (true, _) => size.height,
                (_, true) => size.width,
                _ => (size.width / cos.abs()).min(size.height / sin.abs()),
            };
            let per_point = galley.size().x / 100.;
            (0.8 * reach / per_point.max(1e-3))
                .min(0.3 * size.width.min(size.height))
                .clamp(6., 300.)
        } else {
            draft.size
        };
        let color = Color32::from_rgba_unmultiplied(
            (draft.color[0] * 255.) as u8,
            (draft.color[1] * 255.) as u8,
            (draft.color[2] * 255.) as u8,
            alpha,
        );
        galley = painter.layout_no_wrap(
            draft.text.trim().to_owned(),
            FontId::proportional((size_pt * factor).max(1.)),
            color,
        );
        let half = galley.size() / 2.;
        let pos = rect.center() - rot * half;
        painter.add(egui::epaint::TextShape::new(pos, galley, color).with_angle(rot.angle()));
    } else if let Some((_, _, Some(texture), aspect)) = &draft.picture {
        let w = rect.width() * draft.width;
        let h = w / aspect;
        let mut mesh = egui::Mesh::with_texture(texture.id());
        mesh.add_rect_with_uv(
            Rect::from_center_size(rect.center(), vec2(w, h)),
            Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
            Color32::from_white_alpha(alpha),
        );
        mesh.rotate(rot, rect.center());
        painter.add(mesh);
    }
}

#[cfg(test)]
impl Viewer {
    pub(super) fn watermark_preview_pending(&self) -> bool {
        self.watermark.as_ref().is_some_and(|draft| {
            draft
                .layer
                .as_ref()
                .is_none_or(|layer| layer.texture.is_none())
        })
    }

    /// Visual QA: the Watermark dialog over the first page.
    pub(super) fn preview_watermark(&mut self) {
        self.open_watermark();
        if let Some(draft) = &mut self.watermark {
            draft.text = "DRAFT".into();
            draft.existing = 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{click_event, test_button_center};
    use super::*;
    use eframe::App;

    #[test]
    fn watermark_switches_layers_without_moving_the_controls_or_reloading_the_page() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        let font = mypdf_milestone0::document::default_font().unwrap();
        app.open_memory(
            "Report.pdf".into(),
            mypdf_milestone0::document::fixture(&font).unwrap(),
            &ctx,
        );
        let frame = |app: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1024., 768.))),
                    events,
                    ..Default::default()
                },
                |ctx| app.update(ctx, &mut eframe::Frame::_new_kittest()),
            )
        };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while app.tabs[0].session.is_none() {
            assert!(std::time::Instant::now() < deadline);
            frame(&mut app, vec![]);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        app.open_watermark();
        let loaded = loop {
            assert!(std::time::Instant::now() < deadline);
            let out = frame(&mut app, vec![]);
            if !app.watermark_preview_pending() {
                break out;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        let draft = app.watermark.as_mut().unwrap();
        let page = draft.layer.as_ref().unwrap().texture.as_ref().unwrap().id();
        let delta = &loaded
            .textures_delta
            .set
            .iter()
            .find(|(id, _)| *id == page)
            .unwrap()
            .1;
        let egui::ImageData::Color(image) = &delta.image;
        assert!(image.pixels.iter().any(|p| p.a() == 0), "bare paper");
        assert!(image.pixels.iter().any(|p| p.a() == 255), "printed ink");
        draft.text = "Layer test".into();
        let texture = ctx.load_texture(
            "stamp",
            egui::ColorImage::filled([4, 4], Color32::RED),
            Default::default(),
        );
        let picture = texture.id();
        draft.picture = Some(("stamp.png".into(), vec![], Some(texture), 1.));
        for text_mode in [true, false] {
            app.watermark.as_mut().unwrap().text_mode = text_mode;
            for _ in 0..4 {
                frame(&mut app, vec![]);
            }
            let initial = frame(&mut app, vec![]);
            let front = test_button_center(&initial, "In front of the page");
            let back = test_button_center(&initial, "Behind the page");
            let apply = test_button_center(&initial, "Apply");
            for at in [back, front, back, front] {
                frame(&mut app, click_event(at, true));
                let clicked = frame(&mut app, click_event(at, false));
                assert_eq!(app.watermark.as_ref().unwrap().behind, at == back);
                for out in [clicked, frame(&mut app, vec![])] {
                    assert_eq!(test_button_center(&out, "Behind the page"), back);
                    assert_eq!(test_button_center(&out, "Apply"), apply);
                    let page_at = out.shapes.iter().position(|s| {
                        matches!(&s.shape, egui::Shape::Mesh(mesh) if mesh.texture_id == page)
                    }).expect("same page texture, even on the click frame");
                    let mark_at = out
                        .shapes
                        .iter()
                        .position(|s| match &s.shape {
                            egui::Shape::Text(t) => {
                                text_mode && t.galley.text() == "Layer test" && t.angle != 0.
                            }
                            egui::Shape::Mesh(mesh) => !text_mode && mesh.texture_id == picture,
                            _ => false,
                        })
                        .expect("watermark remains visible");
                    assert_eq!(mark_at < page_at, at == back);
                }
            }
        }
        // A second PDF can have exactly the same page size and render key.
        let original = app.tabs[app.active].id;
        app.open_memory(
            "Other.pdf".into(),
            mypdf_milestone0::document::fixture(&font).unwrap(),
            &ctx,
        );
        frame(&mut app, vec![]);
        assert_ne!(app.tabs[app.active].id, original);
        assert!(
            app.watermark.is_none(),
            "dismiss the previous PDF's preview"
        );
    }

    #[test]
    fn the_dialog_adds_a_watermark_and_removes_it() {
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        let font = mypdf_milestone0::document::default_font().unwrap();
        app.open_memory(
            PathBuf::from("Report.pdf"),
            mypdf_milestone0::document::fixture(&font).unwrap(),
            &ctx,
        );
        let frame = |app: &mut Viewer| {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1200., 900.))),
                    ..Default::default()
                },
                |ctx| app.update(ctx, &mut eframe::Frame::_new_kittest()),
            );
        };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        let until = |app: &mut Viewer, ready: &dyn Fn(&Viewer) -> bool| {
            while !ready(app) {
                assert!(std::time::Instant::now() < deadline, "{:?}", app.status);
                frame(app);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        };
        until(&mut app, &|a| {
            a.tabs[0].session.as_ref().is_some_and(|s| s.editable)
        });
        app.open_watermark();
        frame(&mut app);
        let draft = app.watermark.as_mut().expect("the dialog is open");
        assert_eq!(draft.existing, 0);
        // Only the second page, as a picture-free DRAFT at 30 %.
        draft.text = "DRAFT".into();
        draft.opacity = 0.3;
        draft.all_pages = false;
        draft.from = 2;
        draft.to = 2;
        let watermark = draft.watermark().unwrap();
        assert_eq!(watermark.pages, Some((1, 1)));
        app.watermark = None;
        app.content_change(&ctx, content::Edit::Watermark(watermark));
        until(&mut app, &|a| {
            !a.content.busy && a.tabs[0].session.as_ref().unwrap().revision() > 0
        });
        assert!(
            app.status
                .as_ref()
                .is_some_and(|(m, e)| !e && m.starts_with("Watermark added to 1 page")),
            "{:?}",
            app.status
        );
        let source = app.tabs[0].session.as_ref().unwrap().source.clone();
        assert_eq!(mypdf_milestone0::watermark::count(&source).unwrap(), 1);
        // Opening the dialog again offers to remove it.
        until(&mut app, &|a| {
            a.tabs[0].session.as_ref().is_some_and(|s| s.editable)
        });
        app.open_watermark();
        assert_eq!(app.watermark.as_ref().unwrap().existing, 1);
        app.watermark = None;
        app.content_change(&ctx, content::Edit::RemoveWatermarks);
        until(&mut app, &|a| {
            !a.content.busy && a.tabs[0].session.as_ref().unwrap().revision() > 1
        });
        let source = app.tabs[0].session.as_ref().unwrap().source.clone();
        assert_eq!(mypdf_milestone0::watermark::count(&source).unwrap(), 0);
        // A picture is needed before a picture watermark.
        until(&mut app, &|a| {
            a.tabs[0].session.as_ref().is_some_and(|s| s.editable)
        });
        app.open_watermark();
        let draft = app.watermark.as_mut().unwrap();
        draft.text_mode = false;
        assert!(draft.watermark().is_err());
    }
}
