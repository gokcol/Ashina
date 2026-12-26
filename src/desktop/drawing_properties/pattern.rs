//! Drag a crest or tick to shape the pattern. The captions open precise
//! point controls, so small changes never depend on pointer accuracy.
use super::*;
use egui::{Key, PointerButton, Pos2};

/// Magnify fine adjustments while keeping the entire range in a narrow inspector.
#[derive(Clone, Copy)]
struct Axis {
    caption: &'static str,
    min: f32,
    max: f32,
    extent: f32,
}

#[derive(Clone, Copy)]
struct Drag {
    press: Pos2,
    initial: LineOptions,
    x: f32,
    y: f32,
}

impl Axis {
    fn pixels(self, value: f32) -> f32 {
        self.extent * (value / self.max).min(1.).sqrt()
    }

    fn drag(self, original: Option<f32>, initial: f32, delta: f32) -> Option<f32> {
        // Leave an automatic value linked to the stroke width on the untouched
        // axis. Dragging back to the press position also restores that link.
        if delta.abs() < 1. || initial >= self.max && delta > 0. {
            return original;
        }
        let ratio = ((self.pixels(initial) + delta) / self.extent).clamp(0., 1.);
        let value = ((ratio * ratio * self.max * 10.).round() / 10.).max(self.min);
        if value == initial {
            original
        } else {
            Some(value)
        }
    }

    fn nudge(
        self,
        i: &mut egui::InputState,
        value: &mut Option<f32>,
        initial: f32,
        keys: [Key; 2],
    ) {
        for (key, step) in keys.into_iter().zip([-0.1, 0.1]) {
            if i.consume_key(egui::Modifiers::NONE, key) && (step < 0. || initial < self.max) {
                *value = Some((initial + step).clamp(self.min, self.max));
            }
        }
    }
}

pub(in super::super) fn pattern_options(ui: &mut egui::Ui, style: &mut Style) -> Option<egui::Id> {
    let (height, name) = match style.stroke {
        StrokeStyle::Solid => return None,
        StrokeStyle::Zigzag | StrokeStyle::Wave => {
            (Some("Amplitude"), "Adjust spacing and amplitude")
        }
        StrokeStyle::CrossTicks => (Some("Tick radius"), "Adjust spacing and tick radius"),
        _ => (None, "Adjust spacing"),
    };
    let spacing = Axis {
        caption: "Spacing",
        min: 1.,
        max: 100.,
        extent: (ui.available_width() * 0.62).clamp(40., 144.),
    };
    let vertical = height.map(|caption| Axis {
        caption,
        min: 0.1,
        max: 50.,
        extent: 24.,
    });
    let size = vec2(
        ui.available_width(),
        if vertical.is_some() { 82. } else { 46. },
    );
    let (rect, hit) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
    let mut options = style.line_options();
    let mut focus = hit.has_focus().then_some(hit.id);
    hit.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), name));
    ui.ctx().accesskit_node_builder(hit.id, |node| {
        node.set_description("Use arrow keys to adjust the pattern. Activate to restore automatic spacing and height.");
    });
    let cursor = if hit.dragged() {
        egui::CursorIcon::Grabbing
    } else {
        egui::CursorIcon::Grab
    };
    let hit = hit.on_hover_and_drag_cursor(cursor);
    let hint = if vertical.is_some() {
        "Drag sideways for spacing, up or down for height"
    } else {
        "Drag sideways for spacing"
    };
    let hit = hit.on_hover_text(format!("{hint} · Double-click to reset"));
    let key = hit.id.with("pattern_drag");
    if hit.drag_started_by(PointerButton::Primary)
        && let Some(press) = ui.input(|i| i.pointer.press_origin())
    {
        let drag = Drag {
            press,
            initial: options,
            x: style.stroke_spacing(),
            y: style.stroke_amplitude(),
        };
        ui.data_mut(|d| d.insert_temp(key, drag));
    }
    if (hit.dragged_by(PointerButton::Primary) || hit.drag_stopped_by(PointerButton::Primary))
        && let Some(drag) = ui.data(|d| d.get_temp::<Drag>(key))
        && let Some(end) = hit.interact_pointer_pos()
    {
        let mut delta = end - drag.press;
        // A slight wobble during a horizontal drag shouldn't pin an automatic height.
        if delta.y.abs() < (delta.x.abs() * 0.2).min(3.) {
            delta.y = 0.;
        } else if delta.x.abs() < (delta.y.abs() * 0.2).min(3.) {
            delta.x = 0.;
        }
        options.spacing = spacing.drag(drag.initial.spacing, drag.x, delta.x);
        if let Some(axis) = vertical {
            options.amplitude = axis.drag(drag.initial.amplitude, drag.y, -delta.y);
        }
    }
    if hit.has_focus() {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                hit.id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: vertical.is_some(),
                    ..Default::default()
                },
            )
        });
        ui.input_mut(|i| {
            spacing.nudge(
                i,
                &mut options.spacing,
                style.stroke_spacing(),
                [Key::ArrowLeft, Key::ArrowRight],
            );
            if let Some(axis) = vertical {
                axis.nudge(
                    i,
                    &mut options.amplitude,
                    style.stroke_amplitude(),
                    [Key::ArrowDown, Key::ArrowUp],
                );
            }
        });
    }
    if hit.double_clicked() || hit.clicked() && !hit.clicked_by(PointerButton::Primary) {
        options.spacing = None;
        if vertical.is_some() {
            options.amplitude = None;
        }
    }

    ui.horizontal(|ui| {
        let width = if vertical.is_some() {
            (ui.available_width() - ui.spacing().item_spacing.x) * 0.5
        } else {
            ui.available_width()
        };
        focus = precise(
            ui,
            width,
            spacing,
            &mut options.spacing,
            style.stroke_spacing(),
            false,
        )
        .or(focus);
        if let Some(axis) = vertical {
            focus = precise(
                ui,
                width,
                axis,
                &mut options.amplitude,
                style.stroke_amplitude(),
                true,
            )
            .or(focus);
        }
    });
    if options != style.line_options() {
        style.set_line_options(options);
    }
    if ui.is_rect_visible(rect) {
        paint_pattern(ui, &hit, rect, style, spacing, vertical);
    }
    focus
}

fn precise(
    ui: &mut egui::Ui,
    width: f32,
    axis: Axis,
    value: &mut Option<f32>,
    default: f32,
    vertical: bool,
) -> Option<egui::Id> {
    let (rect, hit) =
        ui.allocate_exact_size(vec2(width, ui::target_size(22.)), egui::Sense::click());
    hit.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), axis.caption)
    });
    ui.ctx().accesskit_node_builder(hit.id, |node| {
        node.set_has_popup(egui::accesskit::HasPopup::Dialog);
        node.set_description(format!("{default:.1} pt"));
    });
    let hit = hit
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(format!(
            "{} · {default:.1} pt · Click to set precisely",
            axis.caption
        ));
    if hit.hovered() || hit.has_focus() {
        ui.painter().rect_filled(rect, 6., theme::accent_soft());
    }
    let text = ui.painter().text(
        rect.center() + vec2(9., 0.),
        egui::Align2::CENTER_CENTER,
        axis.caption,
        FontId::proportional(12.),
        theme::muted(),
    );
    let mark = text.left_center() - vec2(11., 0.);
    let len = if vertical { vec2(0., 6.) } else { vec2(6., 0.) };
    dimension(ui.painter(), mark - len, mark + len);
    let mut focus = None;
    egui::Popup::from_toggle_button_response(&hit)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .width(132.)
        .show(|ui| {
            label(ui, axis.caption);
            ui.horizontal(|ui| {
                focus = override_value(ui, axis.caption, value, default, axis.min..=axis.max);
                let reset = format!("Reset {} to automatic", axis.caption.to_lowercase());
                if ui
                    .add_enabled(
                        value.is_some(),
                        ActionButton::new(Icon::Undo, &reset).compact(),
                    )
                    .clicked()
                {
                    *value = None;
                }
            });
        });
    focus
}

fn dimension(p: &egui::Painter, a: Pos2, b: Pos2) {
    let stroke = Stroke::new(1.25, theme::accent());
    p.line_segment([a, b], stroke);
    let dir = (b - a).normalized() * 3.;
    for (end, v) in [(a, dir), (b, -dir)] {
        p.line_segment([end, end + v + v.rot90()], stroke);
        p.line_segment([end, end + v - v.rot90()], stroke);
    }
}

fn paint_pattern(
    ui: &egui::Ui,
    hit: &egui::Response,
    rect: Rect,
    style: &Style,
    x: Axis,
    y: Option<Axis>,
) {
    let active = hit.dragged() || hit.has_focus();
    ui.painter().rect(
        rect,
        7.,
        theme::control(),
        Stroke::new(
            1.,
            if active || hit.hovered() {
                theme::accent_line()
            } else {
                theme::line()
            },
        ),
        egui::StrokeKind::Inside,
    );
    let p = ui
        .painter()
        .with_clip_rect(ui.clip_rect().intersect(rect.shrink2(vec2(5., 2.))));
    let gap = x.pixels(style.stroke_spacing());
    let height = y.map_or(0., |axis| axis.pixels(style.stroke_amplitude()));
    let origin = rect.center() - vec2(x.extent / 2., 5.);
    let handle = origin + vec2(gap, -height);
    let measure = rect.bottom() - 10.;
    let guide = Stroke::new(1., theme::line());
    for xx in [origin.x, handle.x] {
        p.line_segment([pos2(xx, handle.y), pos2(xx, measure)], guide);
    }
    if y.is_some() {
        p.line_segment(
            [
                rect.left_center() - vec2(0., 5.),
                rect.right_center() - vec2(0., 5.),
            ],
            guide,
        );
        let tip = pos2(origin.x, handle.y);
        let accent = Stroke::new(1.25, theme::accent());
        p.line_segment([origin, tip], accent);
        p.line_segment([origin - vec2(3., 0.), origin + vec2(3., 0.)], accent);
        p.line_segment([tip - vec2(3., 0.), tip + vec2(3., 0.)], accent);
    }
    dimension(&p, pos2(origin.x, measure), pos2(handle.x, measure));

    // Use the PDF stroke engine, enlarged and clipped around an exact number
    // of periods. The handle always sits on the same crest, tick or dash edge.
    let width = 2.25;
    let (period, lead) = match style.stroke {
        StrokeStyle::Wave | StrokeStyle::Zigzag => (gap, 0.75 * gap),
        StrokeStyle::CrossTicks => (gap, 0.5 * gap),
        _ => {
            let dash = style
                .stroke
                .dash_array_with_spacing(width, Some(gap))
                .unwrap();
            (dash.iter().sum(), dash[0])
        }
    };
    let left = origin.x - lead - ((origin.x - rect.left()) / period).ceil() * period;
    let length = (((rect.right() - left) / period).ceil() + 0.0001) * period;
    let ink = color(style.color, 1.);
    let ink = if (ink.intensity() - theme::control().intensity()).abs() < 0.18 {
        theme::ink()
    } else {
        ink
    };
    for piece in mypdf_milestone0::stroke::path_with_options(
        vec![[0., 0.], [length, 0.]],
        false,
        width,
        style.stroke,
        Some(gap),
        Some(height),
    ) {
        let point = |[x, y]: ann::Point2| pos2(left + x, origin.y + y);
        match piece {
            Primitive::Path { points, .. } => {
                annotation_geometry::paint_outline(
                    &p,
                    points.into_iter().map(point).collect(),
                    false,
                    Stroke::new(width, ink),
                );
            }
            Primitive::Dot { center } => {
                p.circle_filled(point(center), width * 0.5, ink);
            }
            _ => {}
        }
    }
    p.circle_filled(handle, 9., theme::accent().gamma_multiply(0.16));
    p.circle(
        handle,
        6.,
        if active {
            theme::accent()
        } else {
            theme::surface()
        },
        Stroke::new(2., theme::accent()),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::tests::{click_event, test_button_center};

    fn frame(ctx: &egui::Context, style: &mut Style, events: Vec<egui::Event>) -> egui::FullOutput {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(320., 300.))),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::Area::new(egui::Id::new("pattern_test"))
                    .fixed_pos(pos2(8., 8.))
                    .show(ctx, |ui| {
                        ui.set_width(198.);
                        pattern_options(ui, style);
                        assert!(ui.min_rect().width() <= 198.1);
                    });
            },
        )
    }

    #[test]
    fn drag_only_changes_the_moved_axes_and_double_click_restores_automatic() {
        for stroke in StrokeStyle::ALL
            .into_iter()
            .filter(|s| *s != StrokeStyle::Solid)
        {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let mut style = Style {
                stroke,
                ..Default::default()
            };
            style.set_line_options(LineOptions {
                start_size: Some(15.),
                end_color: Some([0.3, 0.1, 0.8]),
                ..Default::default()
            });
            let before = style.clone();
            frame(&ctx, &mut style, vec![]);
            let out = frame(&ctx, &mut style, vec![]);
            let caption = match stroke {
                StrokeStyle::Wave | StrokeStyle::Zigzag => "Adjust spacing and amplitude",
                StrokeStyle::CrossTicks => "Adjust spacing and tick radius",
                _ => "Adjust spacing",
            };
            let at = test_button_center(&out, caption);
            let drag = |style: &mut Style, delta| {
                frame(&ctx, style, click_event(at, true));
                frame(&ctx, style, vec![egui::Event::PointerMoved(at + delta)]);
                frame(&ctx, style, click_event(at + delta, false));
            };
            drag(&mut style, vec2(12., 1.5));
            assert!(style.stroke_spacing() > before.stroke_spacing());
            assert!(style.line_options().amplitude.is_none());
            let x = style.line_options().spacing;
            drag(&mut style, vec2(0., -10.));
            assert_eq!(style.line_options().spacing, x);
            assert_eq!(
                style.stroke_amplitude() > before.stroke_amplitude(),
                caption != "Adjust spacing"
            );
            for _ in 0..2 {
                frame(&ctx, &mut style, click_event(at, true));
                frame(&ctx, &mut style, click_event(at, false));
            }
            assert_eq!(style, before);
        }
    }

    #[test]
    fn precise_caption_popup_resets_one_axis_and_preserves_the_other() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        ctx.style_mut(|style| style.animation_time = 0.);
        let mut style = Style {
            stroke: StrokeStyle::Wave,
            ..Default::default()
        };
        style.set_line_options(LineOptions {
            spacing: Some(7.),
            amplitude: Some(6.),
            ..Default::default()
        });
        for text in ["Spacing", "Reset spacing to automatic"] {
            frame(&ctx, &mut style, vec![]);
            let at = test_button_center(&frame(&ctx, &mut style, vec![]), text);
            frame(&ctx, &mut style, click_event(at, true));
            frame(&ctx, &mut style, click_event(at, false));
        }
        assert_eq!(style.line_options().spacing, None);
        assert_eq!(style.line_options().amplitude, Some(6.));
    }
}
