//! Compact, shared appearance controls for native drawings.
use super::*;
use ann::FillPattern;
use mypdf_milestone0::fill;

#[path = "drawing_properties/lines.rs"]
mod lines;
pub(in crate::desktop) use lines::{line_style_options, stroke_picker};

pub(super) fn supports(kind: &Kind) -> bool {
    matches!(
        kind,
        Kind::Ink { .. }
            | Kind::Rectangle
            | Kind::Ellipse
            | Kind::Shape { .. }
            | Kind::Line { .. }
            | Kind::DoubleLine { .. }
            | Kind::RoutedLine { .. }
            | Kind::DoubleArrow { .. }
            | Kind::RoutedArrow { .. }
            | Kind::RoutedDoubleArrow { .. }
            | Kind::Callout { .. }
            | Kind::Polygon { .. }
    )
}

pub(super) fn tool_kind(tool: Tool) -> Option<Kind> {
    Some(match tool {
        Tool::Select | Tool::Lasso | Tool::Rectangle => Kind::Rectangle,
        Tool::Ellipse => Kind::Ellipse,
        tool if tool.shape().is_some() => Kind::Shape {
            shape: tool.shape().unwrap(),
        },
        Tool::Pen => Kind::Ink {
            strokes: vec![vec![
                [0., 0.7],
                [0.2, 0.2],
                [0.4, 0.8],
                [0.65, 0.1],
                [1., 0.5],
            ]],
        },
        Tool::Line | Tool::Arrow => Kind::Line {
            start: [0., 0.8],
            end: [1., 0.2],
            arrow: tool == Tool::Arrow,
        },
        Tool::Callout => Kind::callout("Sample"),
        Tool::DoubleLine => Kind::DoubleLine {
            start: [0., 0.8],
            end: [1., 0.2],
        },
        Tool::ElbowLine | Tool::SteppedLine | Tool::CurvedLine => Kind::RoutedLine {
            start: [0., 0.8],
            end: [1., 0.2],
            route: tool.route().unwrap(),
        },
        Tool::ElbowArrow | Tool::SteppedArrow | Tool::CurvedArrow => Kind::RoutedArrow {
            start: [0., 0.8],
            end: [1., 0.2],
            route: tool.route().unwrap(),
        },
        Tool::DoubleElbowArrow | Tool::DoubleSteppedArrow | Tool::DoubleCurvedArrow => {
            Kind::RoutedDoubleArrow {
                start: [0., 0.8],
                end: [1., 0.2],
                route: tool.route().unwrap(),
            }
        }
        Tool::DoubleArrow => Kind::DoubleArrow {
            start: [0., 0.8],
            end: [1., 0.2],
        },
        Tool::Polyline | Tool::Polygon => Kind::Polygon {
            points: vec![[0., 0.8], [0.2, 0.15], [0.6, 0.4], [0.8, 0.05], [1., 0.85]],
            closed: tool == Tool::Polygon,
        },
        _ => return None,
    })
}

/// Returns the active numeric editor, so the inspector keeps its existing
/// live-edit / Undo transaction and does not steal the arrow keys from a field.
pub(super) fn controls(
    ui: &mut egui::Ui,
    kind: &Kind,
    style: &mut Style,
    generic: bool,
) -> Option<egui::Id> {
    controls_with_path(ui, kind, style, generic, None)
}

pub(super) fn controls_with_path(
    ui: &mut egui::Ui,
    kind: &Kind,
    style: &mut Style,
    generic: bool,
    path: Option<&ann::connector::Connector>,
) -> Option<egui::Id> {
    let mut focus = None;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = vec2(6., 5.);
        let (preview, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), 60.), egui::Sense::hover());
        #[cfg(test)]
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::new("drawing_live_preview"), preview));
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Stroke color")
                    .size(12.)
                    .color(theme::muted()),
            );
        });
        ui.push_id("drawing_stroke_color", |ui| {
            color_palette(ui, &mut style.color);
        });
        ui.columns(2, |columns| {
            focus = property_slider(&mut columns[0], "Width", &mut style.width, 0.5..=20., " pt")
                .or(focus);
            let before = style.opacity * 100.;
            let mut opacity = before;
            focus = property_slider(&mut columns[1], "Opacity", &mut opacity, 5.0..=100., "%")
                .or(focus);
            if opacity != before {
                style.opacity = opacity / 100.;
            }
        });
        let hovered_stroke = stroke_picker(ui, &mut style.stroke);
        focus = lines::pattern_options(ui, style).or(focus);
        let mut hovered_ends = None;
        focus = lines::heads(ui, kind, style, &mut hovered_ends).or(focus);
        if !generic && kind.supports_rounded_corners() {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Corners").size(12.).color(theme::muted()));
                ui.spacing_mut().slider_width = (ui.available_width() - 60.).max(40.);
                let slider = ui::numeric_slider(
                    ui,
                    egui::Slider::new(&mut style.corner_rounding, 0..=100).suffix("%"),
                );
                slider.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Slider, ui.is_enabled(), "Corners")
                });
                #[cfg(test)]
                ui.ctx().data_mut(|d| {
                    d.insert_temp(egui::Id::new("drawing_corner_slider"), slider.rect)
                });
                if slider.has_focus() {
                    focus = Some(slider.id);
                }
                slider.on_hover_text("Round the corners. Set to 0% to restore the original shape.");
            });
        }
        if kind.supports_pattern_fill() {
            focus = fill_choices(ui, style).or(focus);
        }
        // Paint after controls so the preview reflects this frame's changes.
        ui.painter().rect_filled(preview, 7., theme::control());
        ui.painter().rect_stroke(
            preview,
            7.,
            Stroke::new(1., theme::line()),
            egui::StrokeKind::Inside,
        );
        let mut sample = style.clone();
        sample.stroke = hovered_stroke.unwrap_or(style.stroke);
        sample.line_endings = hovered_ends.or(style.line_endings);
        paint_with_path(
            ui.painter(),
            preview.shrink2(vec2(18., 12.)),
            kind.clone(),
            sample,
            path,
        );
    });
    focus
}

/// Apply only the controls that changed. A pattern switch also needs a start
/// color on unfilled group members, even if the preview already had a fill.
pub(super) fn apply_group_fill(a: &mut Annotation, before: &Style, after: &Style) {
    if before.line_options != after.line_options {
        lines::apply_group_options(a, before.line_options(), after.line_options());
    }
    if !a.kind.supports_pattern_fill() {
        return;
    }
    if a.kind.supports_rounded_corners() && before.corner_rounding != after.corner_rounding {
        a.style.corner_rounding = after.corner_rounding;
    }
    let changed_pattern =
        before.fill_pattern != after.fill_pattern || before.fill.is_none() && after.fill.is_some();
    if changed_pattern {
        a.style.fill_pattern = after.fill_pattern;
    }
    if before.fill != after.fill || changed_pattern && a.style.fill.is_none() {
        a.style.fill = after.fill;
    }
    if before.hatch_spacing != after.hatch_spacing
        || changed_pattern && after.fill_pattern.has_spacing()
    {
        a.style.hatch_spacing = after.hatch_spacing;
    }
    if before.gradient != after.gradient
        || changed_pattern && after.fill_pattern == FillPattern::Gradient
    {
        a.style.gradient.clone_from(&after.gradient);
    }
}

pub(in crate::desktop) fn fill_choices(ui: &mut egui::Ui, style: &mut Style) -> Option<egui::Id> {
    ui.horizontal(|ui| {
        ui.set_min_height(ui::target_size(24.));
        ui.label(RichText::new("Fill").size(12.).color(theme::muted()));
        let mut color = style.fill.unwrap_or(style.color);
        let gradient = style.fill.is_some() && style.fill_pattern == FillPattern::Gradient;
        if !gradient && ui::color_swatch_sized(ui, &mut color, "Fill color", vec2(24., 24.)) {
            style.fill = Some(color);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if gradient {
                let response =
                    ui.add(ActionButton::new(Icon::Swap, "Reverse gradient colors").compact());
                #[cfg(test)]
                ui.ctx().data_mut(|d| {
                    d.insert_temp(egui::Id::new("drawing_gradient_swap"), response.rect)
                });
                if response.clicked() {
                    style
                        .gradient
                        .get_or_insert_with(|| ann::Gradient::for_start(color))
                        .reverse(&mut color);
                    style.fill = Some(color);
                }
            }
            ui.label(
                RichText::new(if style.fill.is_some() {
                    style.fill_pattern.label()
                } else {
                    "None"
                })
                .size(11.)
                .color(theme::muted()),
            );
        });
    });
    fill_tiles(ui, style);
    let start = style.fill?;
    match style.fill_pattern {
        FillPattern::Gradient => gradient_controls(ui, style, start),
        pattern if pattern.has_spacing() => spacing_controls(ui, style),
        _ => None,
    }
}

fn gradient_bar(painter: &egui::Painter, rect: Rect, start: [f32; 3], gradient: &ann::Gradient) {
    let radius = rect.height() / 2.;
    let middle = rect.shrink2(vec2(radius, 0.));
    painter.circle_filled(middle.left_center(), radius, color(start, 1.));
    painter.circle_filled(middle.right_center(), radius, color(gradient.end, 1.));
    let mut mesh = egui::Mesh::default();
    for stop in gradient.ramp(start) {
        let x = middle.left() + middle.width() * stop.offset();
        let i = mesh.vertices.len() as u32;
        mesh.colored_vertex(pos2(x, middle.top()), color(stop.color, 1.));
        mesh.colored_vertex(pos2(x, middle.bottom()), color(stop.color, 1.));
        if i > 0 {
            mesh.add_triangle(i - 2, i, i + 1);
            mesh.add_triangle(i - 2, i + 1, i - 1);
        }
    }
    painter.add(mesh);
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(0.5, theme::line()),
        egui::StrokeKind::Outside,
    );
}

fn fill_tiles(ui: &mut egui::Ui, style: &mut Style) {
    let count = FillPattern::ALL.len() + 1;
    let gap = 4.;
    let columns =
        (((ui.available_width() + gap) / (ui::target_size(22.) + gap)) as usize).clamp(1, count);
    let stride = (ui.available_width() + gap) / columns as f32;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (i, pattern) in std::iter::once(None)
            .chain(FillPattern::ALL.into_iter().map(Some))
            .enumerate()
        {
            let col = (i % columns) as f32;
            let width = ((col + 1.) * stride).floor() - (col * stride).floor() - gap;
            let label = pattern.map_or("No fill", FillPattern::label);
            let selected = match pattern {
                None => style.fill.is_none(),
                Some(pattern) => style.fill.is_some() && style.fill_pattern == pattern,
            };
            let (rect, response) =
                ui.allocate_exact_size(vec2(width, ui::target_size(28.)), egui::Sense::click());
            #[cfg(test)]
            ui.ctx()
                .data_mut(|d| d.insert_temp(egui::Id::new(("drawing_fill_pattern", label)), rect));
            ui.painter().rect_filled(
                rect,
                5.,
                if selected {
                    theme::accent_soft()
                } else if response.hovered() {
                    theme::control_hover()
                } else {
                    theme::control()
                },
            );
            if selected || response.has_focus() {
                ui.painter().rect_stroke(
                    rect,
                    5.,
                    Stroke::new(1.4, theme::accent().gamma_multiply(0.65)),
                    egui::StrokeKind::Inside,
                );
            }
            let inner = rect.shrink2(vec2(4., 6.));
            if let Some(pattern) = pattern {
                let ink = theme_rgb(if selected {
                    theme::accent()
                } else {
                    theme::ink()
                });
                let preview_style = Style {
                    color: ink,
                    width: 0.7,
                    fill: Some(ink),
                    fill_pattern: pattern,
                    gradient: Some(ann::Gradient {
                        end: theme_rgb(theme::surface()),
                        angle: 0.,
                        ..Default::default()
                    }),
                    ..Default::default()
                };
                paint(ui.painter(), inner, Kind::Rectangle, preview_style);
            } else {
                ui.painter().rect_stroke(
                    inner,
                    1.,
                    Stroke::new(0.8, theme::muted()),
                    egui::StrokeKind::Inside,
                );
                ui.painter().line_segment(
                    [inner.left_bottom(), inner.right_top()],
                    Stroke::new(1.2, theme::muted()),
                );
            }
            response.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::Button,
                    ui.is_enabled(),
                    selected,
                    if pattern.is_some() {
                        format!("{label} fill")
                    } else {
                        label.to_owned()
                    },
                )
            });
            if response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(label)
                .clicked()
            {
                if let Some(pattern) = pattern {
                    style.fill_pattern = pattern;
                    let start = *style.fill.get_or_insert(style.color);
                    if pattern == FillPattern::Gradient {
                        style
                            .gradient
                            .get_or_insert_with(|| ann::Gradient::for_start(start));
                    }
                } else {
                    style.fill = None;
                }
            }
        }
    });
}

fn spacing_controls(ui: &mut egui::Ui, style: &mut Style) -> Option<egui::Id> {
    let mut spacing = style
        .hatch_spacing
        .unwrap_or_else(|| fill::auto_spacing(style.width));
    let before = spacing;
    let mut focus = None;
    ui.horizontal(|ui| {
        let button_width = ui::target_size(46.);
        let width = ui.available_width() - ui.spacing().item_spacing.x - button_width;
        ui.allocate_ui_with_layout(
            vec2(width, 0.),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                focus = property_slider(ui, "Spacing", &mut spacing, fill::SPACING, " pt");
            },
        );
        if spacing != before {
            style.hatch_spacing = Some(spacing);
        }
        let automatic = style.hatch_spacing.is_none();
        let reset = ui.add_sized(
            vec2(button_width, ui::target_size(28.)),
            egui::Button::new("Auto").selected(automatic),
        );
        #[cfg(test)]
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::new("drawing_spacing_auto"), reset.rect));
        if reset
            .on_hover_text("Match spacing to stroke width")
            .clicked()
        {
            style.hatch_spacing = None;
        }
    });
    focus
}

fn gradient_controls(
    ui: &mut egui::Ui,
    style: &mut Style,
    mut start: [f32; 3],
) -> Option<egui::Id> {
    let default = ann::Gradient::for_start(start);
    let before = style.gradient.as_ref().unwrap_or(&default);
    let mut gradient = before.clone();
    let marker_focus = gradient_editor(ui, &mut gradient, &mut start);
    let focus = property_slider(ui, "Angle", &mut gradient.angle, 0.0..=360., "°");
    if &gradient != before || style.fill != Some(start) {
        style.fill = Some(start);
        style.gradient = Some(gradient);
    }
    focus.or(marker_focus)
}

fn gradient_editor(
    ui: &mut egui::Ui,
    gradient: &mut ann::Gradient,
    start: &mut [f32; 3],
) -> Option<egui::Id> {
    let full = gradient.stops.len() >= ann::Gradient::MAX_INTERMEDIATE_STOPS;
    let (row, bar) = ui.allocate_exact_size(
        vec2(ui.available_width(), ui::control_height()),
        if full {
            egui::Sense::hover()
        } else {
            egui::Sense::click()
        },
    );
    let radius = if theme::comfortable() { 11. } else { 9. };
    let rail = Rect::from_center_size(row.center(), vec2(row.width() - 8., 2. * (radius - 2.)));
    let axis = rail.shrink2(vec2(rail.height() / 2., 0.));
    let percent_at = |x: f32| ((x - axis.left()) * 100. / axis.width()).round() as u8;
    let x_at = |percent: u8| axis.left() + axis.width() * f32::from(percent) / 100.;
    #[cfg(test)]
    ui.ctx()
        .data_mut(|d| d.insert_temp(egui::Id::new("gradient_axis"), axis));

    let mut added = None;
    if !full {
        bar.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                ui.is_enabled(),
                "Add gradient color",
            )
        });
        if bar.clicked() {
            // Keyboard activation picks the midpoint of the larger gap.
            let percent = bar.interact_pointer_pos().map_or_else(
                || match gradient.stops.first() {
                    None => 50,
                    Some(stop) if stop.percent <= 50 => (100 + stop.percent) / 2,
                    Some(stop) => stop.percent / 2,
                },
                |p| percent_at(p.x),
            );
            added = gradient.insert_stop(*start, percent).map(|index| index + 1);
        }
    }

    let mut focus = None;
    let mut remove = None;
    let mut active = None;
    let mut hot = None;
    let last = gradient.stops.len() + 1;
    // Divide overlapping hit areas halfway between markers. Even two adjacent
    // stops in an existing PDF must be individually reachable.
    let centers: Vec<_> = gradient.ramp(*start).map(|s| x_at(s.percent)).collect();
    let hit = ui::target_size(22.) / 2.;
    for (i, &x) in centers.iter().enumerate() {
        let inner = i > 0 && i < last;
        let mut rect = row;
        if i > 0 {
            rect.min.x = (x - hit).max((centers[i - 1] + x) / 2.);
        }
        if i < last {
            rect.max.x = (x + hit).min((x + centers[i + 1]) / 2.);
        }
        let label = if i == 0 {
            "Start color"
        } else if i == last {
            "End color"
        } else {
            "Intermediate color"
        };
        let response = ui.interact(
            rect,
            bar.id.with((label, i)),
            if inner {
                egui::Sense::click_and_drag()
            } else {
                egui::Sense::click()
            },
        );
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::ColorButton, ui.is_enabled(), label)
        });
        // Inserting before an open picker must not reuse its popup state.
        let popup = response.id.with(("picker", last));
        if response.hovered() {
            hot = Some(i);
        }
        if response.dragged() || response.has_focus() || egui::Popup::is_id_open(ui.ctx(), popup) {
            active = Some(i);
        }
        if inner {
            if response.has_focus() {
                focus = Some(response.id);
            }
            move_gradient_stop(ui, &response, gradient, i - 1, x, percent_at);
            if response.clicked() && !response.secondary_clicked() {
                remove = Some(i - 1);
                egui::Popup::close_id(ui.ctx(), popup);
                response.surrender_focus();
                focus = None;
                continue;
            }
        }
        let open = added == Some(i) || response.secondary_clicked() || !inner && response.clicked();
        if open {
            active = Some(i);
        }
        let rgb = if i == 0 {
            &mut *start
        } else if i == last {
            &mut gradient.end
        } else {
            &mut gradient.stops[i - 1].color
        };
        gradient_picker(ui, &response, popup, label, rgb, open);
        if inner {
            let cursor = if response.dragged() {
                egui::CursorIcon::Grabbing
            } else {
                egui::CursorIcon::Grab
            };
            response.on_hover_and_drag_cursor(cursor).on_hover_text(
                "Drag to move · Click to remove\nRight-click or hold to change color",
            );
        } else {
            response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(label);
        }
    }
    if let Some(index) = remove {
        gradient.stops.remove(index);
        ui.ctx().request_repaint();
        active = None;
        hot = None;
    }

    paint_gradient_editor(ui.painter(), rail, *start, gradient, active, hot);
    if hot.is_none() && remove.is_none() && added.is_none() && bar.hovered() {
        if full {
            bar.on_hover_text("Click an intermediate color to remove it");
        } else if let Some(pos) = bar.hover_pos() {
            let center = pos2(pos.x, row.center().y);
            ui.painter().circle_filled(center, 7., Color32::WHITE);
            ui::draw_icon(
                ui.painter(),
                Rect::from_center_size(center, vec2(13., 13.)),
                Icon::Plus,
                Color32::BLACK,
            );
            bar.on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Add a color");
        }
    }
    focus
}

fn paint_gradient_editor(
    painter: &egui::Painter,
    rail: Rect,
    start: [f32; 3],
    gradient: &ann::Gradient,
    active: Option<usize>,
    hot: Option<usize>,
) {
    gradient_bar(painter, rail, start, gradient);
    let radius = rail.height() / 2. + 2.;
    let axis = rail.shrink2(vec2(rail.height() / 2., 0.));
    for (i, stop) in gradient.ramp(start).enumerate() {
        let center = axis.left_center() + vec2(axis.width() * stop.offset(), 0.);
        let r = radius
            + if hot == Some(i) || active == Some(i) {
                1.
            } else {
                0.
            };
        let edge = if active == Some(i) {
            theme::accent()
        } else {
            Color32::from_black_alpha(90)
        };
        painter.circle(
            center,
            r,
            color(stop.color, 1.),
            Stroke::new(2., Color32::WHITE),
        );
        painter.circle_stroke(center, r + 1., Stroke::new(1., edge));
        if i > 0 && i <= gradient.stops.len() && hot == Some(i) && active.is_none() {
            painter.circle_filled(center, r - 1., Color32::from_black_alpha(100));
            ui::draw_icon(
                painter,
                Rect::from_center_size(center, vec2(13., 13.)),
                Icon::Minus,
                Color32::WHITE,
            );
        }
    }
}

fn gradient_picker(
    ui: &mut egui::Ui,
    response: &egui::Response,
    popup: egui::Id,
    label: &str,
    rgb: &mut [f32; 3],
    open: bool,
) {
    let hex_id = popup.with("hex");
    if open {
        ui::reset_color_picker(ui, hex_id);
        egui::Popup::open_id(ui.ctx(), popup);
    }
    egui::Popup::from_response(response)
        .id(popup)
        .open_memory(None)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            let [r, g, b] = rgb.map(|c| (255. * c).round() as u8);
            let mut picked = Color32::from_rgb(r, g, b);
            if ui::color_picker_contents(ui, &mut picked, label, hex_id) {
                *rgb = theme_rgb(picked);
            }
        });
}

fn move_gradient_stop(
    ui: &mut egui::Ui,
    response: &egui::Response,
    gradient: &mut ann::Gradient,
    index: usize,
    center: f32,
    percent_at: impl Fn(f32) -> u8,
) {
    let lower = gradient.stops[..index].last().map_or(1, |s| s.percent + 1);
    let upper = gradient.stops.get(index + 1).map_or(99, |s| s.percent - 1);
    let percent = &mut gradient.stops[index].percent;
    if response.has_focus() {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                response.id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    ..Default::default()
                },
            )
        });
        ui.input_mut(|input| {
            if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft) {
                *percent = (*percent - 1).max(lower);
            }
            if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight) {
                *percent = (*percent + 1).min(upper);
            }
        });
    }
    let key = response.id.with("grab_offset");
    if response.drag_started_by(egui::PointerButton::Primary) {
        let offset = ui.input(|i| i.pointer.press_origin().map_or(0., |p| p.x - center));
        ui.data_mut(|d| d.insert_temp(key, offset));
    }
    if (response.dragged_by(egui::PointerButton::Primary)
        || response.drag_stopped_by(egui::PointerButton::Primary))
        && let Some(pos) = response.interact_pointer_pos()
    {
        let offset = ui.data(|d| d.get_temp::<f32>(key)).unwrap_or(0.);
        *percent = percent_at(pos.x - offset).clamp(lower, upper);
    }
}

fn theme_rgb(color: Color32) -> [f32; 3] {
    [
        color.r() as f32 / 255.,
        color.g() as f32 / 255.,
        color.b() as f32 / 255.,
    ]
}

/// Native drawing previews use exactly the same filled paths as the page and PDF.
pub(in crate::desktop) fn paint(painter: &egui::Painter, rect: Rect, kind: Kind, style: Style) {
    paint_with_path(painter, rect, kind, style, None);
}
fn paint_with_path(
    painter: &egui::Painter,
    rect: Rect,
    kind: Kind,
    style: Style,
    path: Option<&ann::connector::Connector>,
) {
    let rect = shape_preview_rect(rect, &kind);
    let mut a = Annotation::new(
        0,
        [rect.left(), rect.top(), rect.right(), rect.bottom()],
        kind,
        style,
    );
    a.object.connector = path.cloned().map(Box::new);
    let painter = painter.with_clip_rect(
        rect.expand((a.style.width / 2. + 1.).max(4.))
            .intersect(painter.clip_rect()),
    );
    let (scale, offset) = if path.is_some()
        || a.style.stroke_amplitude() > 0.
        || (a.style.line_endings.is_some() || a.style.line_options.is_some())
            && ann::line_endings(&a.kind, &a.style).is_some()
    {
        let bounds = a.bounds();
        let size = vec2(
            (bounds[2] - bounds[0]).max(1.),
            (bounds[3] - bounds[1]).max(1.),
        );
        let scale = (rect.width() / size.x).min(rect.height() / size.y).min(1.);
        let center = pos2((bounds[0] + bounds[2]) / 2., (bounds[1] + bounds[3]) / 2.);
        (scale, rect.center().to_vec2() - center.to_vec2() * scale)
    } else {
        (1., vec2(0., 0.))
    };
    let point = |p: ann::Point2| pos2(p[0] * scale + offset.x, p[1] * scale + offset.y);
    for primitive in ann::primitives(&a) {
        match primitive {
            Primitive::Dot { center } => {
                painter.circle_filled(
                    point(center),
                    a.style.width * scale / 2.,
                    color(a.style.color, a.style.opacity),
                );
            }
            Primitive::Path {
                points,
                closed,
                fill,
            } => {
                if fill {
                    annotation_geometry::paint_path_fill(&painter, &a, points, point);
                } else {
                    annotation_geometry::paint_outline(
                        &painter,
                        points.into_iter().map(point).collect(),
                        closed,
                        Stroke::new(a.style.width * scale, color(a.style.color, a.style.opacity)),
                    );
                }
            }
            Primitive::Head {
                points,
                closed,
                fill,
                color: head_color,
            } => paint_head(
                &painter,
                points.into_iter().map(point).collect(),
                closed,
                fill,
                a.style.width * scale,
                color(head_color.unwrap_or(a.style.color), a.style.opacity),
            ),
            Primitive::Text {
                text,
                rect,
                size,
                centered,
                color: text_color,
                ..
            } => {
                paint_preview_text(
                    &painter,
                    &text,
                    Rect::from_min_max(pos2(rect[0], rect[1]), pos2(rect[2], rect[3])),
                    size,
                    centered,
                    color(text_color.unwrap_or(a.style.color), a.style.opacity),
                );
            }
            _ => {}
        }
    }
}

/// Endpoint heads are solid and use the stroke color independently of body fill.
pub(super) fn paint_head(
    painter: &egui::Painter,
    points: Vec<egui::Pos2>,
    closed: bool,
    fill: bool,
    width: f32,
    ink: Color32,
) {
    if points.len() < 2 {
        return;
    }
    if fill {
        annotation_geometry::paint_fill(painter, &points, ink);
    } else {
        annotation_geometry::paint_outline(painter, points, closed, Stroke::new(width, ink));
    }
}

/// The preview keeps named shapes recognizable inside the short preview box.
/// Generic rectangles and ellipses still show its available free aspect.
fn shape_preview_rect(rect: Rect, kind: &Kind) -> Rect {
    let Kind::Shape { shape } = kind else {
        return rect;
    };
    let ratio = if *shape == ann::Shape::Semicircle {
        2.
    } else {
        1.
    };
    let width = rect.width().min(rect.height() * ratio);
    Rect::from_center_size(rect.center(), vec2(width, width / ratio))
}

/// Preview geometry is compressed to a short panel. Fit only its display
/// galley, preserving the saved annotation's actual text size and typeface.
fn paint_preview_text(
    painter: &egui::Painter,
    text: &str,
    body: Rect,
    size: f32,
    centered: bool,
    color: Color32,
) {
    let content = body.shrink2(vec2(
        4_f32.min(body.width() * 0.2),
        4_f32.min(body.height() * 0.2),
    ));
    if content.width() <= 0. || content.height() <= 0. {
        return;
    }
    let text = text.replace('\t', "    ");
    let layout = |size| {
        painter.layout(
            text.clone(),
            egui::FontId::new(size, egui::FontFamily::Name("annotation".into())),
            color,
            content.width(),
        )
    };
    let fits = |galley: &egui::Galley| {
        galley.size().x <= content.width() && galley.size().y <= content.height()
    };
    let mut galley = layout(size);
    if !fits(&galley) {
        let (mut low, mut high) = (0.5, size.max(0.5));
        galley = layout(low);
        // Wrap boundaries are discontinuous: a binary search keeps the largest
        // legible font that fits, rather than shrinking a two-line sample twice.
        for _ in 0..10 {
            let mid = (low + high) / 2.;
            let candidate = layout(mid);
            if fits(&candidate) {
                low = mid;
                galley = candidate;
            } else {
                high = mid;
            }
        }
    }
    let point = if centered {
        content.center() - galley.size() / 2.
    } else {
        content.min
    };
    // Glyph ink can overhang its logical metrics. Clip to the text inset so it
    // cannot paint across the border or the leader, even for oversized drafts.
    painter
        .with_clip_rect(content.intersect(painter.clip_rect()))
        .galley(point, galley, color);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line_ending_controls(ui: &mut egui::Ui, kind: &Kind, style: &mut Style) -> Option<egui::Id> {
        lines::heads(ui, kind, style, &mut None)
    }
    #[test]
    fn named_shape_previews_fit_the_box_without_stretching() {
        let outer = Rect::from_min_size(pos2(30., 20.), vec2(194., 36.));
        for shape in [
            ann::Shape::Square,
            ann::Shape::Circle,
            ann::Shape::Diamond,
            ann::Shape::Triangle,
            ann::Shape::Pentagon,
            ann::Shape::Hexagon,
            ann::Shape::Semicircle,
        ] {
            let fit = shape_preview_rect(outer, &Kind::Shape { shape });
            let ratio = if shape == ann::Shape::Semicircle {
                2.
            } else {
                1.
            };
            assert!((fit.width() / fit.height() - ratio).abs() < 0.001);
            assert_eq!(fit.center(), outer.center());
            assert!(outer.contains_rect(fit));
        }
        assert_eq!(shape_preview_rect(outer, &Kind::Rectangle), outer);
        assert_eq!(shape_preview_rect(outer, &Kind::Ellipse), outer);
    }

    fn pointer(position: egui::Pos2, pressed: bool) -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(position),
            egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    }

    fn head_frame(
        ctx: &egui::Context,
        kind: &Kind,
        style: &mut Style,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(420., 520.))),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::Area::new(egui::Id::new("head_controls_test"))
                    .fixed_pos(pos2(12., 12.))
                    .show(ctx, |ui| {
                        ui.set_width(198.);
                        controls(ui, kind, style, false);
                        assert!(
                            ui.min_rect().width() <= 198.1,
                            "Head controls must fit the existing narrow panel: {:?}",
                            ui.min_rect()
                        );
                    });
            },
        )
    }
    fn choose_head(
        ctx: &egui::Context,
        kind: &Kind,
        style: &mut Style,
        side: &str,
        choice: ann::LineEnd,
    ) -> egui::FullOutput {
        let at = ctx
            .data(|data| data.get_temp::<Rect>(egui::Id::new(("drawing_head_combo", side))))
            .unwrap()
            .center();
        head_frame(ctx, kind, style, pointer(at, true));
        head_frame(ctx, kind, style, pointer(at, false));
        let output = head_frame(ctx, kind, style, vec![]);
        let r = output
            .platform_output
            .accesskit_update
            .as_ref()
            .unwrap()
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some(choice.label()))
            .unwrap_or_else(|| panic!("Missing {}", choice.label()))
            .1
            .bounds()
            .unwrap();
        let at = pos2(((r.x0 + r.x1) / 2.) as f32, ((r.y0 + r.y1) / 2.) as f32);
        head_frame(ctx, kind, style, pointer(at, true));
        head_frame(ctx, kind, style, pointer(at, false))
    }
    #[test]
    fn every_line_kind_shows_compact_heads_without_mutating_legacy_defaults() {
        for tool in [
            Tool::Line,
            Tool::DoubleLine,
            Tool::ElbowLine,
            Tool::SteppedLine,
            Tool::CurvedLine,
            Tool::Arrow,
            Tool::DoubleArrow,
            Tool::ElbowArrow,
            Tool::SteppedArrow,
            Tool::CurvedArrow,
            Tool::DoubleElbowArrow,
            Tool::DoubleSteppedArrow,
            Tool::DoubleCurvedArrow,
        ] {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let kind = tool_kind(tool).unwrap();
            let mut style = Style::default();
            let before = style.clone();
            for _ in 0..3 {
                head_frame(&ctx, &kind, &mut style, vec![]);
            }
            let output = head_frame(&ctx, &kind, &mut style, vec![]);
            assert_eq!(
                style,
                before,
                "{} must retain legacy metadata until a control changes",
                tool.label()
            );
            let nodes = output.platform_output.accesskit_update.unwrap().nodes;
            for label in ["Start head", "End head", "Head size"] {
                assert!(
                    nodes.iter().any(|(_, node)| node.label() == Some(label)),
                    "{} is missing {label}",
                    tool.label()
                );
            }
        }
        // Inferred legacy heads can exceed the custom range. Simply viewing
        // their controls must never replace them with a clamped override.
        let ctx = egui::Context::default();
        let kind = tool_kind(Tool::Arrow).unwrap();
        let mut style = Style {
            width: 60.,
            ..Default::default()
        };
        let before = style.clone();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                line_ending_controls(ui, &kind, &mut style);
            });
        });
        assert_eq!(style, before);
        for kind in [
            Kind::Rectangle,
            Kind::Ellipse,
            Kind::Shape {
                shape: ann::Shape::Circle,
            },
            Kind::Ink {
                strokes: vec![vec![[0., 0.], [1., 1.]]],
            },
        ] {
            let ctx = egui::Context::default();
            let mut style = Style::default();
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    assert_eq!(line_ending_controls(ui, &kind, &mut style), None);
                });
            });
            assert!(
                ctx.data(
                    |data| data.get_temp::<Rect>(egui::Id::new(("drawing_head_combo", "Start")))
                )
                .is_none()
            );
        }
    }
    #[test]
    fn changing_a_legacy_150_point_head_type_keeps_its_valid_size() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let kind = tool_kind(Tool::Arrow).unwrap();
        let mut style = Style {
            width: 30.,
            ..Default::default()
        };
        let frame = |style: &mut Style, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(420., 520.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.set_width(198.);
                        line_ending_controls(ui, &kind, style);
                    });
                },
            )
        };
        for _ in 0..3 {
            frame(&mut style, vec![]);
        }
        assert_eq!(style.line_endings, None);
        let at = ctx
            .data(|data| data.get_temp::<Rect>(egui::Id::new(("drawing_head_combo", "End"))))
            .unwrap()
            .center();
        frame(&mut style, pointer(at, true));
        frame(&mut style, pointer(at, false));
        let output = frame(&mut style, vec![]);
        let r = output
            .platform_output
            .accesskit_update
            .unwrap()
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some("Circle"))
            .unwrap()
            .1
            .bounds()
            .unwrap();
        let at = pos2(((r.x0 + r.x1) / 2.) as f32, ((r.y0 + r.y1) / 2.) as f32);
        frame(&mut style, pointer(at, true));
        frame(&mut style, pointer(at, false));
        let endings = style.line_endings.unwrap();
        assert_eq!(endings.size, 150.);
        assert_eq!(endings.end, ann::LineEnd::Circle);
        Annotation::new(0, [0., 0., 200., 120.], kind, style)
            .validate()
            .unwrap();
    }

    fn filled_head_centers(rect: Rect, kind: &Kind, style: &Style) -> Vec<egui::Pos2> {
        let annotation = Annotation::new(
            0,
            [rect.left(), rect.top(), rect.right(), rect.bottom()],
            kind.clone(),
            style.clone(),
        );
        let bounds = annotation.bounds();
        let scale = (rect.width() / (bounds[2] - bounds[0]).max(1.))
            .min(rect.height() / (bounds[3] - bounds[1]).max(1.))
            .min(1.);
        let offset = rect.center().to_vec2()
            - vec2((bounds[0] + bounds[2]) / 2., (bounds[1] + bounds[3]) / 2.) * scale;
        ann::primitives(&annotation)
            .into_iter()
            .filter_map(|primitive| match primitive {
                Primitive::Head {
                    points, fill: true, ..
                } => {
                    let center = points.iter().fold(egui::Vec2::ZERO, |sum, point| {
                        sum + vec2(point[0], point[1])
                    }) / points.len() as f32;
                    Some((center * scale + offset).to_pos2())
                }
                _ => None,
            })
            .collect()
    }

    fn painted_with_ink_at(
        primitives: &[egui::ClippedPrimitive],
        point: egui::Pos2,
        ink: Color32,
    ) -> bool {
        primitives.iter().any(|primitive| {
            if !primitive.clip_rect.contains(point) {
                return false;
            }
            let egui::epaint::Primitive::Mesh(mesh) = &primitive.primitive else {
                return false;
            };
            mesh.indices.chunks_exact(3).any(|triangle| {
                let vertices = [
                    mesh.vertices[triangle[0] as usize],
                    mesh.vertices[triangle[1] as usize],
                    mesh.vertices[triangle[2] as usize],
                ];
                if !vertices.iter().all(|vertex| vertex.color == ink) {
                    return false;
                }
                let [a, b, c] = vertices.map(|vertex| vertex.pos);
                let cross = |a: egui::Pos2, b: egui::Pos2, c: egui::Pos2| {
                    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
                };
                let area = cross(a, b, c);
                area.abs() > 0.0001
                    && [cross(a, b, point), cross(b, c, point), cross(c, a, point)]
                        .iter()
                        .all(|side| *side * area.signum() >= -0.0001)
            })
        })
    }

    #[test]
    fn head_controls_change_live_and_filled_heads_use_stroke_color() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let kind = tool_kind(Tool::DoubleCurvedArrow).unwrap();
        let mut style = Style {
            color: [0.1, 0.3, 0.9],
            fill: Some([0.9, 0.1, 0.1]),
            stroke: StrokeStyle::Dashed,
            ..Default::default()
        };
        for _ in 0..3 {
            head_frame(&ctx, &kind, &mut style, vec![]);
        }
        choose_head(&ctx, &kind, &mut style, "Start", ann::LineEnd::Circle);
        let output = choose_head(&ctx, &kind, &mut style, "End", ann::LineEnd::FilledArrow);
        let endings = style.line_endings.unwrap();
        assert_eq!(endings.start, ann::LineEnd::Circle);
        assert_eq!(endings.end, ann::LineEnd::FilledArrow);
        let ink = color(style.color, style.opacity);
        let preview = ctx
            .data(|data| data.get_temp::<Rect>(egui::Id::new("drawing_live_preview")))
            .unwrap()
            .shrink2(vec2(18., 12.));
        let heads = filled_head_centers(preview, &kind, &style);
        assert_eq!(heads.len(), 1);
        let rendered = ctx.tessellate(output.shapes, output.pixels_per_point);
        assert!(
            painted_with_ink_at(&rendered, heads[0], ink),
            "The same frame must visibly fill the arrow head with the stroke color"
        );
        assert!(!painted_with_ink_at(
            &rendered,
            heads[0],
            color(style.fill.unwrap(), style.opacity)
        ));
        let at = ctx
            .data(|data| data.get_temp::<Rect>(egui::Id::new("drawing_head_size")))
            .unwrap()
            .center();
        // Settle the closed combo's interaction layer before beginning a new
        // gesture on the numeric field underneath its former popup.
        head_frame(&ctx, &kind, &mut style, vec![egui::Event::PointerMoved(at)]);
        head_frame(&ctx, &kind, &mut style, vec![]);
        head_frame(&ctx, &kind, &mut style, pointer(at, true));
        head_frame(
            &ctx,
            &kind,
            &mut style,
            vec![egui::Event::PointerMoved(at + vec2(20., 0.))],
        );
        head_frame(
            &ctx,
            &kind,
            &mut style,
            vec![egui::Event::PointerMoved(at + vec2(40., 0.))],
        );
        head_frame(&ctx, &kind, &mut style, pointer(at + vec2(40., 0.), false));
        assert!(
            style.line_endings.unwrap().size > endings.size,
            "Dragging Head size updates its real point value: {:?} vs {:?}",
            style.line_endings,
            endings
        );
        assert_eq!(style.stroke, StrokeStyle::Dashed);
        assert_eq!(style.fill, Some([0.9, 0.1, 0.1]));
    }

    #[test]
    fn visual_pickers_preview_without_editing_and_reverse_sizes_and_colors() {
        use crate::desktop::tests::test_button_center;
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let kind = tool_kind(Tool::Arrow).unwrap();
        let mut style = Style::default();
        let frame = |style: &mut Style, events| head_frame(&ctx, &kind, style, events);
        for _ in 0..3 {
            frame(&mut style, vec![]);
        }
        let initial = style.clone();
        let at = test_button_center(&frame(&mut style, vec![]), "Start head");
        frame(&mut style, pointer(at, true));
        frame(&mut style, pointer(at, false));
        let choice = ann::LineEnd::FilledCircle;
        let at = test_button_center(&frame(&mut style, vec![]), choice.label());
        let out = frame(&mut style, vec![egui::Event::PointerMoved(at)]);
        assert_eq!(style, initial);
        let rect = ctx
            .data(|d| d.get_temp::<Rect>(egui::Id::new("drawing_live_preview")))
            .unwrap()
            .shrink2(vec2(18., 12.));
        let mut hovered = initial.clone();
        let mut ends = ann::line_endings(&kind, &hovered).unwrap();
        ends.start = choice;
        hovered.line_endings = Some(ends);
        let center = filled_head_centers(rect, &kind, &hovered)[0];
        let painted = ctx.tessellate(out.shapes, out.pixels_per_point);
        assert!(painted_with_ink_at(
            &painted,
            center,
            color(initial.color, initial.opacity)
        ));
        frame(&mut style, pointer(at, true));
        frame(&mut style, pointer(at, false));
        assert_eq!(style, hovered);
        choose_head(&ctx, &kind, &mut style, "End", ann::LineEnd::HollowTriangle);
        let custom = [0.25, 0.8, 0.25];
        style.set_line_options(ann::LineOptions {
            start_size: Some(17.),
            start_color: Some(custom),
            spacing: Some(3.),
            ..Default::default()
        });
        frame(&mut style, vec![]);
        let at = test_button_center(&frame(&mut style, vec![]), "Reverse line endings");
        frame(&mut style, pointer(at, true));
        let out = frame(&mut style, pointer(at, false));
        let reversed = style.line_endings.unwrap();
        assert_eq!(reversed.start, ann::LineEnd::HollowTriangle);
        assert_eq!(reversed.end, choice);
        assert_eq!(
            style.line_options(),
            ann::LineOptions {
                end_size: Some(17.),
                end_color: Some(custom),
                spacing: Some(3.),
                ..Default::default()
            }
        );
        let painted = ctx.tessellate(out.shapes, out.pixels_per_point);
        assert!(painted_with_ink_at(
            &painted,
            filled_head_centers(rect, &kind, &style)[0],
            color(custom, style.opacity)
        ));
        for (pick, engineering) in [
            (ann::LineEnd::Dimension, false),
            (ann::LineEnd::EngineeringDimension, true),
        ] {
            frame(&mut style, vec![]);
            choose_head(&ctx, &kind, &mut style, "Start", pick);
            assert_eq!(
                style.line_endings,
                Some(ann::LineEndings::dimension(engineering, reversed.size))
            );
        }
    }

    #[test]
    fn advanced_heads_fit_both_densities_and_can_relink_to_the_stroke() {
        use crate::desktop::tests::test_button_center;
        for density in theme::Density::ALL {
            let saved_density = theme::density();
            theme::set_density(density);
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            ctx.style_mut(|style| style.animation_time = 0.);
            let kind = tool_kind(Tool::DoubleArrow).unwrap();
            let mut style = Style {
                stroke: StrokeStyle::CrossTicks,
                ..Default::default()
            };
            style.set_line_options(ann::LineOptions {
                start_size: Some(256.),
                start_color: Some([0.4, 0.5, 0.2]),
                end_size: Some(150.5),
                end_color: Some([0., 0., 0.]),
                ..Default::default()
            });
            let before = style.clone();
            let frame = |style: &mut Style, events| {
                ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(420., 960.))),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::Area::new(egui::Id::new("advanced_width_test"))
                            .fixed_pos(pos2(8., 8.))
                            .show(ctx, |ui| {
                                ui.set_width(198.);
                                lines::pattern_options(ui, style);
                                line_ending_controls(ui, &kind, style);
                                assert!(ui.min_rect().width() <= 198.1, "{:?}", ui.min_rect());
                            });
                    },
                )
            };
            let click = |style: &mut Style, name: &str| {
                let at = test_button_center(&frame(style, vec![]), name);
                frame(style, pointer(at, true));
                frame(style, pointer(at, false));
            };
            frame(&mut style, vec![]);
            frame(&mut style, vec![]);
            click(&mut style, "Advanced");
            let out = frame(&mut style, vec![]);
            let start = test_button_center(&out, "Start head size");
            let swatch = test_button_center(&out, "Start head color");
            assert!(start.x > 43. && start.x < swatch.x);
            assert_eq!(style, before);
            click(&mut style, "Use shared size and stroke color for start");
            assert_eq!(
                style.line_options(),
                ann::LineOptions {
                    start_color: None,
                    start_size: None,
                    ..before.line_options()
                }
            );
            theme::set_density(saved_density);
        }
    }

    #[test]
    fn stroke_options_are_contextual_and_group_edits_preserve_unrelated_overrides() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let kind = tool_kind(Tool::ElbowArrow).unwrap();
        for stroke in StrokeStyle::ALL {
            let mut style = Style {
                stroke,
                ..Default::default()
            };
            let before = style.clone();
            let out = head_frame(&ctx, &kind, &mut style, vec![]);
            let nodes = out.platform_output.accesskit_update.unwrap().nodes;
            let has = |s| nodes.iter().any(|(_, n)| n.label() == Some(s));
            assert_eq!(has("Spacing"), stroke != StrokeStyle::Solid);
            assert_eq!(
                has("Amplitude"),
                matches!(stroke, StrokeStyle::Wave | StrokeStyle::Zigzag)
            );
            assert_eq!(has("Tick radius"), stroke == StrokeStyle::CrossTicks);
            assert_eq!(style, before);
        }
        let mut before = Style {
            stroke: StrokeStyle::Zigzag,
            ..Default::default()
        };
        before.set_line_options(ann::LineOptions {
            spacing: Some(9.),
            ..Default::default()
        });
        let mut after = before.clone();
        after.set_line_options(ann::LineOptions {
            start_size: Some(18.),
            amplitude: Some(3.),
            ..before.line_options()
        });
        for shape in [Kind::Rectangle, kind] {
            let mut mark = Annotation::new(0, [0., 0., 100., 100.], shape, before.clone());
            mark.style.set_line_options(ann::LineOptions {
                spacing: Some(11.),
                ..Default::default()
            });
            apply_group_fill(&mut mark, &before, &after);
            let opts = mark.style.line_options();
            assert_eq!(opts.amplitude, Some(3.));
            assert_eq!(opts.spacing, Some(11.));
            assert_eq!(
                opts.start_size,
                (!matches!(mark.kind, Kind::Rectangle)).then_some(18.)
            );
        }
    }
    #[test]
    fn oversized_head_preview_fits_full_appearance_without_changing_saved_style() {
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(pos2(20., 20.), vec2(194., 36.));
        let style = Style {
            line_endings: Some(ann::LineEndings {
                start: ann::LineEnd::FilledArrow,
                end: ann::LineEnd::FilledArrow,
                size: 144.,
            }),
            ..Default::default()
        };
        let before = style.clone();
        let kind = tool_kind(Tool::DoubleCurvedArrow).unwrap();
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            let painter = ctx.layer_painter(egui::LayerId::background());
            paint(&painter, rect, kind.clone(), style.clone());
        });
        let fringe = 1. / output.pixels_per_point;
        let rendered = ctx.tessellate(output.shapes, output.pixels_per_point);
        let heads = filled_head_centers(rect, &kind, &style);
        assert_eq!(heads.len(), 2);
        assert!(heads.iter().all(|point| painted_with_ink_at(
            &rendered,
            *point,
            color(style.color, style.opacity)
        )));
        assert!(rendered.iter().all(|primitive| {
            let egui::epaint::Primitive::Mesh(mesh) = &primitive.primitive else {
                return false;
            };
            mesh.vertices
                .iter()
                .all(|vertex| rect.expand(fringe + 0.01).contains(vertex.pos))
        }));
        assert_eq!(style, before);
    }

    #[test]
    fn gradient_bar_adds_edits_moves_and_removes_colors_without_changing_angle() {
        use crate::desktop::tests::test_button_center;
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut style = Style {
            fill_pattern: FillPattern::Gradient,
            fill: Some([0.; 3]),
            gradient: Some(ann::Gradient {
                angle: 42.,
                end: [1.; 3],
                ..Default::default()
            }),
            ..Default::default()
        };
        let frame = |style: &mut Style, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(750., 740.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::Area::new(egui::Id::new("gradient_ui_test"))
                        .fixed_pos(pos2(10., 10.))
                        .show(ctx, |ui| {
                            ui.set_width(198.);
                            fill_choices(ui, style);
                            assert!(ui.min_rect().width() <= 198.1, "{:?}", ui.min_rect());
                        });
                },
            )
        };
        let click = |style: &mut Style, at| {
            frame(style, pointer(at, true));
            frame(style, pointer(at, false));
        };
        let pick = |style: &mut Style, preset: &str| {
            frame(style, vec![]);
            let at = test_button_center(&frame(style, vec![]), preset);
            click(style, at);
        };
        frame(&mut style, vec![]);
        frame(&mut style, vec![]);
        let axis = ctx
            .data(|d| d.get_temp::<Rect>(egui::Id::new("gradient_axis")))
            .unwrap();
        let at = |offset| axis.left_center() + vec2(axis.width() * offset, 0.);
        let stops = |style: &Style| style.gradient.as_ref().unwrap().stops.clone();

        // Click in reverse order. Each new color starts on the ramp and opens
        // the picker directly for the correct stop, without an extra click.
        click(&mut style, at(0.75));
        assert_eq!(stops(&style).len(), 1);
        assert_eq!(stops(&style)[0].color, [0.75; 3]);
        pick(&mut style, "Blue preset");
        let blue = stops(&style)[0];
        assert_eq!(blue.color, theme_rgb(Color32::from_rgb(37, 99, 235)));
        click(&mut style, at(0.25));
        assert_eq!(stops(&style).len(), 2);
        pick(&mut style, "Red preset");
        assert_eq!(
            stops(&style)[0].color,
            theme_rgb(Color32::from_rgb(220, 38, 38))
        );
        assert_eq!(stops(&style)[1], blue);
        let full = style.clone();
        click(&mut style, at(0.5));
        assert_eq!(style, full, "There are only two interior colors");

        // A drag must not remove a marker or cross its neighbor.
        frame(&mut style, pointer(at(0.25), true));
        frame(&mut style, vec![egui::Event::PointerMoved(at(1.2))]);
        assert_eq!(stops(&style)[0].percent, 74);
        frame(&mut style, vec![egui::Event::PointerMoved(at(0.42))]);
        frame(&mut style, pointer(at(0.42), false));
        assert_eq!(stops(&style)[0].percent, 42);
        let swap = test_button_center(&frame(&mut style, vec![]), "Reverse gradient colors");
        click(&mut style, swap);
        assert_eq!(stops(&style)[0].color, blue.color);
        assert_eq!(stops(&style)[1].percent, 58);
        click(&mut style, at(0.58));
        assert_eq!(stops(&style).len(), 1);
        click(&mut style, at(0.25));
        assert!(stops(&style).is_empty());

        click(&mut style, at(0.));
        pick(&mut style, "Orange preset");
        assert_eq!(style.fill, Some(theme_rgb(Color32::from_rgb(234, 88, 12))));
        click(&mut style, at(1.));
        pick(&mut style, "Green preset");
        let gradient = style.gradient.as_ref().unwrap();
        assert_eq!(gradient.end, theme_rgb(Color32::from_rgb(22, 163, 74)));
        assert_eq!(gradient.angle, 42.);
        assert!(gradient.stops.is_empty());

        // Inserting in the opposite order must also open the correct picker.
        click(&mut style, at(0.3));
        pick(&mut style, "Yellow preset");
        click(&mut style, at(0.7));
        pick(&mut style, "Violet preset");
        let violet = stops(&style)[1];
        assert_eq!(violet.color, theme_rgb(Color32::from_rgb(124, 58, 237)));
        for pressed in [true, false] {
            let mut events = pointer(at(0.3), pressed);
            if let egui::Event::PointerButton { button, .. } = &mut events[1] {
                *button = egui::PointerButton::Secondary;
            }
            frame(&mut style, events);
        }
        pick(&mut style, "Blue preset");
        assert_eq!(stops(&style)[0].color, blue.color);
        assert_eq!(stops(&style)[1], violet);
        assert_eq!(style.gradient.as_ref().unwrap().angle, 42.);
    }

    #[test]
    fn gradient_bar_taps_add_and_remove_only_intermediate_colors() {
        let ctx = egui::Context::default();
        let previous = theme::touch_target();
        theme::set_touch_target(44.);
        let mut gradient = ann::Gradient {
            end: [1.; 3],
            ..Default::default()
        };
        let mut start = [0.; 3];
        let frame = |gradient: &mut ann::Gradient, start: &mut [f32; 3], events| {
            let _ = ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.set_width(198.);
                        gradient_editor(ui, gradient, start);
                    });
                },
            );
        };
        frame(&mut gradient, &mut start, vec![]);
        let axis = ctx
            .data(|d| d.get_temp::<Rect>(egui::Id::new("gradient_axis")))
            .unwrap();
        for (point, expected) in [(0., 0), (1., 0), (0.5, 1), (0.5, 0)] {
            let pos = axis.left_center() + vec2(axis.width() * point, 0.);
            for (phase, pressed) in [
                (egui::TouchPhase::Start, true),
                (egui::TouchPhase::End, false),
            ] {
                let mut events = vec![egui::Event::Touch {
                    device_id: egui::TouchDeviceId(1),
                    id: egui::TouchId(1),
                    phase,
                    pos,
                    force: None,
                }];
                events.extend(pointer(pos, pressed));
                if !pressed {
                    events.push(egui::Event::PointerGone);
                }
                frame(&mut gradient, &mut start, events);
            }
            frame(&mut gradient, &mut start, vec![]);
            assert_eq!(gradient.stops.len(), expected);
            assert_eq!((start, gradient.end), ([0.; 3], [1.; 3]));
        }
        theme::set_touch_target(previous);
    }

    #[test]
    fn compact_drawing_controls_fit_narrow_panel_and_keep_all_patterns_clickable() {
        for dark in [false, true] {
            let ctx = egui::Context::default();
            ctx.set_theme(if dark {
                egui::ThemePreference::Dark
            } else {
                egui::ThemePreference::Light
            });
            let mut style = Style::default();
            let frame = |style: &mut Style, events| {
                ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(400., 500.))),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::Area::new(egui::Id::new("drawing_controls_test"))
                            .fixed_pos(pos2(12., 12.))
                            .show(ctx, |ui| {
                                ui.set_width(198.);
                                controls(ui, &Kind::Rectangle, style, false);
                                assert!(
                                    ui.min_rect().width() <= 198.1,
                                    "Controls expanded to {:?}",
                                    ui.min_rect()
                                );
                            });
                    },
                )
            };
            for _ in 0..3 {
                frame(&mut style, vec![]);
            }
            let preview = ctx
                .data(|d| d.get_temp::<Rect>(egui::Id::new("drawing_live_preview")))
                .unwrap();
            assert_eq!(preview.height(), 60.);
            assert_eq!(
                style,
                Style::default(),
                "Passive previews must not create edits"
            );
            style.opacity = 0.3333;
            let unchanged = style.clone();
            frame(&mut style, vec![]);
            assert_eq!(
                style, unchanged,
                "Preview must preserve fractional opacity exactly"
            );
            let mut last = None;
            for pattern in FillPattern::ALL {
                let id = egui::Id::new(("drawing_fill_pattern", pattern.label()));
                let rect = ctx.data(|d| d.get_temp::<Rect>(id)).unwrap();
                assert!(rect.left() >= preview.left() && rect.right() <= preview.right() + 0.1);
                if let Some(previous) = last {
                    assert!(rect.left() > previous);
                }
                last = Some(rect.right());
                frame(&mut style, pointer(rect.center(), true));
                frame(&mut style, pointer(rect.center(), false));
                assert_eq!(style.fill_pattern, pattern);
                assert!(style.fill.is_some());
                if matches!(pattern, FillPattern::Crosshatch | FillPattern::Gradient) {
                    frame(&mut style, vec![]);
                    let click = |style: &mut Style, id| {
                        let rect = ctx.data(|d| d.get_temp::<Rect>(id)).unwrap();
                        assert!(
                            rect.left() >= preview.left() && rect.right() <= preview.right() + 0.1
                        );
                        frame(style, pointer(rect.center(), true));
                        frame(style, pointer(rect.center(), false));
                    };
                    if pattern == FillPattern::Crosshatch {
                        click(
                            &mut style,
                            egui::Id::new(("drawing_property_slider", "Spacing")),
                        );
                        assert!(style.hatch_spacing.is_some_and(|s| s > 40. && s < 60.));
                        click(&mut style, egui::Id::new("drawing_spacing_auto"));
                        assert_eq!(style.hatch_spacing, None);
                    } else {
                        click(
                            &mut style,
                            egui::Id::new(("drawing_property_slider", "Angle")),
                        );
                        let start = style.fill.unwrap();
                        let gradient = style.gradient.clone().unwrap();
                        assert!((gradient.angle - 180.).abs() <= 5.);
                        click(&mut style, egui::Id::new("drawing_gradient_swap"));
                        assert_eq!(style.fill, Some(gradient.end));
                        assert_eq!(style.gradient.as_ref().unwrap().end, start);
                        assert_eq!(style.gradient.as_ref().unwrap().angle, gradient.angle);
                    }
                }
            }
            let none = ctx
                .data(|d| d.get_temp::<Rect>(egui::Id::new(("drawing_fill_pattern", "No fill"))))
                .unwrap();
            frame(&mut style, pointer(none.center(), true));
            frame(&mut style, pointer(none.center(), false));
            assert!(style.fill.is_none());
        }
    }

    #[test]
    fn callout_preview_fits_text_inside_its_body_and_clips_glyph_overhang() {
        let ctx = egui::Context::default();
        install_annotation_font(&ctx);
        let rect = Rect::from_min_size(pos2(12., 12.), vec2(162., 36.));
        let Kind::Callout { box_rect, .. } = Kind::callout("") else {
            unreachable!()
        };
        let body = Rect::from_min_max(
            rect.min + vec2(box_rect[0], box_rect[1]) * rect.size(),
            rect.min + vec2(box_rect[2], box_rect[3]) * rect.size(),
        );
        for size in [12., 24., 72.] {
            for text in [
                "Review: Orhan Gökçöl",
                "Check this detail",
                "İnceleme\nTamamlandı",
            ] {
                let output = ctx.run(egui::RawInput::default(), |ctx| {
                    let painter = ctx.layer_painter(egui::LayerId::new(
                        egui::Order::Foreground,
                        egui::Id::new("callout_preview_fit_test"),
                    ));
                    paint(
                        &painter,
                        rect,
                        Kind::callout(text),
                        Style {
                            font_size: size,
                            ..Default::default()
                        },
                    );
                });
                let shapes: Vec<_> = output
                    .shapes
                    .iter()
                    .filter_map(|shape| {
                        let egui::Shape::Text(text_shape) = &shape.shape else {
                            return None;
                        };
                        Some((shape.clip_rect, text_shape))
                    })
                    .collect();
                assert_eq!(shapes.len(), 1);
                let (clip, text_shape) = shapes[0];
                let text_bounds = Rect::from_min_size(text_shape.pos, text_shape.galley.size());
                assert!(
                    body.contains_rect(clip),
                    "Glyph clipping escaped the callout body: {clip:?}"
                );
                assert!(
                    clip.contains_rect(text_bounds),
                    "Preview text overflowed: {text_bounds:?} outside {clip:?}"
                );
                assert_eq!(text_shape.galley.job.text, text);
            }
        }
    }

    #[test]
    fn property_scrollbars_keep_controls_clear_and_page_width_stable_in_all_inspectors() {
        use eframe::App;
        for panel_width in [230., 254.] {
            for (case, scroll_id) in [
                (0, "new_annotation_properties"),
                (1, "annotation_properties"),
                (2, "group_properties"),
            ] {
                let ctx = egui::Context::default();
                ctx.enable_accesskit();
                // Exercise the portable menu's extra row on macOS too.
                ctx.data_mut(|data| data.insert_temp(egui::Id::new("preview_portable_menu"), true));
                let mut app =
                    Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
                app.new_blank(&ctx);
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
                while app.tabs[0].session.is_none() {
                    app.events(&ctx);
                    assert!(std::time::Instant::now() < deadline);
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                app.editor.mode = Mode::Draw;
                app.sidebar = false;
                app.inspector = true;
                let style = Style {
                    stroke: StrokeStyle::DashDot,
                    line_endings: Some(ann::LineEndings {
                        start: ann::LineEnd::ClosedArrow,
                        end: ann::LineEnd::FilledArrow,
                        size: 256.,
                    }),
                    ..Default::default()
                };
                let marks: Vec<_> = [
                    ([100., 100., 260., 200.], Tool::DoubleCurvedArrow),
                    ([300., 300., 450., 450.], Tool::DoubleSteppedArrow),
                ]
                .into_iter()
                .map(|(rect, tool)| {
                    Annotation::new(0, rect, tool_kind(tool).unwrap(), style.clone())
                })
                .collect();
                app.tabs[0]
                    .session
                    .as_mut()
                    .unwrap()
                    .commit(marks.clone())
                    .unwrap();
                if case == 0 {
                    app.editor.select_tool(Tool::DoubleCurvedArrow);
                    app.editor.style = style;
                    selection::set(&mut app.tabs[0], &mut app.editor, vec![]);
                } else {
                    app.editor.select_tool(Tool::Select);
                    selection::set(
                        &mut app.tabs[0],
                        &mut app.editor,
                        marks
                            .iter()
                            .take(case)
                            .map(|mark| mark.id.clone())
                            .collect(),
                    );
                }
                let revision = app.tabs[0].session.as_ref().unwrap().revision();
                ctx.data_mut(|data| {
                    data.insert_persisted(
                        egui::Id::new("annotation_inspector"),
                        egui::containers::panel::PanelState {
                            rect: Rect::from_min_size(
                                pos2(1100. - panel_width, 0.),
                                vec2(panel_width, 1800.),
                            ),
                        },
                    )
                });
                let frame = |app: &mut Viewer, height, events| {
                    ctx.run(
                        egui::RawInput {
                            screen_rect: Some(Rect::from_min_size(
                                pos2(0., 0.),
                                vec2(1100., height),
                            )),
                            events,
                            ..Default::default()
                        },
                        |ctx| app.update(ctx, &mut eframe::Frame::_new_kittest()),
                    )
                };
                let viewport = || {
                    ctx.data(|data| {
                        data.get_temp::<(Rect, egui::Vec2)>(egui::Id::new((
                            "property_scroll_viewport",
                            scroll_id,
                        )))
                    })
                    .unwrap()
                };
                let page = |app: &Viewer| {
                    ctx.read_response(egui::Id::new((app.tabs[0].id, 0_usize, "page_actions")))
                        .unwrap()
                        .rect
                };
                let check_bounds = |output: &egui::FullOutput| {
                    let (inner, _) = viewport();
                    let panel = egui::containers::panel::PanelState::load(
                        &ctx,
                        egui::Id::new("annotation_inspector"),
                    )
                    .unwrap()
                    .rect;
                    assert!(
                        (panel.width() - panel_width).abs() < 0.5,
                        "{scroll_id} grew from {panel_width} to {}",
                        panel.width()
                    );
                    assert!(
                        (inner.width() - (panel_width - 32.)).abs() < 0.5,
                        "The permanent gutter must preserve the old control width: {inner:?}"
                    );
                    assert!(
                        (panel.right() - inner.right() - 16.).abs() < 0.5,
                        "The scrollbar must occupy the old right padding"
                    );
                    let mut controls = vec![];
                    for id in [
                        egui::Id::new("drawing_live_preview"),
                        egui::Id::new(("drawing_head_combo", "Start")),
                        egui::Id::new(("drawing_head_combo", "End")),
                        egui::Id::new("drawing_head_size"),
                    ] {
                        controls.push(ctx.data(|data| data.get_temp::<Rect>(id)).unwrap());
                    }
                    for name in ["Ink", "Blue", "Green", "Coral", "Gold"] {
                        controls.push(
                            ctx.data(|data| {
                                data.get_temp::<Rect>(egui::Id::new(("color_swatch", name)))
                            })
                            .unwrap(),
                        );
                    }
                    for (_, node) in &output
                        .platform_output
                        .accesskit_update
                        .as_ref()
                        .unwrap()
                        .nodes
                    {
                        if matches!(
                            node.label(),
                            Some("Width" | "Opacity" | "Head size" | "Custom color")
                        ) && let Some(rect) = node.bounds()
                        {
                            controls.push(Rect::from_min_max(
                                pos2(rect.x0 as f32, rect.y0 as f32),
                                pos2(rect.x1 as f32, rect.y1 as f32),
                            ));
                        }
                    }
                    for control in controls {
                        assert!(
                            control.left() >= inner.left() - 0.5
                                && control.right() <= inner.right() + 0.5,
                            "{scroll_id} control {control:?} overlaps the gutter or clips at {inner:?}"
                        );
                    }
                };
                for _ in 0..4 {
                    frame(&mut app, 1800., vec![]);
                }
                let output = frame(&mut app, 1800., vec![]);
                check_bounds(&output);
                let (tall, content) = viewport();
                assert!(
                    content.y < tall.height(),
                    "Tall fixture must not need scrolling: {scroll_id}"
                );
                let page_width = page(&app).width();
                for _ in 0..4 {
                    frame(&mut app, 480., vec![]);
                }
                let output = frame(&mut app, 480., vec![]);
                check_bounds(&output);
                let (inner, content) = viewport();
                assert!(
                    content.y > inner.height(),
                    "Short fixture must overflow: {scroll_id}"
                );
                assert!(
                    (page(&app).width() - page_width).abs() < 0.5,
                    "Overflow must not reflow the PDF"
                );
                let before = ctx
                    .data(|data| data.get_temp::<Rect>(egui::Id::new("drawing_live_preview")))
                    .unwrap();
                // The 6pt solid rail starts after its permanent 4pt gap.
                let start = pos2(inner.right() + 7., inner.top() + 4.);
                for _ in 0..3 {
                    frame(&mut app, 480., vec![egui::Event::PointerMoved(start)]);
                }
                check_bounds(&frame(&mut app, 480., vec![]));
                assert!(
                    (page(&app).width() - page_width).abs() < 0.5,
                    "Hovering the rail must not resize the page"
                );
                frame(&mut app, 480., pointer(start, true));
                let end = pos2(start.x, inner.bottom() - 4.);
                frame(&mut app, 480., vec![egui::Event::PointerMoved(end)]);
                frame(&mut app, 480., pointer(end, false));
                let output = frame(&mut app, 480., vec![]);
                check_bounds(&output);
                let after = ctx
                    .data(|data| data.get_temp::<Rect>(egui::Id::new("drawing_live_preview")))
                    .unwrap();
                assert!(
                    after.top() < before.top() - 1.,
                    "Dragging the rail must really scroll {scroll_id}: {before:?} -> {after:?}"
                );
                assert!(
                    (page(&app).width() - page_width).abs() < 0.5,
                    "Dragging the rail must not resize the page"
                );
                assert_eq!(
                    app.tabs[0].session.as_ref().unwrap().revision(),
                    revision,
                    "Scrollbar gestures cannot edit the PDF"
                );
            }
        }
    }

    #[test]
    fn selected_arrow_head_changes_are_live_undoable_and_saved() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.new_blank(&ctx);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while app.tabs[0].session.is_none() {
            app.events(&ctx);
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        app.editor.mode = Mode::Draw;
        let original = Annotation::new(
            0,
            [100., 100., 260., 200.],
            tool_kind(Tool::DoubleCurvedArrow).unwrap(),
            Style::default(),
        );
        app.tabs[0]
            .session
            .as_mut()
            .unwrap()
            .commit(vec![original.clone()])
            .unwrap();
        app.tabs[0].selected_annotation = Some(original.id.clone());
        let frame = |app: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1100., 820.))),
                    events,
                    ..Default::default()
                },
                |ctx| app.annotation_inspector(ctx),
            )
        };
        for _ in 0..3 {
            frame(&mut app, vec![]);
        }
        let at = ctx
            .data(|data| data.get_temp::<Rect>(egui::Id::new(("drawing_head_combo", "Start"))))
            .unwrap()
            .center();
        frame(&mut app, pointer(at, true));
        frame(&mut app, pointer(at, false));
        for _ in 0..3 {
            frame(&mut app, vec![]);
        }
        let output = frame(&mut app, vec![]);
        let r = output
            .platform_output
            .accesskit_update
            .unwrap()
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some("Circle"))
            .unwrap()
            .1
            .bounds()
            .unwrap();
        let at = pos2(((r.x0 + r.x1) / 2.) as f32, ((r.y0 + r.y1) / 2.) as f32);
        frame(&mut app, vec![egui::Event::PointerMoved(at)]);
        frame(&mut app, pointer(at, true));
        frame(&mut app, pointer(at, false));
        let session = app.tabs[0].session.as_mut().unwrap();
        let endings = session.annotations[0]
            .style
            .line_endings
            .expect("Choosing Start Circle should update the selected arrow in the live Session");
        assert_eq!(endings.start, ann::LineEnd::Circle);
        assert_eq!(endings.end, ann::LineEnd::OpenArrow);
        let saved =
            ann::load(&lopdf::Document::load_mem(&session.snapshot_bytes().unwrap()).unwrap());
        assert_eq!(saved[0].style.line_endings, Some(endings));
        session.undo();
        assert_eq!(session.annotations, vec![original]);
    }

    #[test]
    fn selected_drawing_fill_and_corners_change_live_and_undo_restores_original() {
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.new_blank(&ctx);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while app.tabs[0].session.is_none() {
            app.events(&ctx);
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        app.editor.mode = Mode::Draw;
        let original = Annotation::new(
            0,
            [100., 100., 240., 180.],
            Kind::Rectangle,
            Style::default(),
        );
        app.tabs[0]
            .session
            .as_mut()
            .unwrap()
            .commit(vec![original.clone()])
            .unwrap();
        app.tabs[0].selected_annotation = Some(original.id.clone());
        let frame = |app: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1100., 820.))),
                    events,
                    ..Default::default()
                },
                |ctx| app.annotation_inspector(ctx),
            )
        };
        let revision = app.tabs[0].session.as_ref().unwrap().revision();
        for _ in 0..3 {
            frame(&mut app, vec![]);
        }
        assert_eq!(app.tabs[0].session.as_ref().unwrap().revision(), revision);
        let id = egui::Id::new(("drawing_fill_pattern", FillPattern::Crosshatch.label()));
        let rect = ctx.data(|d| d.get_temp::<Rect>(id)).unwrap();
        frame(&mut app, pointer(rect.center(), true));
        frame(&mut app, pointer(rect.center(), false));
        let session = app.tabs[0].session.as_mut().unwrap();
        assert_eq!(
            session.annotations[0].style.fill_pattern,
            FillPattern::Crosshatch
        );
        assert!(session.annotations[0].style.fill.is_some());
        let filled = session.annotations.clone();
        frame(&mut app, vec![]);
        let slider = ctx
            .data(|d| d.get_temp::<Rect>(egui::Id::new("drawing_corner_slider")))
            .unwrap();
        frame(&mut app, pointer(slider.center(), true));
        frame(&mut app, pointer(slider.center(), false));
        let session = app.tabs[0].session.as_mut().unwrap();
        let rounding = session.annotations[0].style.corner_rounding;
        assert!((1..100).contains(&rounding));
        let saved =
            ann::load(&lopdf::Document::load_mem(&session.snapshot_bytes().unwrap()).unwrap());
        assert_eq!(saved[0].style.corner_rounding, rounding);
        app.editor_undo(false);
        assert_eq!(app.tabs[0].session.as_ref().unwrap().annotations, filled);
        app.editor_undo(false);
        assert_eq!(
            app.tabs[0].session.as_ref().unwrap().annotations,
            vec![original]
        );
        assert!(app.editor.mode == Mode::Draw);
    }

    #[test]
    fn group_corner_changes_only_touch_shapes_with_corners() {
        let after = Style {
            corner_rounding: 70,
            ..Default::default()
        };
        for tool in [
            Tool::Rectangle,
            Tool::Polygon,
            Tool::Ellipse,
            Tool::Polyline,
            Tool::Line,
        ] {
            let mut a = Annotation::new(
                0,
                [0., 0., 90., 70.],
                tool_kind(tool).unwrap(),
                Style::default(),
            );
            apply_group_fill(&mut a, &Style::default(), &after);
            let expected = if matches!(tool, Tool::Rectangle | Tool::Polygon) {
                70
            } else {
                0
            };
            assert_eq!(a.style.corner_rounding, expected);
        }
    }

    #[test]
    fn group_fill_changes_reach_unfilled_shapes_and_leave_open_lines_alone() {
        let before = Style {
            fill: Some([1., 0., 0.]),
            ..Default::default()
        };
        let gradient = Style {
            fill_pattern: FillPattern::Gradient,
            gradient: Some(ann::Gradient {
                end: [0., 0., 1.],
                angle: 60.,
                stops: vec![fill::GradientStop {
                    percent: 25,
                    color: [0., 1., 0.],
                }],
            }),
            ..before.clone()
        };
        for tool in [Tool::Rectangle, Tool::Ellipse, Tool::Polygon, Tool::Line] {
            let mut a = Annotation::new(
                0,
                [0., 0., 50., 50.],
                tool_kind(tool).unwrap(),
                Style::default(),
            );
            apply_group_fill(&mut a, &before, &gradient);
            if tool == Tool::Line {
                assert_eq!(a.style, Style::default());
            } else {
                assert_eq!(a.style, gradient);
                let hatched = Style {
                    fill_pattern: FillPattern::Diagonal,
                    hatch_spacing: Some(14.),
                    ..gradient.clone()
                };
                apply_group_fill(&mut a, &gradient, &hatched);
                assert_eq!(a.style, hatched);
            }
        }
    }

    #[test]
    fn patterns_are_limited_to_closed_native_drawings() {
        for kind in [
            Kind::Text {
                text: "Text".into(),
            },
            Kind::Stamp {
                text: "Approved".into(),
            },
            Kind::Svg {
                source: String::new(),
                tint: false,
            },
        ] {
            assert!(!supports(&kind));
        }
        assert!(!tool_kind(Tool::Arrow).unwrap().supports_pattern_fill());
        assert!(!tool_kind(Tool::Pen).unwrap().supports_pattern_fill());
        assert!(tool_kind(Tool::Polygon).unwrap().supports_pattern_fill());
    }
}
