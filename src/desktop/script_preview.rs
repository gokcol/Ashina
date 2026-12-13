//! A native TextEdit still owns keyboard input, IME, undo, and selection.
//! For scripts it cannot shape, paint the PDF writer's glyphs over the page.
use super::*;
use mypdf_milestone0::{rich_text, unicode_text};
use std::ops::Range;

struct Raster {
    texture: egui::TextureHandle,
    cells: Vec<(Range<usize>, [f32; 2])>,
}

pub(super) struct Overlay {
    raster: Arc<Raster>,
    vertical: bool,
    origin: egui::Pos2,
    em: f32,
    pixel: f32,
}

pub(super) fn build(
    ctx: &egui::Context,
    draft: &InlineText,
    rect: Rect,
    scale: f32,
) -> Option<Overlay> {
    let vertical = draft.geometry.as_ref().is_some_and(|g| g.vertical);
    if draft.text.len() > 8192
        || draft.text.contains(['\n', '\r'])
        || (!vertical && draft.text.is_ascii())
    {
        return None;
    }
    // Include Hangul Jamo, halfwidth kana and CJK compatibility ideographs
    // found in older PDFs as well as precomposed characters.
    let cjk = |c: char| {
        matches!(c as u32,0x1100..=0x11ff | 0x3000..=0x31ff | 0x3400..=0x9fff |
        0xa960..=0xa97f | 0xac00..=0xd7ff | 0xf900..=0xfaff | 0xff61..=0xffdc | 0x20000..=0x323af)
    };
    if !vertical && !text_order::contains_rtl(&draft.text) && !draft.text.chars().any(cjk) {
        return None;
    }
    let em = draft.size * scale;
    let pixels = (scale * ctx.pixels_per_point()).clamp(0.25, 8.);
    let pixel = scale / pixels;
    let (spans, origin) = if let InlineTarget::Block(b) = &draft.target {
        let spans = rich_text::edited(&b.styled_text, &draft.text, &b.spans);
        let origin = if b.preserve_layout
            && let Some(line) = b.layout.first()
        {
            rect.min + vec2(line.left, line.baseline) * scale
        } else {
            rect.min + vec2(0., em)
        };
        (spans, origin)
    } else if vertical {
        (
            vec![rich_text::Span {
                range: 0..draft.text.len(),
                font: None,
                size: draft.size,
                color: draft.color,
            }],
            rect.center_top(),
        )
    } else {
        return None;
    };
    let key = egui::Id::new((
        &draft.text,
        pixels.to_bits(),
        vertical,
        spans
            .iter()
            .map(|s| {
                (
                    &s.font,
                    &s.range,
                    s.size.to_bits(),
                    s.color.map(f32::to_bits),
                )
            })
            .collect::<Vec<_>>(),
    ));
    let slot = egui::Id::new("active_script_preview");
    let cached = ctx.data(|d| d.get_temp::<(egui::Id, Arc<Raster>)>(slot));
    let raster = if let Some((_, value)) = cached.filter(|(id, _)| *id == key) {
        value
    } else {
        let shaped = unicode_text::preview::line(&draft.text, &spans, vertical, pixels).ok()?;
        let image = egui::ColorImage::from_rgba_premultiplied(
            [
                shaped.image.width() as usize,
                shaped.image.height() as usize,
            ],
            shaped.image.data(),
        );
        let raster = Arc::new(Raster {
            texture: ctx.load_texture("script preview", image, egui::TextureOptions::LINEAR),
            cells: shaped.cells,
        });
        ctx.data_mut(|d| d.insert_temp(slot, (key, raster.clone())));
        raster
    };
    let length = raster.texture.size_vec2().x * pixel - em * 0.4;
    let mut origin = origin;
    if !vertical {
        // Normal layout handles soft wraps. A one-row preview must not
        // paint over the words in an adjacent column.
        if length > rect.right() - origin.x + 1. {
            return None;
        }
        if let InlineTarget::Block(b) = &draft.target {
            origin.x += match b.alignment {
                Alignment::Right => rect.width() - length,
                Alignment::Center => (rect.width() - length) * 0.5,
                _ => 0.,
            };
        }
    }
    Some(Overlay {
        raster,
        vertical,
        origin,
        em,
        pixel,
    })
}

impl Overlay {
    fn point(&self, at: f32) -> egui::Pos2 {
        self.origin
            + if self.vertical {
                vec2(0., at * self.pixel)
            } else {
                vec2(at * self.pixel, 0.)
            }
    }

    fn offsets(&self) -> impl Iterator<Item = (usize, f32)> + '_ {
        self.raster
            .cells
            .iter()
            .flat_map(|(range, [a, b])| [(range.start, *a), (range.end, *b)])
    }

    pub(super) fn interact(&self, ui: &egui::Ui, output: &mut egui::text_edit::TextEditOutput) {
        let Some(pos) = ui.input(|i| i.pointer.interact_pos()) else {
            return;
        };
        let delta = pos - self.origin;
        let at = if self.vertical { delta.y } else { delta.x };
        let Some((index, _)) = self.offsets().min_by(|(_, a), (_, b)| {
            (at - a * self.pixel)
                .abs()
                .total_cmp(&(at - b * self.pixel).abs())
        }) else {
            return;
        };
        let selecting = ui.input(|i| i.modifiers.shift && i.pointer.primary_down())
            && ui.ctx().is_being_dragged(output.response.id);
        if output.state.cursor.pointer_interaction(
            ui,
            &output.response,
            egui::text::CCursor::new(index),
            &output.galley,
            selecting,
        ) {
            output.cursor_range = output.state.cursor.char_range();
            output.state.clone().store(ui.ctx(), output.response.id);
            output.response.request_focus();
        }
    }

    pub(super) fn paint(&self, painter: &egui::Painter, output: &egui::text_edit::TextEditOutput) {
        let size = self.raster.texture.size_vec2() * self.pixel;
        let min = self.origin
            - if self.vertical {
                vec2(size.x / 2., 0.2 * self.em)
            } else {
                vec2(0.2, 1.15) * self.em
            };
        painter.image(
            self.raster.texture.id(),
            Rect::from_min_size(min, size),
            Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
            Color32::WHITE,
        );
        if !output.response.has_focus() {
            return;
        }
        let Some(cursor) = output
            .cursor_range
            .or_else(|| output.state.cursor.char_range())
        else {
            return;
        };
        let selected = cursor.as_sorted_char_range();
        let (lo, hi) = if self.vertical {
            (vec2(-0.5, 0.), vec2(0.5, 0.))
        } else {
            (vec2(0., -0.85), vec2(0., 0.2))
        };
        if selected.is_empty() {
            if let Some((_, at)) = self
                .offsets()
                .min_by_key(|(i, _)| i.abs_diff(cursor.primary.index))
            {
                let p = self.point(at);
                painter.line_segment(
                    [p + lo * self.em, p + hi * self.em],
                    Stroke::new(1.5, theme::accent()),
                );
            }
        } else {
            for (range, [a, b]) in &self.raster.cells {
                if selected.start < range.end && selected.end > range.start {
                    painter.rect_filled(
                        Rect::from_two_pos(
                            self.point(*a) + lo * self.em,
                            self.point(*b) + hi * self.em,
                        ),
                        0.,
                        theme::accent().gamma_multiply(0.2),
                    );
                }
            }
        }
    }
}
