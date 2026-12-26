//! One placement per side, independent of the active document and tool.
//! The same controls render in either their original SidePanel or an overlay.
use super::*;
use egui::{Id, Pos2, Sense, Ui, Vec2};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub(super) mod appearance;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Placement {
    floating: bool,
    position: Option<[f32; 2]>,
    size: Option<[f32; 2]>,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Layout {
    left: Placement,
    right: Placement,
    // The docked inspectors have different width ranges and internal IDs.
    widths: BTreeMap<String, f32>,
    // Only opt-in, resizable utility windows. Never include a document or its name.
    utilities: BTreeMap<String, UtilityPlacement>,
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

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct UtilityPlacement {
    position: [f32; 2],
    inner: [f32; 2],
}

/// Save the *inner* size. Saving the outer frame as the next inner size would
/// grow a window by one title bar on every launch. The area stays movable.
pub(super) fn utility(
    ctx: &egui::Context,
    name: &'static str,
    window: egui::Window<'_>,
    body: impl FnOnce(&mut Ui),
) {
    let bounds = ctx.content_rect();
    let max = (bounds.size() - vec2(48., 112.)).max(vec2(240., 140.));
    let mut window = window.max_size(max);
    // Anchor at the top left. The first pass uses estimated chrome, so
    // centering on the stored position would drift by a pixel on each launch.
    if let Some(saved) = layout(ctx, |l| l.utilities.get(name).copied()) {
        let size = Vec2::from(saved.inner).clamp(vec2(200., 100.), max);
        let position = bounds.min
            + Vec2::from(saved.position).clamp(Vec2::ZERO, Vec2::splat(1.)) * bounds.size();
        let rect = fit(Rect::from_min_size(position, size), bounds);
        window = window.default_pos(rect.min).default_size(size);
    }
    let shown = window.show(ctx, |ui| {
        let size = ui.available_size();
        ui::window_escape(ui);
        body(ui);
        (!ui.is_sizing_pass()).then_some(size)
    });
    if let Some(response) = shown
        && let Some(Some(inner)) = response.inner
        && bounds.is_positive()
        && inner.is_finite()
    {
        let pos = (response.response.rect.min - bounds.min) / bounds.size();
        let saved = UtilityPlacement {
            position: [pos.x, pos.y],
            inner: [inner.x, inner.y],
        };
        layout(ctx, |l| {
            if l.utilities.get(name) != Some(&saved) {
                l.utilities.insert(name.into(), saved);
            }
        });
    }
}

pub(super) fn docked_visibility(ctx: &egui::Context, left: bool, right: bool) -> (bool, bool) {
    layout(ctx, |l| {
        (left && !l.left.floating, right && !l.right.floating)
    })
}

/// Ordinary tool changes update the floating button without bringing a hidden
/// palette back over the document. Explicit requests such as Find, Stamps,
/// or reviewing a signature still open their panel.
pub(super) fn reveal_tool_properties(ctx: &egui::Context, inspector: &mut bool) {
    if !*inspector && !Side::Right.floating(ctx) {
        *inspector = true;
    }
}

#[derive(Clone, Copy, PartialEq, Hash)]
pub(super) enum Side {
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

    pub(super) fn floating(self, ctx: &egui::Context) -> bool {
        layout(ctx, |l| self.placement(l).floating)
    }

    /// Reuse the original toolbar slot. A floating panel keeps its content
    /// icon even while hidden, with the outside edge marking its home side.
    pub(super) fn toggle(
        self,
        ui: &mut Ui,
        visible: bool,
        content: impl FnOnce() -> Option<(Icon, &'static str)>,
    ) -> bool {
        let (icon, label, name, command) = match self {
            Self::Left => (Icon::Sidebar, "Toggle left panel", "Navigation", "sidebar"),
            Self::Right => (
                Icon::Inspector,
                "Toggle right panel",
                "Inspector",
                "inspector",
            ),
        };
        let shortcut = ui::shortcut_label(command::shortcut(command).unwrap());
        if !self.floating(ui.ctx()) {
            return ui
                .add(ActionButton::new(icon, label).compact().selected(visible))
                .on_hover_text(format!("{name} · {shortcut}"))
                .clicked();
        }
        let Some((glyph, title)) = content() else {
            return ui
                .add_enabled(
                    false,
                    ActionButton::new(icon, name).compact().selected(false),
                )
                .on_disabled_hover_text(format!("{name} is unavailable in this view"))
                .clicked();
        };
        let action = if visible { "Hide" } else { "Show" };
        let label = format!("{action} {name} · {title}");
        ui.add(
            ActionButton::new(glyph, &label)
                .panel_toggle(self)
                .selected(visible),
        )
        .on_hover_text(shortcut)
        .clicked()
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

// Panel bodies borrow the viewer. Defer the request until they have finished
// so the minus button uses the same per-document state as the View menu.
pub(super) fn apply_minimize(ctx: &egui::Context, viewer: &mut Viewer) {
    ctx.data_mut(|data| {
        for (side, visible) in [
            (Side::Left, &mut viewer.sidebar),
            (Side::Right, &mut viewer.inspector),
        ] {
            if data.remove_temp::<()>(side.id().with("minimize")).is_some() {
                *visible = false;
            }
        }
    });
}

/// Use the same priority for the document's inspector and its toolbar icon.
/// The target stays current while the panel is hidden.
enum Inspector {
    Signatures,
    Touch,
    Table,
    Redaction,
    Forms,
    Content,
    Marks,
}

impl Viewer {
    fn document_inspector(&self, ctx: &egui::Context) -> Option<Inspector> {
        use editing::Mode;
        if self.signature_panel_open() {
            return Some(Inspector::Signatures);
        }
        if self.workbench.crop.is_some() {
            return None;
        }
        Some(match self.editor.mode {
            _ if self.touch_settings_active(ctx) => Inspector::Touch,
            Mode::Edit | Mode::Annotate if self.table_panel_active() => Inspector::Table,
            Mode::Edit if self.redaction.active => Inspector::Redaction,
            Mode::Forms => Inspector::Forms,
            Mode::Edit | Mode::Convert => Inspector::Content,
            _ => Inspector::Marks,
        })
    }

    pub(super) fn show_inspector(&mut self, ctx: &egui::Context) {
        let Some(target) = self.document_inspector(ctx) else {
            return;
        };
        match target {
            Inspector::Signatures => self.signature_panel(ctx),
            Inspector::Touch => {
                self.touch_settings_panel(ctx);
            }
            Inspector::Table => {
                self.table_panel(ctx);
            }
            Inspector::Redaction => self.redaction_panel(ctx),
            Inspector::Forms => self.form_panel(ctx),
            Inspector::Content => self.content_panel(ctx),
            Inspector::Marks => {
                self.asset_panel(ctx);
                if !self.editor.library_open {
                    self.annotation_inspector(ctx);
                }
            }
        }
    }

    pub(super) fn inspector_content(&self, ctx: &egui::Context) -> Option<(Icon, &'static str)> {
        use editing::Mode;
        if self.digital_docked() {
            return Some((Icon::Shield, "Digital signature"));
        }
        if self.translation.open {
            return Some((Icon::Translate, "Translate"));
        }
        if !self.active_document_ready() {
            return None;
        }
        if self.editor.mode == Mode::Pages {
            return Some(if self.organizer.crop {
                (Icon::Crop, "Crop pages")
            } else {
                (Icon::Library, "Page tools")
            });
        }
        Some(match self.document_inspector(ctx)? {
            Inspector::Signatures => (Icon::Shield, "Signatures"),
            Inspector::Touch => (Icon::Touch, "Touch settings"),
            Inspector::Table => (Icon::Table, "Table"),
            Inspector::Redaction => (Icon::Redact, "Redact"),
            Inspector::Forms => {
                let selected = self.forms.selected.and_then(|(id, _)| {
                    self.fresh_inspection()?
                        .designed
                        .as_ref()
                        .ok()?
                        .iter()
                        .find(|field| field.id == id)
                        .map(|field| field.kind)
                });
                selected
                    .or(self.forms.tool)
                    .map_or((Icon::Form, "Forms"), |kind| {
                        (form_tools::icon(kind), kind.label())
                    })
            }
            Inspector::Content if self.editor.mode == Mode::Convert => (Icon::Export, "Export"),
            Inspector::Content
                if self.content.text_editor_active() || self.content.add_target.is_some() =>
            {
                (Icon::Text, "Text")
            }
            Inspector::Content if self.content.image_mode => (Icon::FieldImage, "Image"),
            Inspector::Content => self
                .mark_inspector_content()
                .unwrap_or((Icon::Text, "Edit PDF")),
            Inspector::Marks => self.mark_inspector_content()?,
        })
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
        let mut rect = placement.rect(side, bounds, minimum);
        // Read the current drag before laying out the controls to avoid a frame
        // of lag. Keep the preferred geometry when the app is temporarily small.
        let movement = drag(ctx, id.with("move_bar"), rect);
        let moving = movement.as_ref().is_some_and(|drag| !drag.released);
        if let Some(drag) = movement {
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
        for left in [false, true] {
            if let Some(drag) = drag(ctx, id.with(("resize", left)), rect) {
                rect = drag.resized(left, minimum, bounds);
                placement.position = Some(rect.min.into());
                placement.size = Some(rect.size().into());
            }
        }
        egui::Area::new(id)
            .order(egui::Order::Middle)
            .fixed_pos(rect.min)
            .default_size(rect.size())
            .constrain(false)
            .fade_in(false)
            .show(ctx, |ui| {
                ui.set_min_size(rect.size());
                let rect = Rect::from_min_size(ui.min_rect().min, rect.size());
                let bar = Rect::from_min_size(rect.min, vec2(rect.width(), bar_height));
                appearance::paint(ui, rect, bar, moving);
                title_bar(ui, side, bar, &mut placement);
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
    fn rect(self, side: Side, bounds: Rect, min: Vec2) -> Rect {
        let default_width = if side == Side::Left { 240. } else { 320. };
        let size = self
            .size
            .map(Vec2::from)
            .unwrap_or_else(|| vec2(default_width, (bounds.height() - 32.).min(580.)))
            .max(min)
            .min(bounds.size());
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
        .clicked()
    {
        placement.floating = false;
    }
    let title = if side == Side::Left {
        "Navigation"
    } else {
        "Inspector"
    };
    let toggle = format!("Minimize {title} to toolbar");
    if row
        .add(ActionButton::new(Icon::Minus, &toggle).compact())
        .clicked()
    {
        ui.ctx()
            .data_mut(|d| d.insert_temp(side.id().with("minimize"), ()));
        ui.ctx().request_repaint();
    }
    let grip = Rect::from_min_max(bar.min, pos2(bar.right() - 2. * button - 10., bar.bottom()));
    let response = ui
        .interact(grip, side.id().with("move_bar"), Sense::drag())
        .on_hover_cursor(egui::CursorIcon::Grab);
    if response.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if response.hovered() && !ui.input(|i| i.pointer.any_down()) {
        // Keep the hint out of the way when crossing the grip from a nearby
        // tool, even during egui's instant-tooltip grace period.
        let idle = ui.input(|i| {
            i.pointer
                .time_since_last_movement()
                .min(i.pointer.time_since_last_click())
                .min(i.time_since_last_scroll())
        });
        const DELAY: f32 = 0.85;
        if idle < DELAY {
            ui.ctx().request_repaint_after_secs(DELAY - idle);
        } else {
            response.on_hover_text("Drag to move");
        }
    }
    let grip_color = theme::ink().lerp_to_gamma(theme::muted(), 0.68);
    for x in [12., 17.] {
        for y in [-5., 0., 5.] {
            ui.painter()
                .circle_filled(pos2(grip.left() + x, grip.center().y + y), 1.2, grip_color);
        }
    }
    ui.painter().with_clip_rect(grip).text(
        grip.left_center() + vec2(27., 0.),
        egui::Align2::LEFT_CENTER,
        title,
        ui::strong(ui, 12.),
        theme::ink(),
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

#[cfg(test)]
mod utility_tests {
    use super::*;

    #[test]
    fn resizable_window_remembers_placement_and_reopens_on_smaller_displays() {
        let key = "utility_fixture";
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1440., 900.));
        let show = |previous: Layout, bounds: Rect| {
            let ctx = egui::Context::default();
            editing::install_annotation_font(&ctx);
            ui::install_theme(&ctx);
            previous.restore(&ctx);
            let mut outer = Rect::NOTHING;
            for _ in 0..5 {
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(bounds),
                        ..Default::default()
                    },
                    |ctx| {
                        let mut open = true;
                        let window = ui::window(ctx, key)
                            .open(&mut open)
                            .default_size(vec2(300., 200.));
                        utility(ctx, key, window, |ui| {
                            ui.label("Utility");
                        });
                        outer = ctx.memory(|m| m.area_rect(Id::new(key))).unwrap();
                    },
                );
            }
            assert!(bounds.expand(1.).contains_rect(outer), "{outer:?}");
            let saved = serde_json::to_vec(&Layout::capture(&ctx)).unwrap();
            serde_json::from_slice::<Layout>(&saved).unwrap()
        };
        let mut previous: Layout = serde_json::from_str("{}").unwrap();
        previous.utilities.insert(
            key.into(),
            UtilityPlacement {
                position: [0.5, 0.4],
                inner: [540., 372.],
            },
        );
        let reopened = show(previous, screen);
        let again = show(reopened.clone(), screen);
        assert_eq!(again.utilities, reopened.utilities);
        assert_eq!(again.utilities[key].inner, [540., 372.]);
        assert!((again.utilities[key].position[0] - 0.5).abs() < 0.005);
        let small = show(again, Rect::from_min_size(Pos2::ZERO, vec2(720., 480.)));
        assert!(small.utilities[key].inner[1] < 372.);
    }
}
