//! Compact inspector for the selected line. Calibration defaults belong to the
//! open document, never to a global drawing tool or another document tab.
use super::{RichText, editing, egui, theme, ui};
use mypdf_milestone0::annotations::{
    Annotation,
    line_label::{self, LineLabel, Metrics, Orientation, Position, Unit},
};

fn focus_id(tab_id: u64, id: &str) -> egui::Id {
    egui::Id::new(("focus_line_label", tab_id, id))
}

pub(super) fn focus(ctx: &egui::Context, tab_id: u64, id: &str) {
    ctx.data_mut(|d| d.insert_temp(focus_id(tab_id, id), true));
    ctx.request_repaint();
}

fn calibration_id(tab_id: u64) -> egui::Id {
    egui::Id::new(("line_calibration", tab_id))
}

fn calibration(ctx: &egui::Context, tab_id: u64) -> (f64, Unit) {
    ctx.data(|d| d.get_temp::<(f64, Unit)>(calibration_id(tab_id)))
        .unwrap_or((1., Unit::default()))
}

fn remember(ctx: &egui::Context, tab_id: u64, label: &LineLabel) {
    ctx.data_mut(|d| d.insert_temp(calibration_id(tab_id), (label.scale, label.unit)));
}

pub(super) fn controls(ui: &mut egui::Ui, tab_id: u64, a: &mut Annotation) -> Option<egui::Id> {
    let metrics = Metrics::of(a)?;
    let edit = ui
        .ctx()
        .data_mut(|d| d.remove_temp::<bool>(focus_id(tab_id, &a.id)))
        .unwrap_or(false);
    let mut focus = None;
    let mut label = a
        .object
        .line_label
        .as_deref()
        .cloned()
        .unwrap_or_else(|| LineLabel {
            orientation: Orientation::FollowLine,
            ..Default::default()
        });
    ui.push_id(("line_label", tab_id, &a.id), |ui| {
        egui::CollapsingHeader::new("Label & measurement")
            .default_open(label.visible())
            .open(edit.then_some(true))
            .show(ui, |ui| {
                let input = ui.add(
                    egui::TextEdit::singleline(&mut label.text)
                        .hint_text("Add a label")
                        .desired_width(f32::INFINITY)
                        .margin(ui::FIELD_MARGIN)
                        .char_limit(LineLabel::MAX_CHARS),
                );
                if edit {
                    input.request_focus();
                    input.scroll_to_me(Some(egui::Align::Center));
                }
                if input.changed() {
                    label.text.retain(|c| !c.is_control());
                }
                if edit || input.has_focus() {
                    focus = Some(input.id);
                }
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .checkbox(&mut label.length, "Length")
                        .on_hover_text("Distance along the entire line")
                        .changed()
                        && label.length
                    {
                        (label.scale, label.unit) = calibration(ui.ctx(), tab_id);
                    }
                    ui.checkbox(&mut label.angle, "Angle").on_hover_text(
                        "Direction from start to end, counterclockwise from the right",
                    );
                });
                if label.length {
                    focus = length_controls(ui, tab_id, &mut label, metrics).or(focus);
                }
                if label.visible() {
                    focus = placement_controls(ui, &mut label).or(focus);
                    let positions = [Position::Above, Position::Inline, Position::Below];
                    let index = positions.iter().position(|p| *p == label.position).unwrap();
                    if let Some(i) = ui::segmented(ui, &["Above", "Inline", "Below"], index) {
                        label.position = positions[i];
                    }
                    along_line(ui, &mut label);
                    focus = editing::property_slider(
                        ui,
                        "Label size",
                        &mut label.size,
                        6.0..=48.,
                        " pt",
                    )
                    .or(focus);
                }
            });
    });
    if label.visible() {
        if a.object.line_label.as_deref() != Some(&label) {
            a.object.line_label = Some(Box::new(label));
        }
    } else {
        a.object.line_label = None;
    }
    focus
}

fn placement_controls(ui: &mut egui::Ui, label: &mut LineLabel) -> Option<egui::Id> {
    use Orientation::{Custom, FollowLine, Horizontal};
    let name = |orientation| match orientation {
        FollowLine => "Follow line",
        Horizontal => "Horizontal",
        Custom => "Custom",
    };
    ui.horizontal(|ui| {
        ui.label(RichText::new("Orientation").size(12.).color(theme::muted()));
        egui::ComboBox::from_id_salt("label_orientation")
            .selected_text(name(label.orientation))
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                for value in [FollowLine, Horizontal, Custom] {
                    ui.selectable_value(&mut label.orientation, value, name(value));
                }
            });
    });
    if label.orientation != Custom {
        return None;
    }
    // Display positive angles counterclockwise, just like the Angle measurement.
    let mut angle = -label.rotation;
    let focus = editing::property_slider(ui, "Rotation", &mut angle, -180.0..=180., "°");
    label.rotation = -angle;
    focus
}

fn along_line(ui: &mut egui::Ui, label: &mut LineLabel) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Along line").size(12.).color(theme::muted()));
        ui.spacing_mut().slider_width = ui.available_width();
        let mut position = label.along;
        let r = ui::numeric_slider(
            ui,
            egui::Slider::new(&mut position, 0.0..=1.)
                .show_value(false)
                .smart_aim(false),
        );
        r.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Slider, ui.is_enabled(), "Along line")
        });
        if r.double_clicked() {
            label.along = 0.5;
        } else if r.changed() {
            label.along = if r.dragged() && (position - 0.5).abs() < 0.035 {
                0.5
            } else {
                position
            };
        }
        r.on_hover_text(
            "Drag the label on the page or slide it here. Double-click the slider to center.",
        );
    });
}

/// Capture the on-path anchor at press time. Moving from anywhere in the
/// text then preserves both the grab offset and the chosen side of the line.
#[derive(Clone, Copy)]
pub(super) struct LabelDrag {
    anchor: [f32; 2],
    length: f32,
}

impl LabelDrag {
    pub(super) fn begin(a: &Annotation, p: [f32; 2]) -> Option<Self> {
        let placement = line_label::placement(a)?;
        if !line_label::hit(placement.rect, placement.rotation, p, 0.) {
            return None;
        }
        Some(Self {
            anchor: placement.anchor,
            length: Metrics::of(a)?.points as f32,
        })
    }

    pub(super) fn update(self, a: &mut Annotation, start: [f32; 2], p: [f32; 2], scale: f32) {
        let target = [
            self.anchor[0] + (p[0] - start[0]),
            self.anchor[1] + (p[1] - start[1]),
        ];
        if let Some(along) = line_label::project_fraction(a, target)
            && let Some(label) = &mut a.object.line_label
        {
            let snap = (6. / (self.length * scale)).min(0.08);
            label.along = if (along - 0.5).abs() <= snap {
                0.5
            } else {
                along
            };
        }
    }
}

fn length_controls(
    ui: &mut egui::Ui,
    tab_id: u64,
    label: &mut LineLabel,
    metrics: Metrics,
) -> Option<egui::Id> {
    let mut focus = None;
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Units").size(12.).color(theme::muted()));
        let old = label.unit;
        egui::ComboBox::from_id_salt("units")
            .selected_text(label.unit.symbol())
            .width(60.)
            .show_ui(ui, |ui| {
                for unit in Unit::ALL {
                    ui.selectable_value(&mut label.unit, unit, unit.symbol());
                }
            });
        if old != label.unit {
            // Changing display units on an old measurement must not overwrite
            // the scale established by a subsequent calibration.
            let (scale, _) = calibration(ui.ctx(), tab_id);
            ui.ctx()
                .data_mut(|d| d.insert_temp(calibration_id(tab_id), (scale, label.unit)));
        }
        let scale = if label.scale == 1. {
            "Actual size".to_owned()
        } else if label.scale < 0.0001 {
            format!("1 : {:.2e}", label.scale)
        } else {
            format!("1 : {:.6}", label.scale)
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_owned()
        };
        ui.label(RichText::new(scale).size(12.).color(theme::muted()));
    });
    ui.collapsing("Calibrate scale", |ui| {
        ui.label(
            RichText::new(
                "Enter this line’s real length to set the scale for new measurements in this tab.",
            )
            .size(12.)
            .color(theme::muted()),
        );
        let id = ui.id().with("actual_length");
        let mut value = ui
            .ctx()
            .data_mut(|d| d.remove_temp::<String>(id))
            .unwrap_or_default();
        ui.horizontal_wrapped(|ui| {
            let r = ui.add(
                egui::TextEdit::singleline(&mut value)
                    .hint_text("Length")
                    .desired_width(65.)
                    .char_limit(18),
            );
            if r.has_focus() {
                focus = Some(r.id);
            }
            ui.label(label.unit.symbol());
            let scale = value
                .trim()
                .replace(',', ".")
                .parse()
                .ok()
                .and_then(|actual| label.calibration(metrics.points, actual));
            let apply = ui.add_enabled(scale.is_some(), egui::Button::new("Apply"));
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if let Some(scale) = scale
                && (apply.clicked() || enter)
            {
                label.scale = scale;
                remember(ui.ctx(), tab_id, label);
                value.clear();
            }
        });
        if label.scale != 1. && ui.small_button("Reset to actual size").clicked() {
            label.scale = 1.;
            remember(ui.ctx(), tab_id, label);
            value.clear();
        }
        if !value.is_empty() {
            ui.ctx().data_mut(|d| d.insert_temp(id, value));
        }
    });
    focus
}

#[cfg(test)]
mod tests {
    use super::*;
    use mypdf_milestone0::annotations::{Kind, Style};

    fn line() -> Annotation {
        Annotation::new(
            0,
            [0., 0., 144., 18.],
            Kind::Line {
                start: [0., 0.5],
                end: [1., 0.5],
                arrow: true,
            },
            Style::default(),
        )
    }

    #[test]
    fn calibration_is_scoped_to_one_open_document() {
        let ctx = egui::Context::default();
        let mut label = LineLabel {
            length: true,
            unit: Unit::Ft,
            scale: 6.,
            ..Default::default()
        };
        remember(&ctx, 4, &label);
        assert_eq!(calibration(&ctx, 4), (6., Unit::Ft));
        assert_eq!(calibration(&ctx, 5), (1., Unit::Mm));
        label.scale = 1.;
        remember(&ctx, 4, &label);
        assert_eq!(calibration(&ctx, 4), (1., Unit::Ft));
    }

    #[test]
    fn double_click_focus_accepts_typing_without_an_empty_edit() {
        let mut a = line();
        let ctx = egui::Context::default();
        let frame = |a: &mut Annotation, events: Vec<egui::Event>| {
            let mut focused = None;
            let _ = ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::Area::new(egui::Id::new("label_inspector")).show(ctx, |ui| {
                        ui.set_width(198.);
                        focused = controls(ui, 8, a);
                        assert!(
                            ui.min_size().x <= 199.,
                            "line inspector exceeds 198 pt: {:?}",
                            ui.min_size()
                        );
                    });
                },
            );
            focused
        };
        assert!(frame(&mut a, vec![]).is_none());
        focus(&ctx, 8, &a.id);
        assert!(frame(&mut a, vec![]).is_some());
        assert!(a.object.line_label.is_none());
        assert!(frame(&mut a, vec![egui::Event::Text("Height".into())]).is_some());
        let label = a.object.line_label.as_mut().unwrap();
        assert_eq!(label.text, "Height");
        assert_eq!(label.orientation, Orientation::FollowLine);
        label.orientation = Orientation::Custom;
        label.rotation = -32.;
        frame(&mut a, vec![]);
        assert_eq!(a.object.line_label.unwrap().rotation, -32.);
    }
}
