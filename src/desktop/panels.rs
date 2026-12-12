//! One placement per side, independent of the active document and tool.
//! The same controls render in either their original SidePanel or an overlay.
use super::*;
use egui::{Id, Pos2, Sense, Ui, Vec2};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Placement {
    floating: bool,
    position: Option<[f32; 2]>,
    size: Option<[f32; 2]>,
    #[serde(skip)]
    collapsed: bool,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Layout {
    left: Placement,
    right: Placement,
    // The docked inspectors have different width ranges and internal IDs.
    widths: BTreeMap<String, f32>,
}

fn layout<R>(ctx: &egui::Context, f: impl FnOnce(&mut Layout) -> R) -> R {
    ctx.data_mut(|d| f(d.get_temp_mut_or_default(Id::new("workspace_panels"))))
}

impl Layout {
    pub(super) fn restore(&self, ctx: &egui::Context) {
        layout(ctx, |current| *current = self.clone());
    }

    pub(super) fn capture(ctx: &egui::Context) -> Self {
        layout(ctx, |current| current.clone())
    }
}

pub(super) fn docked_visibility(ctx: &egui::Context, left: bool, right: bool) -> (bool, bool) {
    layout(ctx, |l| {
        (left && !l.left.floating, right && !l.right.floating)
    })
}

#[derive(Clone, Copy, PartialEq, Hash)]
enum Side {
    Left,
    Right,
}

impl Side {
    fn placement(self, state: &mut Layout) -> &mut Placement {
        match self {
            Self::Left => &mut state.left,
            Self::Right => &mut state.right,
        }
    }

    fn id(self) -> Id {
        Id::new(("floating_panel", self))
    }

    fn label(self) -> &'static str {
        match self {
            Self::Left => "left panel",
            Self::Right => "right panel",
        }
    }

    fn float_button(self, ui: &mut Ui) {
        let label = format!("Float {}", self.label());
        if ui
            .add(ActionButton::new(Icon::Unpin, &label).compact())
            .on_hover_text(label)
            .clicked()
        {
            layout(ui.ctx(), |l| self.placement(l).floating = true);
            ui.ctx().request_repaint();
        }
    }
}

/// Reserve the actions first so a long tool or collection name can never
/// push the pin or the close button out of a narrow inspector.
pub(super) fn header<R>(ui: &mut Ui, text: &str, actions: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let result = actions(ui);
            if !layout(ui.ctx(), |l| l.right.floating) {
                Side::Right.float_button(ui);
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let title = RichText::new(text)
                    .font(ui::strong(ui, 17.))
                    .color(theme::ink());
                ui.add(egui::Label::new(title).truncate());
            });
            result
        })
        .inner
    })
    .inner
}

pub(super) fn heading(ui: &mut Ui, text: &str) {
    header(ui, text, |_| {});
}

pub(super) fn closable_heading(ui: &mut Ui, text: &str, close: &str) -> bool {
    header(ui, text, |ui| {
        ui.add(ActionButton::new(Icon::Close, close).compact())
            .on_hover_text(close)
            .clicked()
    })
}

pub(super) fn page_heading(ui: &mut Ui, text: &str, page: usize) {
    header(ui, text, |ui| {
        ui.label(
            RichText::new(format!("PAGE {}", page + 1))
                .size(10.)
                .color(theme::muted()),
        );
    });
}

pub(super) fn navigation(ui: &mut Ui, options: &[(Icon, &str)], selected: usize) -> Option<usize> {
    if layout(ui.ctx(), |l| l.left.floating) {
        return ui::segmented_icons(ui, options, selected);
    }
    ui.horizontal(|ui| {
        let width =
            (ui.available_width() - ui::control_height() - ui.spacing().item_spacing.x).max(1.);
        let choice = ui
            .allocate_ui_with_layout(
                vec2(width, ui::control_height()),
                egui::Layout::top_down(egui::Align::Min),
                |ui| ui::segmented_icons(ui, options, selected),
            )
            .inner;
        Side::Left.float_button(ui);
        choice
    })
    .inner
}

pub(super) struct Panel {
    side: Side,
    name: &'static str,
    width: f32,
    range: std::ops::RangeInclusive<f32>,
    frame: Option<egui::Frame>,
}

pub(super) fn left(width: f32) -> Panel {
    Panel {
        side: Side::Left,
        name: "sidebar",
        width,
        range: 190. ..=360.,
        frame: Some(egui::Frame::new().fill(theme::paper()).inner_margin(12.)),
    }
}

pub(super) fn right(name: &'static str, width: f32, range: std::ops::RangeInclusive<f32>) -> Panel {
    Panel {
        side: Side::Right,
        name,
        width,
        range,
        frame: None,
    }
}

pub(super) fn fixed_right(name: &'static str, width: f32) -> Panel {
    right(name, width, width..=width)
}

impl Panel {
    pub(super) fn frame(mut self, frame: egui::Frame) -> Self {
        self.frame = Some(frame);
        self
    }

    pub(super) fn show(self, ctx: &egui::Context, body: impl FnOnce(&mut Ui)) {
        let (placement, width) = layout(ctx, |l| {
            (
                *self.side.placement(l),
                l.widths.get(self.name).copied().unwrap_or(self.width),
            )
        });
        if placement.floating {
            self.overlay(ctx, placement, body);
            return;
        }
        let resizable = self.range.start() != self.range.end();
        let mut panel = match self.side {
            Side::Left => egui::SidePanel::left(self.name),
            Side::Right => egui::SidePanel::right(self.name),
        }
        .default_width(width)
        .width_range(self.range)
        .resizable(resizable);
        if let Some(frame) = self.frame {
            panel = panel.frame(frame);
        }
        let rect = panel.show(ctx, body).response.rect;
        if resizable && rect.width() != width {
            layout(ctx, |l| {
                l.widths.insert(self.name.into(), rect.width());
            });
        }
    }

    fn overlay(&self, ctx: &egui::Context, mut placement: Placement, body: impl FnOnce(&mut Ui)) {
        let side = self.side;
        let id = side.id();
        let bounds = ctx.available_rect();
        if !bounds.is_positive() {
            return;
        }
        let bar_height = ui::control_height() + 4.;
        let minimum = vec2(*self.range.start(), 300.).min(bounds.size());
        let mut rect = placement.rect(side, bounds, minimum, bar_height);
        // Read the current drag before laying out the controls to avoid a frame
        // of lag. Keep the preferred geometry when the app is temporarily small.
        if let Some(drag) = drag(ctx, id.with("move_bar"), rect) {
            let moved = drag.delta;
            rect = fit(drag.start.translate(moved), bounds);
            placement.position = Some(rect.min.into());
            let snap = match side {
                Side::Left => moved.x < -8. && rect.left() <= bounds.left() + 10.,
                Side::Right => moved.x > 8. && rect.right() >= bounds.right() - 10.,
            };
            if snap {
                let x = if side == Side::Left {
                    bounds.left() + 2.
                } else {
                    bounds.right() - 2.
                };
                ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, id.with("snap")))
                    .vline(x, bounds.y_range(), Stroke::new(3_f32, theme::accent()));
                if drag.released {
                    placement.floating = false;
                }
            }
        }
        if !placement.collapsed {
            for left in [false, true] {
                if let Some(drag) = drag(ctx, id.with(("resize", left)), rect) {
                    rect = drag.resized(left, minimum, bounds);
                    placement.position = Some(rect.min.into());
                    placement.size = Some(rect.size().into());
                }
            }
        }
        let collapsed = placement.collapsed;
        egui::Area::new(id)
            .order(egui::Order::Middle)
            .fixed_pos(rect.min)
            .default_size(rect.size())
            .constrain(false)
            .fade_in(false)
            .show(ctx, |ui| {
                ui.set_min_size(rect.size());
                let rect = Rect::from_min_size(ui.min_rect().min, rect.size());
                ui::shadow(ui.painter(), rect, 12, 3);
                ui.painter().rect_filled(rect, 12, theme::paper());
                ui.painter().rect_stroke(
                    rect,
                    12,
                    Stroke::new(1_f32, theme::line()),
                    egui::StrokeKind::Inside,
                );
                let bar = Rect::from_min_size(rect.min, vec2(rect.width(), bar_height));
                title_bar(ui, side, bar, &mut placement);
                if collapsed {
                    return;
                }
                ui.painter().hline(
                    bar.x_range(),
                    bar.bottom(),
                    Stroke::new(1_f32, theme::line()),
                );
                let mut inner = rect
                    - self
                        .frame
                        .unwrap_or_else(|| egui::Frame::side_top_panel(ui.style()))
                        .inner_margin;
                inner.min.y = bar.bottom() + 8.;
                // Never let a larger touch resize target steal the bottom row.
                inner.max.y = inner.max.y.min(rect.bottom() - ui::target_size(18.));
                if inner.is_positive() {
                    let mut child =
                        ui.new_child(egui::UiBuilder::new().id_salt(self.name).max_rect(inner));
                    child.set_clip_rect(inner.expand(2.));
                    // The inner lists retain their own scroll state. This outer
                    // viewport keeps fixed headers/footers reachable at small sizes.
                    egui::ScrollArea::vertical()
                        .id_salt("panel_overflow")
                        .min_scrolled_height(0.)
                        .auto_shrink([false, false])
                        .show(&mut child, body);
                }
                resize_handles(ui, side, rect);
            });
        if !placement.floating {
            placement.collapsed = false;
        }
        if layout(ctx, |l| {
            let saved = side.placement(l);
            let changed = *saved != placement;
            *saved = placement;
            changed
        }) {
            ctx.request_repaint();
        }
    }
}

impl Placement {
    fn rect(self, side: Side, bounds: Rect, min: Vec2, bar_height: f32) -> Rect {
        let default_width = if side == Side::Left { 240. } else { 320. };
        let mut size = self
            .size
            .map(Vec2::from)
            .unwrap_or_else(|| vec2(default_width, (bounds.height() - 32.).min(580.)))
            .max(min)
            .min(bounds.size());
        if self.collapsed {
            size.y = bar_height.min(bounds.height());
        }
        let origin = self.position.map(Pos2::from).unwrap_or_else(|| {
            let x = if side == Side::Left {
                bounds.left() + 16.
            } else {
                bounds.right() - size.x - 16.
            };
            pos2(x, bounds.top() + 16.)
        });
        fit(Rect::from_min_size(origin, size), bounds)
    }
}

fn fit(rect: Rect, bounds: Rect) -> Rect {
    let size = rect.size().min(bounds.size());
    let origin = rect.min.min(bounds.max - size).max(bounds.min);
    Rect::from_min_size(origin, size)
}

struct Drag {
    start: Rect,
    delta: Vec2,
    released: bool,
}

impl Drag {
    fn resized(self, left: bool, min: Vec2, bounds: Rect) -> Rect {
        // Clamp the size rather than the pointer. The viewport may itself
        // shrink mid-gesture (for example when the touch ribbon appears).
        let start = fit(self.start, bounds);
        let dx = if left { -self.delta.x } else { self.delta.x };
        let width = if left {
            start.right() - bounds.left()
        } else {
            bounds.right() - start.left()
        };
        let available = vec2(width, bounds.bottom() - start.top());
        let size = (start.size() + vec2(dx, self.delta.y))
            .min(available)
            .max(min);
        let x = if left {
            start.right() - size.x
        } else {
            start.left()
        };
        fit(Rect::from_min_size(pos2(x, start.top()), size), bounds)
    }
}

fn drag(ctx: &egui::Context, id: Id, rect: Rect) -> Option<Drag> {
    let response = ctx.read_response(id)?;
    let released = response.drag_stopped();
    if !(response.dragged() || released) {
        return None;
    }
    let key = id.with("start");
    let (origin, pointer) = ctx.input(|i| (i.pointer.press_origin(), i.pointer.interact_pos()));
    let pointer = pointer?;
    let (start, from) = ctx.data_mut(|d| {
        if response.drag_started() {
            d.insert_temp(key, (rect, origin.unwrap_or(pointer)));
        }
        d.get_temp::<(Rect, Pos2)>(key)
    })?;
    Some(Drag {
        start,
        delta: pointer - from,
        released,
    })
}

fn title_bar(ui: &mut Ui, side: Side, bar: Rect, placement: &mut Placement) {
    let button = ui::control_height();
    let mut row = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(bar.shrink2(vec2(4., 2.)))
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    row.spacing_mut().item_spacing.x = 1.;
    let dock = format!("Dock {}", side.label());
    if row
        .add(ActionButton::new(Icon::Pin, &dock).compact())
        .on_hover_text(dock)
        .clicked()
    {
        placement.floating = false;
    }
    let (icon, verb) = if placement.collapsed {
        (Icon::Plus, "Expand")
    } else {
        (Icon::Minus, "Collapse")
    };
    let toggle = format!("{verb} {}", side.label());
    if row
        .add(ActionButton::new(icon, &toggle).compact())
        .on_hover_text(toggle)
        .clicked()
    {
        placement.collapsed = !placement.collapsed;
    }
    let grip = Rect::from_min_max(bar.min, pos2(bar.right() - 2. * button - 10., bar.bottom()));
    let response = ui
        .interact(grip, side.id().with("move_bar"), Sense::drag())
        .on_hover_cursor(egui::CursorIcon::Grab)
        .on_hover_text("Drag to move · Drag to the original edge to dock");
    if response.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    for x in [12., 17.] {
        for y in [-5., 0., 5.] {
            ui.painter().circle_filled(
                pos2(grip.left() + x, grip.center().y + y),
                1.2,
                theme::muted(),
            );
        }
    }
    let title = if side == Side::Left {
        "Navigation"
    } else {
        "Inspector"
    };
    ui.painter().with_clip_rect(grip).text(
        grip.left_center() + vec2(27., 0.),
        egui::Align2::LEFT_CENTER,
        title,
        ui::strong(ui, 12.),
        theme::muted(),
    );
}

fn resize_handles(ui: &mut Ui, side: Side, rect: Rect) {
    for left in [false, true] {
        let corner = if left {
            rect.left_bottom()
        } else {
            rect.right_bottom()
        };
        let sign = if left { 1. } else { -1. };
        let hit = Rect::from_two_pos(corner, corner + vec2(sign, -1.) * ui::target_size(18.));
        let cursor = if left {
            egui::CursorIcon::ResizeNeSw
        } else {
            egui::CursorIcon::ResizeNwSe
        };
        let response = ui
            .interact(hit, side.id().with(("resize", left)), Sense::drag())
            .on_hover_cursor(cursor);
        let color = if response.hovered() || response.dragged() {
            theme::accent()
        } else {
            theme::muted()
        };
        for d in [5., 9.] {
            ui.painter().line_segment(
                [
                    corner + vec2(sign * 5., -5. - d),
                    corner + vec2(sign * (5. + d), -5.),
                ],
                Stroke::new(1.2_f32, color),
            );
        }
    }
}
