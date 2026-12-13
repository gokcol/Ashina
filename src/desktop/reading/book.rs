//! A turn bends one sheet about its binding. Reuse the page textures, never
//! render new frames on the PDF worker or store a second document cache.
use super::*;
use egui::Vec2;

#[path = "curl.rs"]
mod curl;

// Keep the strip free-scrolling by default, and always leave zoomed pages
// available for panning and pinch gestures.
pub(in crate::desktop) fn paged_input(tab: &Tab, layout: &Layout, area: Vec2) -> bool {
    let fits = layout.size.y <= area.y + 1.;
    match tab.page_layout {
        PageLayout::Horizontal => {
            fits && theme::page_curl()
                && layout
                    .rects
                    .get(tab.page)
                    .is_some_and(|r| r.width() <= area.x + 1.)
        }
        PageLayout::Book | PageLayout::Single | PageLayout::Grid => {
            fits && layout.size.x <= area.x + 1.
        }
        _ => false,
    }
}

#[derive(Default, Clone)]
struct Wheel {
    last: f64,
    movement: f32,
    turned: bool,
}
impl Wheel {
    fn step(&mut self, time: f64, delta: f32) -> Option<bool> {
        if delta == 0. {
            return None;
        }
        // A trackpad flick may continue sending momentum long after release.
        if time - self.last > 0.16 || delta.signum() != self.movement.signum() {
            self.movement = 0.;
            self.turned = false;
        }
        self.last = time;
        self.movement += delta;
        if !self.turned && self.movement.abs() >= 12. {
            self.turned = true;
            Some(delta < 0.)
        } else {
            None
        }
    }
}
pub(in crate::desktop) fn input(
    ui: &egui::Ui,
    tab: &Tab,
    view: Rect,
    touch: &touch_navigation::Frame,
    paged: bool,
    fits_height: bool,
) -> Option<bool> {
    let ctx = ui.ctx();
    let horizontal = tab.page_layout == PageLayout::Horizontal;
    let curl = paged && theme::page_curl() && tab.page_layout != PageLayout::Grid;
    if (horizontal || curl)
        && ctx
            .pointer_hover_pos()
            .is_some_and(|p| view.contains(p) && ctx.layer_id_at(p) == Some(ui.layer_id()))
    {
        let motion = ctx.input_mut(|i| {
            if !i.modifiers.is_none() {
                return None;
            }
            if curl {
                i.smooth_scroll_delta = Vec2::ZERO;
                let delta = i.raw_scroll_delta;
                if !touch.tracking && delta != Vec2::ZERO {
                    let along = delta.x.abs() > delta.y.abs();
                    return Some((i.time, if along { delta.x } else { delta.y }, along));
                }
            } else if fits_height && i.smooth_scroll_delta.x.abs() < i.smooth_scroll_delta.y.abs() {
                i.smooth_scroll_delta.x = i.smooth_scroll_delta.y;
                i.smooth_scroll_delta.y = 0.;
            }
            None
        });
        if let Some((time, delta, along)) = motion {
            let id = egui::Id::new(("sheet_wheel", tab.id));
            return ctx
                .data_mut(|d| d.get_temp_mut_or_default::<Wheel>(id).step(time, delta))
                .map(|next| next != (along && tab.rtl_book()));
        }
    }
    paged.then(|| swipe(ui, tab, touch)).flatten()
}

fn swipe(ui: &egui::Ui, tab: &Tab, touch: &touch_navigation::Frame) -> Option<bool> {
    let ctx = ui.ctx();
    let (view, offset, _) = tab.document_view?;
    let layout = tab.document_layout.as_ref()?;
    let motion = if touch.tracking {
        touch.swipe?
    } else {
        // Only the outside edges capture a mouse drag. Text in the body
        // of the page is still selectable.
        // egui clears press_origin on release. Remember only this canvas press.
        let id = egui::Id::new(("turn_origin", tab.id));
        let (pressed, released, pos) = ctx.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_released(),
                i.pointer.interact_pos(),
            )
        });
        if pressed && let Some(pos) = pos {
            ctx.data_mut(|d| d.insert_temp(id, pos));
        }
        if !released {
            return None;
        }
        let from = ctx.data_mut(|d| d.remove_temp::<egui::Pos2>(id))?;
        let to = pos?;
        if !view.contains(from) || ctx.layer_id_at(from) != Some(ui.layer_id()) {
            return None;
        }
        let at = from - view.min + offset;
        let r = layout.rects[layout.page_at(at)];
        let edge = if to.x < from.x { r.right() } else { r.left() };
        if (at.x - edge).abs() > 44. || at.y < r.top() || at.y > r.bottom() {
            return None;
        }
        to - from
    };
    (motion.x.abs() >= 42. && motion.x.abs() > motion.y.abs() * 1.5)
        .then_some((motion.x < 0.) != tab.rtl_book())
}

pub(in crate::desktop) fn binding(p: &egui::Painter, r: Rect, right: bool) {
    let direction = if right { 1. } else { -1. };
    let x = if right { r.left() } else { r.right() };
    let width = (r.width() * 0.075).min(21.);
    for i in 0..14 {
        let u = i as f32 / 14.;
        let a = pos2(x + direction * width * u, r.top());
        let b = pos2(a.x + direction * width / 14., r.bottom());
        p.rect_filled(
            Rect::from_two_pos(a, b),
            0.,
            Color32::from_black_alpha((50. * (1. - u).powi(2)) as u8),
        );
    }
    p.vline(
        x,
        r.y_range(),
        Stroke::new(1., Color32::from_black_alpha(70)),
    );
}

struct Leaf {
    texture: TextureHandle,
    rect: Rect,
}
fn leaf(tab: &Tab, layout: &Layout, index: usize, origin: Vec2) -> Option<Leaf> {
    let r = layout.rects.get(index).filter(|r| r.is_positive())?;
    let (_, raster) = tab
        .rasters
        .iter()
        .filter(|(k, _)| k.page == index && !k.thumbnail)
        .max_by_key(|(k, _)| k.scale)?;
    Some(Leaf {
        texture: raster.texture.clone(),
        rect: r.translate(origin),
    })
}

pub(in crate::desktop) struct Turn {
    started: f64,
    right: bool,
    front: Leaf,
    under: Option<Leaf>,
    back: Option<usize>,
}

// Limit extra work to one neighbouring spread in each direction. The strip
// already requests a margin beyond either edge of its viewport.
fn prefetch(tab: &mut Tab, layout: &Layout, start: usize, capacity: usize, density: f32) {
    let end = start + capacity;
    let count = if tab.page_layout == PageLayout::Book {
        2
    } else {
        1
    };
    for page in (end..end + count).chain(start.saturating_sub(count)..start) {
        if let Some(&size) = tab.pages.get(page)
            && !tab
                .rasters
                .keys()
                .chain(tab.pending.iter())
                .any(|k| k.page == page && !k.thumbnail)
        {
            let scale = (900. / size.width.max(size.height)).min(layout.scale * density);
            tab.request(viewer::raster_key(page, size, scale, false));
        }
    }
}

fn start_turn(tab: &Tab, first: usize, time: f64) -> Option<Turn> {
    let old = tab.document_layout.as_ref()?;
    let (view, offset, _) = tab.document_view?;
    let origin = view.min.to_vec2() - offset;
    let key = tab.document_layout_key?;
    let book = key.mode == PageLayout::Book;
    let previous = if key.mode == PageLayout::Horizontal {
        old.page_at(view.center() - view.min + offset)
    } else {
        key.first
    };
    let forward = first > previous;
    let (_, count) = key.mode.group(previous, key.options, key.viewport);
    let (_, next_count) = key.mode.group(first, key.options, key.viewport);
    // Only turn a single sheet. Searching or jumping many pages is immediate.
    if previous == first
        || (forward && previous + count != first)
        || (!forward && first + next_count != previous)
    {
        return None;
    }
    let front = if forward {
        previous + count - 1
    } else {
        previous
    };
    let back = book.then_some(if forward {
        first
    } else {
        first + next_count - 1
    });
    Some(Turn {
        started: time,
        right: forward != tab.rtl_book(),
        front: leaf(tab, old, front, origin)?,
        under: if book && count == 2 {
            leaf(
                tab,
                old,
                if forward { previous } else { previous + 1 },
                origin,
            )
        } else {
            None
        },
        back,
    })
}

pub(in crate::desktop) fn animate(
    ui: &egui::Ui,
    tab: &mut Tab,
    (layout, key): (&Layout, LayoutKey),
    view: Rect,
    offset: Vec2,
    read: bool,
    page_step: bool,
) {
    let mode = tab.page_layout;
    if !read
        || !theme::page_curl()
        || !matches!(
            mode,
            PageLayout::Book | PageLayout::Single | PageLayout::Horizontal
        )
    {
        tab.turn_animation = None;
        tab.turn_prefetch = None;
        return;
    }
    let (mut first, capacity) = mode.group(tab.page, tab.reading_options, view.size());
    let prev = tab
        .document_layout_key
        .filter(|key| key.mode == mode && key.options == tab.reading_options);
    if mode == PageLayout::Horizontal {
        first = tab.page;
    } else if tab.turn_prefetch != Some(key) {
        prefetch(tab, layout, first, capacity, ui.ctx().pixels_per_point());
        tab.turn_prefetch = Some(key);
    }
    let time = ui.input(|i| i.time);
    if prev.is_none()
        || tab.document_view.is_none_or(|(v, _, _)| v != view)
        || tab
            .document_layout
            .as_ref()
            .is_none_or(|old| old.scale != layout.scale && !page_step)
    {
        tab.turn_animation = None;
    } else if page_step {
        tab.turn_animation = start_turn(tab, first, time);
    }
    let Some(turn) = &tab.turn_animation else {
        return;
    };
    let t = ((time - turn.started) / 0.46).clamp(0., 1.) as f32;
    if t >= 1. {
        tab.turn_animation = None;
        return;
    }
    let painter = ui.painter().with_clip_rect(view);
    let origin = view.min.to_vec2() - offset;
    let back = turn.back.and_then(|index| leaf(tab, layout, index, origin));
    if mode == PageLayout::Book {
        // Do not expose the new reverse side before it has actually turned.
        let spine = origin.x + layout.size.x * 0.5;
        let mut clear = view;
        if turn.right {
            clear.max.x = spine;
        } else {
            clear.min.x = spine;
        }
        let p = painter.with_clip_rect(clear);
        p.rect_filled(clear, 0., theme::canvas());
        if let Some(under) = &turn.under {
            p.image(
                under.texture.id(),
                under.rect,
                Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                Color32::WHITE,
            );
            binding(&p, under.rect, !turn.right);
        }
    }
    curl::paint(&painter, turn, back.as_ref(), t * t * (3. - 2. * t));
    ui.ctx().request_repaint();
}

#[cfg(test)]
mod tests {
    #[test]
    fn wheel_momentum_turns_one_page_and_allows_reversing() {
        let mut wheel = super::Wheel::default();
        assert_eq!(wheel.step(1., -5.), None);
        assert_eq!(wheel.step(1.05, -10.), Some(true));
        for i in 1..=20 {
            assert_eq!(wheel.step(1.05 + i as f64 * 0.02, -18.), None);
        }
        assert_eq!(wheel.step(1.47, 14.), Some(false));
        assert_eq!(wheel.step(1.9, 14.), Some(false));
    }
}
