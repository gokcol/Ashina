//! Visual stroke and endpoint controls shared by the inspector and saved styles.
use super::*;
use ann::{LineEnd, LineEndings, LineOptions};

fn head_size(ui: &mut egui::Ui, endings: &mut LineEndings) -> Option<egui::Id> {
    let mut focus = None;
    ui.horizontal(|ui| {
        ui.label(RichText::new("Head size").size(12.).color(theme::muted()));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let response = ui::numeric_value(
                ui,
                egui::DragValue::new(&mut endings.size)
                    .range(0.5..=256.)
                    .clamp_existing_to_range(false)
                    .speed(0.5)
                    .max_decimals(1)
                    .suffix(" pt"),
            );
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::DragValue, ui.is_enabled(), "Head size")
            });
            #[cfg(test)]
            ui.ctx().data_mut(|data| {
                data.insert_temp(egui::Id::new("drawing_head_size"), response.rect)
            });
            if response.has_focus() {
                focus = Some(response.id);
            }
        });
    });
    ui.scope(|ui| {
        ui.spacing_mut().slider_width = ui.available_width();
        ui.spacing_mut().interact_size.y = 18.;
        let response = ui::numeric_slider(
            ui,
            egui::Slider::new(&mut endings.size, 0.5..=256.)
                .logarithmic(true)
                .clamping(egui::SliderClamping::Edits)
                .max_decimals(1)
                .show_value(false),
        );
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Slider, ui.is_enabled(), "Head size")
        });
        if response.has_focus() {
            focus = Some(response.id);
        }
    });
    focus
}

pub(super) fn apply_group_options(a: &mut Annotation, before: LineOptions, after: LineOptions) {
    let mut opts = a.style.line_options();
    if before.spacing != after.spacing {
        opts.spacing = after.spacing;
    }
    if before.amplitude != after.amplitude {
        opts.amplitude = after.amplitude;
    }
    if ann::line_endings(&a.kind, &a.style).is_some() {
        if before.start_color != after.start_color {
            opts.start_color = after.start_color;
        }
        if before.end_color != after.end_color {
            opts.end_color = after.end_color;
        }
        if before.start_size != after.start_size {
            opts.start_size = after.start_size;
        }
        if before.end_size != after.end_size {
            opts.end_size = after.end_size;
        }
    }
    a.style.set_line_options(opts);
}

fn sample_line() -> Kind {
    Kind::Line {
        start: [0., 0.5],
        end: [1., 0.5],
        arrow: false,
    }
}

/// One renderer for stroke and head swatches, including the paired dimension presets.
fn tile(
    ui: &mut egui::Ui,
    width: f32,
    selected: bool,
    label: &str,
    pattern: StrokeStyle,
    ends: Option<LineEndings>,
) -> egui::Response {
    let caption = match ends.map(|pair| pair.start) {
        Some(LineEnd::Dimension) => Some("Dimension"),
        Some(LineEnd::EngineeringDimension) => Some("Engineering"),
        _ => None,
    };
    let height = ui::target_size(if caption.is_some() { 44. } else { 30. });
    let (r, response) = ui.allocate_exact_size(vec2(width, height), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, ui.is_enabled(), selected, label)
    });
    ui.painter().rect_filled(
        r,
        6.,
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
            r,
            6.,
            Stroke::new(
                1.,
                if response.has_focus() {
                    theme::accent()
                } else {
                    theme::accent_line()
                },
            ),
            egui::StrokeKind::Inside,
        );
    }
    if ui.is_rect_visible(r) {
        let style = Style {
            color: theme_rgb(if selected {
                theme::accent()
            } else {
                theme::ink()
            }),
            width: 1.5,
            stroke: pattern,
            line_endings: ends,
            ..Default::default()
        };
        let mut inner = r.shrink2(vec2(6., 4.));
        if let Some(caption) = caption {
            ui.painter().text(
                inner.center_bottom(),
                egui::Align2::CENTER_BOTTOM,
                caption,
                egui::FontId::proportional(11.),
                color(style.color, 1.),
            );
            inner.max.y -= 14.;
        }
        paint(ui.painter(), inner, sample_line(), style);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn label(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(12.).color(theme::muted()));
}

/// Return a transient preview only. Hover must never create an edit or Undo entry.
pub(in crate::desktop) fn stroke_picker(
    ui: &mut egui::Ui,
    current: &mut StrokeStyle,
) -> Option<StrokeStyle> {
    let mut hover = None;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = vec2(4., 4.);
        let title = ui.horizontal(|ui| label(ui, "Style")).response.rect;
        let columns = if ui.available_width() >= 8. * ui::target_size(38.) + 28. {
            8
        } else {
            4
        };
        let stride = (ui.available_width() + 4.) / columns as f32;
        for row in StrokeStyle::ALL.chunks(columns) {
            ui.horizontal(|ui| {
                for (column, &pattern) in row.iter().enumerate() {
                    let column = column as f32;
                    let width = ((column + 1.) * stride).floor() - (column * stride).floor() - 4.;
                    let desc = format!("{} stroke style", pattern.label());
                    let hit = tile(ui, width, *current == pattern, &desc, pattern, None);
                    if hit.hovered() {
                        hover = Some(pattern);
                    }
                    if hit.on_hover_text(pattern.label()).clicked() {
                        *current = pattern;
                    }
                }
            });
        }
        ui.painter().text(
            pos2(ui.max_rect().right(), title.center().y),
            egui::Align2::RIGHT_CENTER,
            hover.unwrap_or(*current).label(),
            egui::FontId::proportional(12.),
            theme::ink(),
        );
    });
    hover
}

fn override_value(
    ui: &mut egui::Ui,
    caption: &str,
    value: &mut Option<f32>,
    default: f32,
    range: std::ops::RangeInclusive<f32>,
) -> Option<egui::Id> {
    let mut number = value.unwrap_or(default);
    let hit = ui::numeric_value(
        ui,
        egui::DragValue::new(&mut number)
            .speed(0.25)
            .max_decimals(1)
            .range(range)
            .clamp_existing_to_range(false)
            .suffix(" pt"),
    );
    hit.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::DragValue, ui.is_enabled(), caption)
    });
    if hit.changed() {
        *value = Some(number);
    }
    hit.has_focus().then_some(hit.id)
}

pub(super) fn pattern_options(ui: &mut egui::Ui, style: &mut Style) -> Option<egui::Id> {
    if style.stroke == StrokeStyle::Solid {
        return None;
    }
    let mut focus = None;
    let mut opts = style.line_options();
    let height = match style.stroke {
        StrokeStyle::Zigzag | StrokeStyle::Wave => Some("Amplitude"),
        StrokeStyle::CrossTicks => Some("Tick radius"),
        _ => None,
    };
    for (caption, field, default, range) in [
        (
            Some("Spacing"),
            &mut opts.spacing,
            style.stroke_spacing(),
            1.0..=100.,
        ),
        (
            height,
            &mut opts.amplitude,
            style.stroke_amplitude(),
            0.1..=50.,
        ),
    ] {
        let Some(caption) = caption else { continue };
        ui.horizontal(|ui| {
            label(ui, caption);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let reset = format!("Reset {} to automatic", caption.to_lowercase());
                if ui
                    .add_enabled(
                        field.is_some(),
                        ActionButton::new(Icon::Undo, &reset).compact(),
                    )
                    .clicked()
                {
                    *field = None;
                }
                focus = override_value(ui, caption, field, default, range).or(focus);
            });
        });
    }
    if opts != style.line_options() {
        style.set_line_options(opts);
    }
    focus
}

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Start,
    End,
}

impl Side {
    fn label(self) -> &'static str {
        match self {
            Self::Start => "Start",
            Self::End => "End",
        }
    }

    fn current(self, endings: LineEndings) -> LineEnd {
        match self {
            Self::Start => endings.start,
            Self::End => endings.end,
        }
    }

    fn single(self, mut endings: LineEndings, choice: LineEnd) -> LineEndings {
        match self {
            Self::Start => endings.start = choice,
            Self::End => endings.end = choice,
        }
        endings
    }

    fn choose(self, endings: LineEndings, choice: LineEnd) -> LineEndings {
        match choice {
            LineEnd::Dimension | LineEnd::EngineeringDimension => {
                LineEndings::dimension(choice == LineEnd::EngineeringDimension, endings.size)
            }
            _ => self.single(endings, choice),
        }
    }
}

fn picker(
    ui: &mut egui::Ui,
    width: f32,
    side: Side,
    endings: &mut LineEndings,
    hover: &mut Option<LineEndings>,
) {
    let blank = LineEndings {
        start: LineEnd::None,
        end: LineEnd::None,
        size: 11.,
    };
    let current = side.current(*endings);
    let (r, response) =
        ui.allocate_exact_size(vec2(width, ui::control_height()), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::ComboBox,
            ui.is_enabled(),
            format!("{} head", side.label()),
        )
    });
    #[cfg(test)]
    ui.ctx()
        .data_mut(|data| data.insert_temp(egui::Id::new(("drawing_head_combo", side.label())), r));
    ui.painter().rect_filled(
        r,
        6.,
        if response.hovered() {
            theme::control_hover()
        } else {
            theme::control()
        },
    );
    ui.painter().rect_stroke(
        r,
        6.,
        Stroke::new(
            1.,
            if response.has_focus() {
                theme::accent()
            } else {
                theme::line()
            },
        ),
        egui::StrokeKind::Inside,
    );
    let arrow = Rect::from_center_size(pos2(r.right() - 11., r.center().y), vec2(12., 12.));
    ui::draw_icon(ui.painter(), arrow, Icon::Down, theme::muted());
    let mut inner = r.shrink2(vec2(7., 5.));
    inner.max.x = arrow.left() - 4.;
    paint(
        ui.painter(),
        inner,
        sample_line(),
        Style {
            width: 1.5,
            color: theme_rgb(theme::ink()),
            line_endings: Some(side.single(blank, current)),
            ..Default::default()
        },
    );
    let hit = response
        .on_hover_text(format!("{} · {}", side.label(), current.label()))
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    egui::Popup::from_toggle_button_response(&hit)
        .width(204.)
        .show(|ui| {
            ui.set_width(204.);
            ui.spacing_mut().item_spacing = vec2(4., 4.);
            let recent_id = egui::Id::new("recent_line_heads");
            let recent = ui
                .data(|data| data.get_temp::<Vec<LineEnd>>(recent_id))
                .unwrap_or_default();
            let mut chosen = None;
            let mut preview = None;
            let mut option = |ui: &mut egui::Ui, choice: LineEnd, width: f32| {
                let pair = side.choose(*endings, choice);
                let hit = tile(
                    ui,
                    width,
                    pair == *endings,
                    choice.label(),
                    StrokeStyle::Solid,
                    Some(side.choose(blank, choice)),
                );
                if hit.hovered() || hit.has_focus() {
                    preview = Some(choice);
                }
                if hit.clicked() {
                    chosen = Some(choice);
                    ui.close();
                }
            };
            let heading = if recent.is_empty() {
                side.label()
            } else {
                "Recent"
            };
            let title = ui.horizontal(|ui| label(ui, heading)).response.rect;
            if !recent.is_empty() {
                ui.horizontal(|ui| {
                    for &choice in &recent {
                        option(ui, choice, 48.);
                    }
                });
                ui.separator();
            }
            let singles: Vec<_> = LineEnd::ALL
                .into_iter()
                .filter(|choice| {
                    !matches!(choice, LineEnd::Dimension | LineEnd::EngineeringDimension)
                        && !recent.contains(choice)
                })
                .collect();
            for row in singles.chunks(4) {
                ui.horizontal(|ui| {
                    for &choice in row {
                        option(ui, choice, 48.);
                    }
                });
            }
            label(ui, "Both ends");
            ui.horizontal(|ui| {
                option(ui, LineEnd::Dimension, 100.);
                option(ui, LineEnd::EngineeringDimension, 100.);
            });
            ui.painter().text(
                pos2(ui.max_rect().right(), title.center().y),
                egui::Align2::RIGHT_CENTER,
                preview.unwrap_or(current).label(),
                egui::FontId::proportional(12.),
                theme::ink(),
            );
            if let Some(choice) = chosen {
                *endings = side.choose(*endings, choice);
                if !matches!(choice, LineEnd::Dimension | LineEnd::EngineeringDimension) {
                    ui.data_mut(|data| {
                        let items = data.get_temp_mut_or_default::<Vec<LineEnd>>(recent_id);
                        items.retain(|&item| item != choice);
                        items.insert(0, choice);
                        items.truncate(4);
                    });
                }
            } else if let Some(choice) = preview {
                *hover = Some(side.choose(*endings, choice));
            }
        });
}

pub(super) fn heads(
    ui: &mut egui::Ui,
    kind: &Kind,
    style: &mut Style,
    hover: &mut Option<LineEndings>,
) -> Option<egui::Id> {
    let mut endings = ann::line_endings(kind, style)?;
    let before = endings;
    let options = style.line_options();
    let can_reverse = endings.start != endings.end
        || options.start_color != options.end_color
        || options.start_size != options.end_size;
    let reverse = ActionButton::new(Icon::Swap, "Reverse line endings").compact();
    let width = (ui.available_width() - reverse.width(ui)) / 2. - ui.spacing().item_spacing.x;
    ui.horizontal(|ui| {
        label(ui, "Start");
        ui.add_space(width + reverse.width(ui) - ui.min_rect().width());
        label(ui, "End");
    });
    ui.horizontal(|ui| {
        picker(ui, width, Side::Start, &mut endings, hover);
        if ui.add_enabled(can_reverse, reverse).clicked() {
            style.reverse_line(kind);
            if let Some(pair) = style.line_endings {
                endings = pair;
            }
        }
        picker(ui, width, Side::End, &mut endings, hover);
    });
    let mut focus = head_size(ui, &mut endings);
    if endings != before {
        style.line_endings = Some(endings);
    }
    if endings.start == LineEnd::None && endings.end == LineEnd::None {
        return focus;
    }
    let mut opts = style.line_options();
    egui::CollapsingHeader::new("Advanced")
        .id_salt("line_ends")
        .show(ui, |ui| {
            for (side, size, rgb) in [
                (Side::Start, &mut opts.start_size, &mut opts.start_color),
                (Side::End, &mut opts.end_size, &mut opts.end_color),
            ] {
                if side.current(endings) == LineEnd::None {
                    continue;
                }
                let caption = side.label();
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.;
                    label(ui, caption);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let reset = format!(
                            "Use shared size and stroke color for {}",
                            caption.to_lowercase()
                        );
                        if ui
                            .add_enabled(
                                size.is_some() || rgb.is_some(),
                                ActionButton::new(Icon::Undo, &reset).compact(),
                            )
                            .clicked()
                        {
                            *size = None;
                            *rgb = None;
                        }
                        let mut color = rgb.unwrap_or(style.color);
                        if ui::color_swatch(ui, &mut color, &format!("{caption} head color")) {
                            *rgb = Some(color);
                        }
                        focus = override_value(
                            ui,
                            &format!("{caption} head size"),
                            size,
                            endings.size,
                            0.5..=256.,
                        )
                        .or(focus);
                    });
                });
            }
        });
    if opts != style.line_options() {
        style.set_line_options(opts);
    }
    focus
}

pub(in crate::desktop) fn line_style_options(ui: &mut egui::Ui, style: &mut Style) {
    pattern_options(ui, style);
    heads(ui, &sample_line(), style, &mut None);
}
