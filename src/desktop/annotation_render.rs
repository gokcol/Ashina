//! Page text keeps its document layout when the view is reduced. UI font
//! hinting must not change line breaks or spacing as the page is zoomed out.
use super::*;
use mypdf_milestone0::annotations::{Annotation, Primitive};

pub(super) fn font_family(style: &mypdf_milestone0::annotations::Style) -> egui::FontFamily {
    style.font.as_ref().and_then(|f| f.resolve()).map_or_else(
        || egui::FontFamily::Name("annotation".into()),
        |f| egui::FontFamily::Name(f.ui_name().into()),
    )
}

pub(super) fn text_resolution(scale: f32) -> f32 {
    scale.max(1.)
}

pub(super) fn layer_layout(
    ctx: &egui::Context,
    a: &Annotation,
    text: &str,
    scale: f32,
) -> Arc<egui::Galley> {
    use mypdf_milestone0::text_style::{self, Alignment};
    let layer = a.object.text.as_ref().unwrap();
    let source = a.kind.text().unwrap_or_default();
    let spans = mypdf_milestone0::rich_text::edited(source, text, &layer.local_spans(&a.style));
    let mut job = egui::text::LayoutJob::simple(
        text.into(),
        FontId::proportional(a.style.font_size * scale),
        editing::color(a.style.color, a.style.opacity),
        (a.rect[2] - a.rect[0]) * scale,
    );
    job.halign = match layer.alignment {
        Alignment::Center => egui::Align::Center,
        Alignment::Right => egui::Align::RIGHT,
        _ => egui::Align::LEFT,
    };
    job.justify = layer.alignment == Alignment::Justified;
    if !spans.is_empty() {
        job.sections.clear();
        for span in spans {
            let family = text_style::fonts()
                .iter()
                .find(|f| Some(&f.path) == span.font.as_ref())
                .map_or(egui::FontFamily::Proportional, |f| {
                    egui::FontFamily::Name(f.ui_name().into())
                });
            job.sections.push(egui::text::LayoutSection {
                leading_space: 0.,
                byte_range: span.range,
                format: egui::TextFormat {
                    font_id: FontId::new(span.size * scale, family),
                    color: editing::color(span.color, a.style.opacity),
                    line_height: Some(span.size * scale * 1.3),
                    ..Default::default()
                },
            });
        }
    }
    ctx.fonts_mut(|fonts| fonts.layout_job(job))
}

pub(super) fn paint_text(
    ctx: &egui::Context,
    painter: &egui::Painter,
    a: &Annotation,
    page_rect: Rect,
    scale: f32,
    primitive: Primitive,
) {
    let Primitive::Text {
        text,
        rect,
        size,
        centered,
        color: text_color,
        page_rotation,
    } = primitive
    else {
        return;
    };
    if super::content::script_preview::paint_layer(ctx, painter, a, &text, page_rect, scale) {
        return;
    }
    let ink = editing::color(text_color.unwrap_or(a.style.color), a.style.opacity);
    let resolution = text_resolution(scale);
    let galley = if a.object.text.is_some() {
        layer_layout(ctx, a, &text, resolution)
    } else {
        ctx.fonts_mut(|fonts| {
            fonts.layout(
                text.replace('\t', "    "),
                FontId::new(size * resolution, font_family(&a.style)),
                ink,
                if page_rotation.is_some() {
                    f32::INFINITY
                } else {
                    ((rect[2] - rect[0] - 8.) * resolution).max(1.)
                },
            )
        })
    };
    let inset = if a.object.text.is_some() { 0. } else { 4. };
    let mut origin = [rect[0] + inset, rect[1] + inset];
    if a.object.text.is_some() {
        origin[0] -= galley.rect.min.x / resolution;
    }
    if centered {
        origin = [
            (rect[0] + rect[2]) / 2. - galley.size().x / resolution / 2.,
            (rect[1] + rect[3]) / 2. - galley.size().y / resolution / 2.,
        ];
    }
    let point = |p| {
        let p = match page_rotation {
            Some(degrees) => mypdf_milestone0::annotations::rotate(p, rect, degrees),
            None => a.rotated(p),
        };
        page_rect.min + vec2(p[0], p[1]) * scale
    };
    if page_rotation.is_none() && (a.flip_x || a.flip_y) {
        let atlas = ctx.fonts(|f| f.font_image_size());
        for row in &galley.rows {
            let mut mesh = row.visuals.mesh.clone();
            for vertex in &mut mesh.vertices {
                vertex.pos = point([
                    origin[0] + (row.pos.x + vertex.pos.x) / resolution,
                    origin[1] + (row.pos.y + vertex.pos.y) / resolution,
                ]);
                // Row meshes use atlas-pixel UVs; only TextShape normally
                // normalizes them. A mirrored mesh must do the same itself.
                vertex.uv.x /= atlas[0] as f32;
                vertex.uv.y /= atlas[1] as f32;
            }
            painter.add(egui::Shape::mesh(mesh));
        }
    } else {
        let mut shape = egui::epaint::TextShape::new(egui::Pos2::ZERO, galley, ink)
            .with_angle(page_rotation.unwrap_or(a.rotation).to_radians());
        shape.transform(egui::emath::TSTransform::from_scaling(scale / resolution));
        shape.pos = point(origin);
        painter.add(shape);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mypdf_milestone0::annotations::{Kind, Style};

    fn capture(ctx: &egui::Context, a: &Annotation, scale: f32) -> egui::FullOutput {
        ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                paint_text(
                    ctx,
                    ui.painter(),
                    a,
                    Rect::from_min_size(pos2(20., 30.), vec2(595., 842.) * scale),
                    scale,
                    Primitive::Text {
                        text: "Orhan Gökçöl reviews the document and signs below.".into(),
                        rect: a.rect,
                        size: a.style.font_size,
                        centered: false,
                        color: None,
                        page_rotation: None,
                    },
                );
            });
        })
    }

    fn annotation() -> Annotation {
        Annotation::new(
            0,
            [40., 50., 240., 120.],
            Kind::Text {
                text: String::new(),
            },
            Style {
                font_size: 14.,
                ..Default::default()
            },
        )
    }

    #[test]
    fn flipped_connector_keeps_label_readable_at_its_page_angle_and_center() {
        use mypdf_milestone0::annotations::{
            self as ann,
            line_label::{self, LineLabel, Orientation, Position},
        };
        let ctx = egui::Context::default();
        editing::install_annotation_font(&ctx);
        let mut a = Annotation::new(
            0,
            [28., 60., 256., 135.],
            Kind::DoubleArrow {
                start: [0., 0.],
                end: [1., 1.],
            },
            Style::default(),
        );
        a.rotate_by(14.);
        a.flip_horizontal();
        for orientation in [
            Orientation::Horizontal,
            Orientation::FollowLine,
            Orientation::Custom,
        ] {
            a.object.line_label = Some(Box::new(LineLabel {
                orientation,
                position: Position::Above,
                rotation: -42.,
                along: 0.34,
                text: "Cable".into(),
                ..Default::default()
            }));
            let label = line_label::placement(&a).unwrap();
            let [l, t, r, b] = label.rect;
            for scale in [0.5, 1., 2.] {
                let page = Rect::from_min_size(pos2(20., 30.), vec2(595., 842.) * scale);
                let output = ctx.run(egui::RawInput::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        for mark in ann::primitives(&a) {
                            paint_text(ctx, ui.painter(), &a, page, scale, mark);
                        }
                    });
                });
                let text = output
                    .shapes
                    .iter()
                    .find_map(|p| match &p.shape {
                        egui::Shape::Text(t) if t.galley.job.text == "Cable" => Some(t),
                        _ => None,
                    })
                    .expect("readable label");
                assert!((text.angle.to_degrees() - label.rotation).abs() < 0.001);
                let center = text.pos
                    + egui::emath::Rot2::from_angle(text.angle) * (text.galley.size() * 0.5);
                assert!(center.distance(page.min + vec2(l + r, t + b) * (scale * 0.5)) < 0.01);
            }
        }
    }

    #[test]
    fn curved_caption_keeps_every_letter_on_its_path_at_each_zoom() {
        use mypdf_milestone0::annotations::{
            self as ann, connector,
            line_label::{self, LineLabel, Orientation, Position},
        };
        let ctx = egui::Context::default();
        editing::install_annotation_font(&ctx);
        let mut a = Annotation::new(
            0,
            [24., 180., 268., 182.],
            Kind::DoubleArrow {
                start: [0., 0.5],
                end: [1., 0.5],
            },
            Style::default(),
        );
        connector::set_route(&mut a, connector::Routing::Curve);
        a.flip_horizontal();
        a.object.line_label = Some(Box::new(LineLabel {
            orientation: Orientation::FollowLine,
            position: Position::Above,
            text: "Northbound".into(),
            size: 18.,
            ..Default::default()
        }));
        for scale in [0.5, 1., 2.] {
            let page = Rect::from_min_size(pos2(20., 32.), vec2(595., 842.) * scale);
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                let painter = ctx.layer_painter(egui::LayerId::background());
                for mark in ann::primitives(&a) {
                    paint_text(ctx, &painter, &a, page, scale, mark);
                }
            });
            let letters: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t),
                    _ => None,
                })
                .collect();
            assert_eq!(letters.len(), 10);
            assert!(letters.first().unwrap().angle < -0.2);
            assert!(letters.last().unwrap().angle > 0.2);
            for letter in letters {
                let center = letter.pos
                    + egui::emath::Rot2::from_angle(letter.angle) * (letter.galley.size() * 0.5);
                let p = (center - page.min) / scale;
                assert!(line_label::placement_at(&a, [p.x, p.y]).is_some());
            }
        }
    }

    #[test]
    fn reduced_text_keeps_wrapping_spacing_and_document_geometry() {
        for density in [1., 2.] {
            let ctx = egui::Context::default();
            ctx.set_pixels_per_point(density);
            editing::install_annotation_font(&ctx);
            let a = annotation();
            let original = serde_json::to_value(&a).unwrap();
            let mut expected: Option<Vec<(String, egui::Pos2, egui::Vec2)>> = None;
            for scale in [1., 0.75, 0.5, 0.25, 0.15, 0.1] {
                let output = capture(&ctx, &a, scale);
                let shape = output
                    .shapes
                    .iter()
                    .find_map(|p| match &p.shape {
                        egui::Shape::Text(t) if t.galley.job.text.starts_with("Orhan") => Some(t),
                        _ => None,
                    })
                    .unwrap();
                let geometry: Vec<_> = shape
                    .galley
                    .rows
                    .iter()
                    .map(|row| {
                        (
                            row.glyphs.iter().map(|g| g.chr).collect::<String>(),
                            row.pos / scale,
                            row.size / scale,
                        )
                    })
                    .collect();
                if let Some(expected) = &expected {
                    for ((text, pos, size), (e_text, e_pos, e_size)) in
                        geometry.iter().zip(expected)
                    {
                        assert_eq!(text, e_text);
                        assert!((*pos - *e_pos).length() < 0.001);
                        assert!((*size - *e_size).length() < 0.001);
                    }
                    assert_eq!(geometry.len(), expected.len());
                } else {
                    expected = Some(geometry);
                }
                assert!((shape.pos - (pos2(20., 30.) + vec2(44., 54.) * scale)).length() < 0.001);
            }
            assert_eq!(serde_json::to_value(&a).unwrap(), original);
        }
    }

    #[test]
    fn mirrored_rotated_text_has_normalized_texture_coordinates_at_every_zoom() {
        let ctx = egui::Context::default();
        editing::install_annotation_font(&ctx);
        let mut a = annotation();
        a.rotation = 27.;
        for (flip_x, flip_y) in [(true, false), (false, true), (true, true)] {
            a.flip_x = flip_x;
            a.flip_y = flip_y;
            for scale in [0.1, 0.5, 1., 3.] {
                let output = capture(&ctx, &a, scale);
                let vertices: Vec<_> = output
                    .shapes
                    .iter()
                    .filter_map(|p| match &p.shape {
                        egui::Shape::Mesh(m) => Some(m.vertices.iter()),
                        _ => None,
                    })
                    .flatten()
                    .collect();
                assert!(!vertices.is_empty());
                assert!(vertices.iter().all(|v| v.pos.is_finite()
                    && (0. ..=1.).contains(&v.uv.x)
                    && (0. ..=1.).contains(&v.uv.y)));
            }
        }
    }
}
