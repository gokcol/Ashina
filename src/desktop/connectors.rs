//! In-place connector editing. The tool family stays unchanged when a route changes.
use super::*;
use ann::connector::{self, Routing};

const ROUTES: [(Routing, &str); 7] = [
    (Routing::Straight, "Straight"),
    (Routing::Elbow, "Elbow"),
    (Routing::Stepped, "Stepped"),
    (Routing::Curve, "Curve"),
    (Routing::SCurve, "S-curve"),
    (Routing::Segments, "Custom bends"),
    (Routing::Bezier, "Bézier"),
];

const BEZIER_HANDLES: [[f32; 2]; 2] = [[4., 1.], [18., 1.]];

// Use the same paths as the PDF renderer. A fixed set of tiny swatches is
// enough for every inspector frame, regardless of document size.
static SWATCHES: std::sync::LazyLock<[Vec<[f32; 2]>; ROUTES.len()]> =
    std::sync::LazyLock::new(|| {
        ROUTES.map(|(mode, _)| {
            let (start, end) = match mode {
                Routing::Curve | Routing::SCurve => ([0., 0.60], [1., 0.60]),
                Routing::Bezier => ([0., 1.], [1., 0.75]),
                _ => ([0., 1.], [1., 0.]),
            };
            let mut a = Annotation::new(
                0,
                [0., 0., 24., 14.],
                Kind::Line {
                    start,
                    end,
                    arrow: false,
                },
                Style::default(),
            );
            connector::set_route(&mut a, mode);
            if mode == Routing::Segments {
                connector::move_control(&mut a, 0, [9., 1.]);
                connector::edit_bends(&mut a, None);
                connector::move_control(&mut a, 1, [17., 12.]);
            } else if mode == Routing::Bezier {
                for (index, handle) in BEZIER_HANDLES.into_iter().enumerate() {
                    connector::move_control(&mut a, index, handle);
                }
            }
            ann::line_paths(&a).unwrap().remove(0)
        })
    });

fn route_picker(ui: &mut egui::Ui, route: Routing) -> Option<Routing> {
    let mut picked = None;
    let mut preview = None;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = vec2(3., 3.);
        let heading = ui.horizontal(|ui| ui::caption(ui, "Path")).response.rect;
        let single_row_width = ROUTES.len() as f32 * (ui::target_size(25.) + 3.) - 3.;
        let columns = if ui.available_width() >= single_row_width {
            ROUTES.len()
        } else {
            ROUTES.len().div_ceil(2)
        };
        for (row, items) in ROUTES.chunks(columns).enumerate() {
            let width = ((ui.available_width() + 3.) / items.len() as f32 - 3.).floor();
            ui.horizontal(|ui| {
                for (col, &(mode, label)) in items.iter().enumerate() {
                    let selected = mode == route;
                    let r = ui.add_sized(
                        [width, ui::target_size(28.)],
                        egui::Button::new("").selected(selected),
                    );
                    r.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::WidgetType::SelectableLabel,
                            ui.is_enabled(),
                            selected,
                            format!("{label} connector"),
                        )
                    });
                    if r.hovered() || r.has_focus() {
                        preview = Some(label);
                    }
                    let rect =
                        Rect::from_center_size(r.rect.center(), vec2((width - 7.).min(24.), 14.));
                    let color = if selected || r.hovered() {
                        theme::accent()
                    } else {
                        ui.visuals().text_color()
                    };
                    let pos = |p: &[f32; 2]| rect.min + vec2(p[0] * rect.width() / 24., p[1]);
                    let path = &SWATCHES[row * columns + col];
                    if mode == Routing::Bezier {
                        let ends = [&path[0], path.last().unwrap()];
                        for (handle, endpoint) in BEZIER_HANDLES.iter().zip(ends) {
                            ui.painter().line_segment(
                                [pos(endpoint), pos(handle)],
                                Stroke::new(1., color.gamma_multiply(0.55)),
                            );
                            ui.painter().circle_filled(pos(handle), 1.8, color);
                        }
                    }
                    let points = path.iter().map(pos).collect();
                    ui.painter()
                        .add(egui::Shape::line(points, Stroke::new(1.7, color)));
                    let hint = if mode == Routing::Bezier {
                        "Bézier · Drag handles to shape the line. Hold Alt or Option to adjust one side."
                    } else {
                        label
                    };
                    if r.on_hover_text(hint).clicked() && !selected {
                        picked = Some(mode);
                    }
                }
            });
        }
        let label =
            preview.unwrap_or_else(|| ROUTES.iter().find(|(mode, _)| *mode == route).unwrap().1);
        ui.painter().text(
            pos2(ui.max_rect().right(), heading.center().y),
            egui::Align2::RIGHT_CENTER,
            label,
            egui::FontId::proportional(12.),
            theme::ink(),
        );
    });
    picked
}

pub(super) fn new_path(ui: &mut egui::Ui, editor: &mut EditorState) {
    let tool = editor.tool;
    if tool == Tool::DoubleLine {
        return;
    }
    let route = editor.path_override.unwrap_or(match tool.route() {
        Some(ann::Route::Elbow) => Routing::Elbow,
        Some(ann::Route::Stepped) => Routing::Stepped,
        Some(ann::Route::Curved) => Routing::Curve,
        None => Routing::Straight,
    });
    if let Some(mode) = route_picker(ui, route) {
        // Reuse the toolbar's line/arrow family. Switching path in the
        // inspector preserves both heads and the current stroke.
        let double = matches!(
            tool,
            Tool::DoubleArrow
                | Tool::DoubleCurvedArrow
                | Tool::DoubleElbowArrow
                | Tool::DoubleSteppedArrow
        );
        let tools = match mode {
            Routing::Straight | Routing::Bezier => [Tool::Line, Tool::Arrow, Tool::DoubleArrow],
            Routing::Elbow => [Tool::ElbowLine, Tool::ElbowArrow, Tool::DoubleElbowArrow],
            Routing::Stepped | Routing::Segments => [
                Tool::SteppedLine,
                Tool::SteppedArrow,
                Tool::DoubleSteppedArrow,
            ],
            Routing::Curve | Routing::SCurve => {
                [Tool::CurvedLine, Tool::CurvedArrow, Tool::DoubleCurvedArrow]
            }
        };
        editor.tool = if tool.is_line() {
            editor.line_tool = tools[0];
            tools[0]
        } else {
            editor.arrow_tool = tools[1 + usize::from(double)];
            editor.arrow_tool
        };
        editor.path_override = Some(mode);
    }
}

pub(super) fn controls(ui: &mut egui::Ui, a: &mut Annotation) -> Option<egui::Id> {
    let mut focus = None;
    if !matches!(a.kind, Kind::DoubleLine { .. }) {
        if let Some(mode) = route_picker(ui, connector::routing(a)) {
            connector::set_route(a, mode);
        }
        let mode = connector::routing(a);
        if matches!(mode, Routing::Elbow | Routing::Stepped | Routing::Segments) {
            let mut radius = a.object.connector.as_deref().map_or(0., |c| c.radius);
            let mut rounded = radius > 0.;
            ui.horizontal_wrapped(|ui| {
                if ui.checkbox(&mut rounded, "Round bends").changed() {
                    radius = if rounded { 12. } else { 0. };
                }
                if mode != Routing::Segments
                    && ui
                        .small_button("Flip bend")
                        .on_hover_text("Switch between horizontal and vertical first")
                        .clicked()
                {
                    let c = a.object.connector.get_or_insert_with(Default::default);
                    c.vertical_first = !c.vertical_first;
                }
            });
            if rounded {
                focus = property_slider(ui, "Bend radius", &mut radius, 1.0..=100.0, " pt");
            }
            if radius != a.object.connector.as_deref().map_or(0., |c| c.radius) {
                a.object
                    .connector
                    .get_or_insert_with(Default::default)
                    .radius = radius;
            }
        }
        if mode == Routing::Segments {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(connector::can_add_bend(a), egui::Button::new("+ Bend"))
                    .on_hover_text("Add a handle to the longest segment")
                    .clicked()
                {
                    connector::edit_bends(a, None);
                }
                let count = connector::controls(a).len();
                if ui
                    .add_enabled(count > 1, egui::Button::new("− Bend"))
                    .on_hover_text("Remove the last bend")
                    .clicked()
                {
                    connector::edit_bends(a, Some(count - 1));
                }
            });
            ui.weak("Drag a diamond to bend. Double-click it to remove.");
        } else if mode == Routing::Bezier {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(connector::can_add_point(a), egui::Button::new("+ Point"))
                    .on_hover_text("Split the longest curve without changing its shape")
                    .clicked()
                {
                    connector::add_point(a);
                }
                let count = connector::controls(a).len();
                if ui
                    .add_enabled(count > 2, egui::Button::new("− Point"))
                    .on_hover_text("Remove the last interior point")
                    .clicked()
                {
                    connector::remove_point(a, count - 3);
                }
            });
            ui.weak("Drag handles to shape the curve. Double-click a diamond to remove it.");
        }
    }
    if a.object.connector.as_deref().is_some_and(|c| c.linked())
        && ui.small_button("Detach from shapes").clicked()
    {
        connector::detach(a);
    }
    focus
}

pub(super) fn paint(painter: &egui::Painter, rect: Rect, scale: f32, a: &Annotation) {
    let Some(ends) = connector::ends(a) else {
        return;
    };
    let pos = |p: [f32; 2]| rect.min + vec2(p[0], p[1]) * scale;
    let stroke = Stroke::new(1.5, theme::accent());
    let radius = theme::handle_radius(5.);
    let mode = connector::routing(a);
    let controls = connector::controls(a);
    let guide = Stroke::new(1., theme::accent().gamma_multiply(0.55));
    if mode == Routing::Bezier {
        // Cubics store two tangent handles per segment, with one shared
        // diamond anchor between adjacent segments. Paint guides underneath.
        for (index, pair) in controls.chunks(3).enumerate() {
            let start = if index == 0 {
                ends[0]
            } else {
                controls[index * 3 - 1]
            };
            for (&handle, anchor) in pair
                .iter()
                .zip([start, pair.get(2).copied().unwrap_or(ends[1])])
            {
                painter.line_segment([pos(anchor), pos(handle)], guide);
            }
        }
    }
    for (index, p) in controls.into_iter().enumerate() {
        let center = pos(p);
        if mode == Routing::Bezier && !connector::is_anchor(index) {
            painter.circle(
                center,
                radius * 0.8,
                theme::accent(),
                Stroke::new(1., Color32::WHITE),
            );
            continue;
        }
        if matches!(mode, Routing::Curve | Routing::SCurve) && index < 2 {
            painter.line_segment([pos(ends[index]), center], guide);
        }
        let points = [
            vec2(0., -radius),
            vec2(radius, 0.),
            vec2(0., radius),
            vec2(-radius, 0.),
        ]
        .map(|offset| center + offset)
        .to_vec();
        painter.add(egui::Shape::convex_polygon(points, Color32::WHITE, stroke));
    }
    if let Some(c) = &a.object.connector {
        for (i, t) in c.targets.iter().enumerate() {
            if t.is_some() {
                painter.circle_stroke(pos(ends[i]), radius + 3., stroke);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_path_can_be_picked_in_a_narrow_inspector() {
        let previous = theme::density();
        for density in theme::Density::ALL {
            theme::set_density(density);
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let mut a = Annotation::new(
                0,
                [30., 120., 215., 240.],
                Kind::DoubleArrow {
                    start: [0., 0.],
                    end: [1., 1.],
                },
                Style::default(),
            );
            let frame = |a: &mut Annotation, events| {
                ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(420., 520.))),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::Area::new(egui::Id::new("test_path_picker"))
                            .fixed_pos(pos2(12., 12.))
                            .show(ctx, |ui| {
                                ui.set_width(198.);
                                controls(ui, a);
                                assert!(
                                    ui.min_rect().width() <= 198.1,
                                    "Path controls grew to {:?}",
                                    ui.min_rect()
                                );
                            });
                    },
                )
            };
            frame(&mut a, vec![]);
            let click = |a: &mut Annotation, caption: &str| {
                let output = frame(a, vec![]);
                let nodes = output.platform_output.accesskit_update.unwrap().nodes;
                let rect = nodes
                    .iter()
                    .find_map(|(_, n)| (n.label() == Some(caption)).then(|| n.bounds()).flatten())
                    .unwrap_or_else(|| panic!("Missing {caption}"));
                let pos = pos2(
                    ((rect.x0 + rect.x1) / 2.) as f32,
                    ((rect.y0 + rect.y1) / 2.) as f32,
                );
                for pressed in [true, false] {
                    frame(
                        a,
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
            for (mode, label) in ROUTES.into_iter().cycle().skip(1).take(ROUTES.len()) {
                click(&mut a, &format!("{label} connector"));
                assert_eq!(connector::routing(&a), mode);
                if mode == Routing::Bezier {
                    let initial = connector::controls(&a).len();
                    click(&mut a, "+ Point");
                    assert_eq!(connector::controls(&a).len(), initial + 3);
                    click(&mut a, "− Point");
                    assert_eq!(connector::controls(&a).len(), initial);
                }
                let ends = a.line_endings().unwrap();
                assert!(
                    ends.start == ann::LineEnd::OpenArrow && ends.end == ann::LineEnd::OpenArrow
                );
                a.validate().unwrap();
            }
        }
        theme::set_density(previous);
    }
}
