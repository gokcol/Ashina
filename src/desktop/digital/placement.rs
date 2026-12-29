//! Direct placement changes only the pending signing request. The texture can
//! be cropped to the ink, so translate it with the full, uncropped box.
use super::*;
use egui::{CursorIcon, Key, Modifiers, PointerButton, Pos2, Vec2};

pub(in crate::desktop) enum Decision {
    Approve,
    Cancel,
}

pub(in crate::desktop) struct Preview {
    tab: u64,
    page: usize,
    bounds: [f32; 4],
    texture: Option<TextureHandle>,
    interactive: bool,
    decision: Option<Decision>,
}

impl Viewer {
    pub(in crate::desktop) fn signature_overlay(&mut self, ctx: &egui::Context) -> Option<Preview> {
        let (tab, page, rect) = self.signature_preview_region()?;
        let (bounds, texture) = self
            .live_signature_preview(ctx)
            .map_or((rect, None), |(_, _, bounds, image)| (bounds, Some(image)));
        Some(Preview {
            tab,
            page,
            bounds,
            texture,
            interactive: self.placement_interactive(ctx),
            decision: None,
        })
    }

    fn placement_interactive(&self, ctx: &egui::Context) -> bool {
        !self.digital.busy
            && !self.digital.quick_prompt
            && !self.workbench_owns_shortcuts()
            && !self.editor.signature_open
            && self.close_intent.is_none()
            && ctx.memory(|m| m.top_modal_layer().is_none())
            && !egui::Popup::is_any_open(ctx)
    }

    pub(super) fn placement_shortcuts(&mut self, ctx: &egui::Context) {
        if self.digital.panel == Panel::Sign
            && self.reviewing_placement()
            && self.placement_interactive(ctx)
            && !self.editor.text_editing
            && !ctx.wants_keyboard_input()
            && ctx.input_mut(|i| {
                [Key::Escape, Key::Delete, Key::Backspace]
                    .iter()
                    .any(|&key| i.consume_key(Modifiers::NONE, key))
            })
        {
            self.discard_placement();
        }
    }

    fn discard_placement(&mut self) {
        self.digital.open = false;
        self.digital.request.rect = None;
        self.digital.document = None;
        self.digital.exact = false;
        self.digital.sign_password = Zeroizing::default();
        self.cancel_signing_tool();
    }
}

impl DigitalState {
    pub(in crate::desktop) fn fixed_signature_field(&self) -> bool {
        self.exact
    }

    pub(super) fn can_sign(&self, tab: &Tab) -> bool {
        self.document == Some(tab.id)
            && tab.bytes.is_some()
            && signing_limitation(tab).is_none()
            && self
                .manager
                .sign_with
                .as_deref()
                .and_then(|id| self.signature(id))
                .and_then(|signature| self.signer_of(signature))
                .is_some_and(|entry| {
                    Some(&entry.id) == self.selected.as_ref()
                        && !matches!(entry.source, Source::Certificate)
                })
    }
}

#[derive(Clone, Copy)]
struct Grab {
    press: Pos2,
    original: [f32; 4],
}

fn translated(rect: [f32; 4], delta: Vec2, page: PageSize) -> [f32; 4] {
    let [l, t, r, b] = rect;
    let (w, h) = (r - l, b - t);
    if !delta.is_finite() || w <= 0. || h <= 0. || w > page.width || h > page.height {
        return rect;
    }
    let x = (l + delta.x).clamp(0., page.width - w);
    let y = (t + delta.y).clamp(0., page.height - h);
    [x, y, (x + w).min(page.width), (y + h).min(page.height)]
}

/// Shared by signatures and empty requests. The grab is tracked relative to
/// the original box so a change of zoom never rounds each movement separately.
pub(in crate::desktop) fn move_box(
    ui: &mut egui::Ui,
    id: egui::Id,
    rect: Rect,
    original: [f32; 4],
    page: PageSize,
    sheet: Rect,
    scale: f32,
) -> Option<[f32; 4]> {
    let hit = Rect::from_center_size(rect.center(), rect.size().max(Vec2::splat(32.)));
    let response = ui.interact(hit.intersect(sheet), id, egui::Sense::drag());
    let dragging = response.dragged_by(PointerButton::Primary);
    let released = response.drag_stopped_by(PointerButton::Primary);
    let response = response.on_hover_and_drag_cursor(if dragging {
        CursorIcon::Grabbing
    } else {
        CursorIcon::Grab
    });
    if response.drag_started_by(PointerButton::Primary)
        && let Some(press) = ui.input(|input| input.pointer.press_origin())
    {
        ui.data_mut(|data| data.insert_temp(id, Grab { press, original }));
    }
    let next = if dragging || released {
        let grab = ui.data(|data| data.get_temp::<Grab>(id));
        grab.zip(ui.ctx().pointer_interact_pos())
            .map(|(grab, pos)| translated(grab.original, (pos - grab.press) / scale, page))
    } else if sheet.intersect(ui.clip_rect()).intersects(rect)
        && (!ui.ctx().wants_keyboard_input() || response.has_focus())
        && !ui.input(|input| input.pointer.any_down())
    {
        let [dx, dy] = selection_keys::arrow_delta(ui.ctx());
        (dx != 0. || dy != 0.).then(|| translated(original, vec2(dx, dy), page))
    } else {
        None
    };
    if released {
        ui.data_mut(|data| data.remove::<Grab>(id));
    }
    next
}

impl Preview {
    pub(in crate::desktop) fn show(
        &mut self,
        state: &mut DigitalState,
        ui: &mut egui::Ui,
        tab: &Tab,
        page: usize,
        sheet: Rect,
        scale: f32,
    ) {
        if self.tab != tab.id || self.page != page {
            return;
        }
        let [l, t, r, b] = self.bounds;
        let mut rect = Rect::from_min_max(
            sheet.min + vec2(l, t) * scale,
            sheet.min + vec2(r, b) * scale,
        );
        let clip = sheet.intersect(ui.clip_rect());
        let id = egui::Id::new((tab.id, page, "signature_placement"));
        let interactive = self.interactive && !touch_navigation::navigating(ui.ctx(), tab.id);
        if interactive
            && !state.exact
            && let Some(original) = state.request.rect
        {
            let next = move_box(ui, id, rect, original, tab.pages[page], sheet, scale);
            if let Some(next) = next
                && original != next
            {
                state.request.rect = Some(next);
                rect = rect.translate(vec2(next[0] - original[0], next[1] - original[1]) * scale);
                ui.ctx().request_repaint();
            }
        } else {
            ui.data_mut(|data| data.remove::<Grab>(id));
        }
        if state.exact
            && tab
                .empty_signature_fields()
                .any(|field| field.name == state.request.field && !field.caption.is_empty())
            && let Some([x, y, right, bottom]) = state.request.rect
        {
            // The real signature replaces the blank widget's appearance on save.
            ui.painter().with_clip_rect(clip).rect_filled(
                Rect::from_min_max(
                    sheet.min + vec2(x, y) * scale,
                    sheet.min + vec2(right, bottom) * scale,
                ),
                0.,
                Color32::WHITE,
            );
        }
        if let Some(texture) = &self.texture {
            ui.painter().with_clip_rect(clip).image(
                texture.id(),
                rect,
                Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                Color32::WHITE,
            );
        }
        let reviewing = interactive && state.panel == Panel::Sign;
        sign_tools::paint_signature_region(
            ui,
            sheet,
            rect,
            if reviewing { "" } else { "Signature preview" },
        );
        if reviewing && clip.intersects(rect) {
            self.decision = controls(
                ui,
                id,
                rect,
                state.can_sign(tab) && self.texture.is_some(),
                "Sign and save a copy",
                "Cancel signature placement",
            );
        }
    }

    pub(in crate::desktop) fn finish(self, app: &mut Viewer, ctx: &egui::Context) {
        let Some(decision) = self.decision else {
            return;
        };
        if !app.reviewing_placement() || app.digital.busy || app.digital.document != Some(self.tab)
        {
            return;
        }
        match decision {
            Decision::Cancel => app.discard_placement(),
            Decision::Approve if app.digital.quick_review => app.confirm_quick_sign(ctx),
            Decision::Approve => app.digital_action(Action::Sign, ctx),
        }
        ctx.request_repaint();
    }
}

/// Use the nearest clear space above or below the box. The strip may extend
/// onto the canvas margin, but must never land behind a fixed panel.
fn control_rect(view: Rect, rect: Rect, side: f32) -> Option<Rect> {
    let view = view.shrink(4.);
    let size = vec2(side * 2. + 10., side + 6.);
    if view.width() < size.x || view.height() < size.y {
        return None;
    }
    let x = (rect.right() - size.x).clamp(view.left(), view.right() - size.x);
    let above = rect.top() - size.y - 6.;
    let below = rect.bottom() + 6.;
    let y = if above >= view.top() {
        above
    } else if below + size.y <= view.bottom() {
        below
    } else {
        view.top()
    };
    Some(Rect::from_min_size(pos2(x, y), size))
}

pub(in crate::desktop) fn controls(
    ui: &mut egui::Ui,
    id: egui::Id,
    rect: Rect,
    ready: bool,
    approve: &str,
    cancel: &str,
) -> Option<Decision> {
    let bar = control_rect(ui.clip_rect(), rect, ui::control_height())?;
    ui::shadow(ui.painter(), bar, 12, 1);
    ui.painter().rect(
        bar,
        12,
        theme::surface(),
        Stroke::new(1., theme::line()),
        egui::StrokeKind::Inside,
    );
    let mut row = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(id.with("actions"))
            .max_rect(bar.shrink(3.))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    row.spacing_mut().item_spacing.x = 4.;
    if row
        .add_enabled(
            ready,
            ActionButton::new(Icon::Check, approve).compact().primary(),
        )
        .clicked()
    {
        return Some(Decision::Approve);
    }
    if row
        .add(ActionButton::new(Icon::Close, cancel).compact())
        .clicked()
    {
        return Some(Decision::Cancel);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motion_stops_at_page_edges_and_preserves_size() {
        let page = PageSize {
            width: 600.,
            height: 800.,
        };
        let placed = [60., 120., 270., 188.];
        assert_eq!(
            translated(placed, vec2(-300., 999.), page),
            [0., 732., 210., 800.]
        );
        assert_eq!(
            translated(placed, vec2(990., -210.), page),
            [390., 0., 600., 68.]
        );
        assert_eq!(translated(placed, vec2(f32::NAN, 12.), page), placed);
    }

    #[test]
    fn actions_fit_between_panels_even_at_page_edges() {
        let viewport = Rect::from_min_max(pos2(218., 164.), pos2(880., 654.));
        for side in [32., 44.] {
            for x in [220., 870.] {
                for y in [168., 385., 640.] {
                    let placed = Rect::from_center_size(pos2(x, y), vec2(210., 62.));
                    let bar = control_rect(viewport, placed, side).unwrap();
                    assert!(viewport.contains_rect(bar));
                    assert!(!bar.intersects(placed));
                }
            }
        }
    }
}
