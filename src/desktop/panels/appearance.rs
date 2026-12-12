//! Floating panel chrome and its miniature previews in Appearance.
use super::*;

// egui raises a floating area on press, including presses on its child controls.
// Ignore unrelated windows and the retained layers of minimized panels.
fn front_panel(ctx: &egui::Context) -> Option<Id> {
    let panels = [Side::Left.id(), Side::Right.id()];
    ctx.memory(|memory| {
        memory
            .layer_ids()
            .filter(|layer| panels.contains(&layer.id) && memory.areas().is_visible(layer))
            .last()
            .map(|layer| layer.id)
    })
}

pub(super) fn paint(ui: &Ui, rect: Rect, bar: Rect, moving: bool) {
    let dark = theme::is_dark();
    let colors = theme::panel_tint().colors(dark);
    let active = moving || front_panel(ui.ctx()) == Some(ui.layer_id().id);
    let painter = ui.painter();
    let shadows = painter.with_clip_rect(ui.ctx().available_rect());
    // A close shadow defines the perimeter even on a white page. Only the
    // broad shadow lifts while dragging, so the panel's geometry stays put.
    let (offset, blur, alpha) = if moving { (15, 34, 68) } else { (10, 26, 50) };
    for (y, blur, alpha) in [(2, 5, 32), (offset, blur, alpha)] {
        let shadow = egui::epaint::Shadow {
            offset: [0, y],
            blur,
            spread: 0,
            color: if dark {
                Color32::from_black_alpha(alpha * 2)
            } else {
                Color32::from_rgba_unmultiplied(18, 31, 53, alpha)
            },
        };
        shadows.add(shadow.as_shape(rect, 12));
    }
    let border = if active { colors.active } else { colors.border };
    surface(painter, rect, bar, 12, colors, Stroke::new(1_f32, border));
}

fn surface(
    painter: &egui::Painter,
    rect: Rect,
    bar: Rect,
    radius: u8,
    colors: theme::PanelColors,
    stroke: Stroke,
) {
    painter.rect_filled(rect, radius, colors.body);
    let top = egui::CornerRadius {
        nw: radius,
        ne: radius,
        ..Default::default()
    };
    painter.rect_filled(bar, top, colors.bar);
    painter.hline(
        bar.x_range(),
        bar.bottom(),
        Stroke::new(1_f32, colors.bar.lerp_to_gamma(colors.border, 0.55)),
    );
    painter.rect_stroke(rect, radius, stroke, egui::StrokeKind::Inside);
}

fn preview(ui: &mut Ui, tint: theme::PanelTint, size: Vec2) -> egui::Response {
    let selected = tint == theme::panel_tint();
    let colors = tint.colors(theme::is_dark());
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::Button,
            ui.is_enabled(),
            selected,
            tint.name(),
        )
    });
    let bar = Rect::from_min_size(rect.min, vec2(size.x, 21.));
    let stroke = if selected || response.has_focus() {
        Stroke::new(2_f32, theme::accent())
    } else if response.hovered() {
        Stroke::new(1.5_f32, colors.active)
    } else {
        Stroke::new(1_f32, colors.border)
    };
    let painter = ui.painter();
    surface(painter, rect, bar, 9, colors, stroke);
    for x in [10., 14.] {
        for y in [-3.5, 0., 3.5] {
            painter.circle_filled(bar.left_center() + vec2(x, y), 1., theme::muted());
        }
    }
    if selected {
        let center = bar.right_center() - vec2(14., 0.);
        painter.circle_filled(center, 7., theme::accent());
        ui::draw_icon(
            painter,
            Rect::from_center_size(center, Vec2::splat(11.)),
            Icon::Check,
            theme::on_accent(),
        );
    }
    painter.text(
        pos2(rect.center().x, (bar.bottom() + rect.bottom()) / 2.),
        egui::Align2::CENTER_CENTER,
        tint.name(),
        ui::strong(ui, 12.),
        theme::ink(),
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn settings(ui: &mut Ui) -> Option<theme::PanelTint> {
    let mut change = None;
    let gap = 8.;
    let columns = (((ui.available_width() + gap) / (88. + gap)) as usize)
        .clamp(1, theme::PanelTint::ALL.len());
    let inline = ui.available_width() >= 620.;
    let height = ui::target_size(48.);
    let heading = |ui: &mut Ui| {
        ui.label(RichText::new("Floating panels").font(ui::strong(ui, 13.)));
    };
    if !inline {
        heading(ui);
    }
    for row in theme::PanelTint::ALL.chunks(columns) {
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), height),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = gap;
                if inline {
                    heading(ui);
                    ui.add_space(6.);
                }
                let width = (ui.available_width() + gap) / columns as f32 - gap;
                for &tint in row {
                    if preview(ui, tint, vec2(width, height)).clicked()
                        && tint != theme::panel_tint()
                    {
                        change = Some(tint);
                    }
                }
            },
        );
    }
    change
}
