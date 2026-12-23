//! Native TextEdit owns input, IME and undo. Render shaped script lines with
//! the PDF writer and map their visual cells back to logical cursor offsets.
use super::*;
use mypdf_milestone0::{
    rich_text::{self, LineLayout, Span},
    unicode_text::preview::{self, PreviewRow},
};
use std::ops::Range;

struct Row {
    texture: Option<egui::TextureHandle>,
    cells: Vec<(Range<usize>, [f32; 2])>,
    origin: egui::Vec2,
    em: f32,
    start: usize,
}

// A page may contain several separate edited text layers. A single-slot
// cache would reshape every one of them on every repaint.
#[derive(Clone, Default)]
struct RowCache {
    entries: std::collections::VecDeque<(egui::Id, Arc<Vec<Row>>, usize)>,
    pixels: usize,
}
impl RowCache {
    fn get(&mut self, key: egui::Id) -> Option<Arc<Vec<Row>>> {
        let index = self.entries.iter().position(|entry| entry.0 == key)?;
        let hit = self.entries.remove(index)?;
        let rows = hit.1.clone();
        self.entries.push_back(hit);
        Some(rows)
    }
    fn put(&mut self, key: egui::Id, rows: Arc<Vec<Row>>) {
        let pixels: usize = rows
            .iter()
            .filter_map(|row| row.texture.as_ref())
            .map(|texture| texture.size().iter().product::<usize>())
            .sum();
        while (self.entries.len() >= 24 || self.pixels + pixels > 4_000_000)
            && let Some((_, _, removed)) = self.entries.pop_front()
        {
            self.pixels -= removed;
        }
        self.entries.push_back((key, rows, pixels));
        self.pixels += pixels;
    }
}

pub(super) struct Overlay {
    rows: Arc<Vec<Row>>,
    vertical: bool,
    origin: egui::Pos2,
    scale: f32,
    pixel: f32,
}

fn needs_shaping(text: &str, vertical: bool) -> bool {
    if text.is_empty() || text.len() > 8192 || text.contains(['\r', '\t']) {
        return false;
    }
    if vertical {
        return !text.contains('\n');
    }
    !text.is_ascii()
        && (text_order::contains_rtl(text)
            || text.chars().any(|c| {
                matches!(c as u32,0x1100..=0x11ff | 0x3000..=0x31ff | 0x3400..=0x9fff |
        0xa960..=0xa97f | 0xac00..=0xd7ff | 0xf900..=0xfaff | 0xff61..=0xffdc | 0x20000..=0x323af)
            }))
}

pub(super) fn build(
    ctx: &egui::Context,
    draft: &InlineText,
    rect: Rect,
    scale: f32,
) -> Option<Overlay> {
    let vertical = draft.geometry.as_ref().is_some_and(|g| g.vertical);
    if !needs_shaping(&draft.text, vertical) {
        return None;
    }
    if let InlineTarget::Block(b) = &draft.target {
        let edited = b.styled_text != draft.text;
        let new_spans;
        let spans = if edited {
            new_spans = rich_text::edited(&b.styled_text, &draft.text, &b.spans);
            &new_spans
        } else {
            &b.spans
        };
        let new_lines;
        let lines: &[LineLayout] = if !b.preserve_layout || b.alignment != Alignment::Left {
            &[]
        } else if edited {
            new_lines =
                rich_text::edited_layout(&b.styled_text, &draft.text, &b.layout, draft.size * 1.3);
            &new_lines
        } else {
            &b.layout
        };
        render(
            ctx,
            &draft.text,
            rect,
            scale,
            spans,
            lines,
            b.alignment,
            false,
        )
    } else if vertical {
        let span = Span {
            range: 0..draft.text.len(),
            font: None,
            size: draft.size,
            color: draft.color,
        };
        render(
            ctx,
            &draft.text,
            rect,
            scale,
            &[span],
            &[],
            Alignment::Left,
            true,
        )
    } else {
        None
    }
}

pub(super) fn new_text(
    ctx: &egui::Context,
    state: &ContentState,
    rect: Rect,
    scale: f32,
) -> Option<Overlay> {
    if !needs_shaping(&state.new_text, false) {
        return None;
    }
    render(
        ctx,
        &state.new_text,
        rect,
        scale,
        &state.new_spans,
        &[],
        state.new_alignment,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
fn render(
    ctx: &egui::Context,
    text: &str,
    rect: Rect,
    scale: f32,
    spans: &[Span],
    layout: &[LineLayout],
    alignment: Alignment,
    vertical: bool,
) -> Option<Overlay> {
    let pixels = (scale * ctx.pixels_per_point()).clamp(0.25, 8.);
    let width = rect.width() / scale;
    // Moving a block only translates the overlay. Reflow, changing zoom,
    // recoloring and changes to preserved baselines all invalidate it.
    let key = egui::Id::new((
        text,
        pixels.to_bits(),
        vertical,
        width.to_bits(),
        alignment as u8,
        layout
            .iter()
            .map(|l| (l.start, l.left.to_bits(), l.baseline.to_bits()))
            .collect::<Vec<_>>(),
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
    let cached = ctx.data_mut(|d| d.get_temp_mut_or_default::<RowCache>(slot).get(key));
    let rows = if let Some(value) = cached {
        value
    } else {
        let lines = if vertical {
            vec![PreviewRow {
                left: 0.,
                baseline: 0.,
                em: spans.first()?.size,
                start: 0,
                preview: Some(preview::line(text, spans, true, pixels).ok()?),
            }]
        } else {
            preview::block(text, spans, width, alignment, layout, pixels).ok()?
        };
        let limit = ctx.input(|i| i.max_texture_side);
        if lines
            .iter()
            .filter_map(|l| l.preview.as_ref())
            .any(|p| p.image.width().max(p.image.height()) as usize > limit)
        {
            return None;
        }
        let rows: Arc<Vec<Row>> = Arc::new(
            lines
                .into_iter()
                .map(|line| {
                    let mut cells = Vec::new();
                    let texture = line.preview.map(|p| {
                        let image = egui::ColorImage::from_rgba_premultiplied(
                            [p.image.width() as usize, p.image.height() as usize],
                            p.image.data(),
                        );
                        cells = p.cells;
                        ctx.load_texture("script preview", image, egui::TextureOptions::LINEAR)
                    });
                    Row {
                        texture,
                        cells,
                        origin: vec2(line.left, line.baseline),
                        em: line.em,
                        start: line.start,
                    }
                })
                .collect(),
        );
        ctx.data_mut(|d| {
            d.get_temp_mut_or_default::<RowCache>(slot)
                .put(key, rows.clone())
        });
        rows
    };
    Some(Overlay {
        rows,
        vertical,
        origin: if vertical {
            rect.center_top()
        } else {
            rect.min
        },
        scale,
        pixel: scale / pixels,
    })
}

/// Keep the same shaped text when the editor closes over an image or form.
/// Only resolved local catalogue fonts reach the shaper.
pub(in crate::desktop) fn paint_layer(
    ctx: &egui::Context,
    painter: &egui::Painter,
    a: &mypdf_milestone0::annotations::Annotation,
    text: &str,
    page: Rect,
    scale: f32,
) -> bool {
    let Some(layer) = &a.object.text else {
        return false;
    };
    if !needs_shaping(text, false) || scale <= 0. {
        return false;
    }
    let original = a.kind.text().unwrap_or_default();
    let mut spans = layer.local_spans(&a.style);
    if text != original {
        spans = rich_text::edited(original, text, &spans);
    }
    let rect = Rect::from_min_size(
        egui::Pos2::ZERO,
        vec2(a.rect[2] - a.rect[0], a.rect[3] - a.rect[1]) * scale,
    );
    let Some(overlay) = render(ctx, text, rect, scale, &spans, &[], layer.alignment, false) else {
        return false;
    };
    for row in overlay.rows.iter() {
        let Some(texture) = &row.texture else {
            continue;
        };
        let mut mesh = egui::Mesh::with_texture(texture.id());
        mesh.add_rect_with_uv(
            overlay.texture_rect(row, texture),
            Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
            Color32::WHITE.gamma_multiply(a.style.opacity),
        );
        for vertex in &mut mesh.vertices {
            let at = a.rotated([
                a.rect[0] + vertex.pos.x / scale,
                a.rect[1] + vertex.pos.y / scale,
            ]);
            vertex.pos = page.min + vec2(at[0], at[1]) * scale;
        }
        painter.add(egui::Shape::mesh(mesh));
    }
    true
}

impl Row {
    fn offsets(&self) -> impl Iterator<Item = (usize, f32)> + '_ {
        self.cells.iter().flat_map(|(range, [a, b])| {
            [(self.start + range.start, *a), (self.start + range.end, *b)]
        })
    }
}

impl Overlay {
    pub(super) fn height(&self) -> f32 {
        self.rows
            .iter()
            .map(|r| r.origin.y + r.em * 0.3)
            .fold(0., f32::max)
    }

    fn point(&self, row: &Row, at: f32) -> egui::Pos2 {
        self.origin
            + row.origin * self.scale
            + if self.vertical {
                vec2(0., at * self.pixel)
            } else {
                vec2(at * self.pixel, 0.)
            }
    }

    fn cursor_at(&self, pos: egui::Pos2) -> Option<egui::text::CCursor> {
        let distance = |r: &Row| (pos.y - (self.point(r, 0.).y - 0.35 * r.em * self.scale)).abs();
        let row = self
            .rows
            .iter()
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))?;
        let delta = pos - self.point(row, 0.);
        let at = if self.vertical { delta.y } else { delta.x };
        let index = row
            .offsets()
            .min_by(|(_, a), (_, b)| {
                (at - a * self.pixel)
                    .abs()
                    .total_cmp(&(at - b * self.pixel).abs())
            })
            .map_or(row.start, |(index, _)| index);
        Some(egui::text::CCursor {
            index,
            prefer_next_row: index == row.start,
        })
    }

    pub(super) fn interact(&self, ui: &egui::Ui, output: &mut egui::text_edit::TextEditOutput) {
        let Some(cursor) = ui
            .input(|i| i.pointer.interact_pos())
            .and_then(|p| self.cursor_at(p))
        else {
            return;
        };
        let selecting = ui.input(|i| i.modifiers.shift && i.pointer.primary_down())
            && ui.ctx().is_being_dragged(output.response.id);
        if output.state.cursor.pointer_interaction(
            ui,
            &output.response,
            cursor,
            &output.galley,
            selecting,
        ) {
            output.cursor_range = output.state.cursor.char_range();
            output.state.clone().store(ui.ctx(), output.response.id);
            output.response.request_focus();
        }
    }

    fn texture_rect(&self, row: &Row, texture: &egui::TextureHandle) -> Rect {
        let em = row.em * self.scale;
        let size = texture.size_vec2() * self.pixel;
        let min = self.point(row, 0.)
            - if self.vertical {
                vec2(size.x / 2., 0.2 * em)
            } else {
                vec2(0.2, 1.15) * em
            };
        Rect::from_min_size(min, size)
    }

    pub(super) fn paint(
        &self,
        painter: &egui::Painter,
        output: &egui::text_edit::TextEditOutput,
        paint_ink: bool,
    ) {
        let cursor = output
            .cursor_range
            .or_else(|| output.state.cursor.char_range())
            .filter(|_| output.response.has_focus());
        self.paint_with_cursor(painter, cursor, paint_ink);
    }

    pub(super) fn paint_with_cursor(
        &self,
        painter: &egui::Painter,
        cursor: Option<egui::text::CCursorRange>,
        paint_ink: bool,
    ) {
        let (lo, hi) = if self.vertical {
            (vec2(-0.5, 0.), vec2(0.5, 0.))
        } else {
            (vec2(0., -0.85), vec2(0., 0.2))
        };
        for row in self.rows.iter() {
            let em = row.em * self.scale;
            if paint_ink && let Some(texture) = &row.texture {
                painter.image(
                    texture.id(),
                    self.texture_rect(row, texture),
                    Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                    Color32::WHITE,
                );
            }
            if let Some(cursor) = cursor
                && !cursor.is_empty()
            {
                let selected = cursor.as_sorted_char_range();
                for (range, [a, b]) in &row.cells {
                    if selected.start < row.start + range.end
                        && selected.end > row.start + range.start
                    {
                        painter.rect_filled(
                            Rect::from_two_pos(
                                self.point(row, *a) + lo * em,
                                self.point(row, *b) + hi * em,
                            ),
                            0.,
                            theme::accent().gamma_multiply(0.2),
                        );
                    }
                }
            }
        }
        if let Some(cursor) = cursor
            && cursor.is_empty()
        {
            let at = cursor.primary;
            let index = self
                .rows
                .partition_point(|r| r.start <= at.index)
                .saturating_sub(1);
            let mut row = &self.rows[index];
            // Soft wraps share a logical cursor index, hard breaks do not.
            if index > 0
                && !at.prefer_next_row
                && row.start == at.index
                && self.rows[index - 1].offsets().any(|(i, _)| i == at.index)
            {
                row = &self.rows[index - 1];
            }
            let x = row
                .offsets()
                .min_by_key(|(i, _)| i.abs_diff(at.index))
                .map_or(0., |(_, x)| x);
            let p = self.point(row, x);
            let em = row.em * self.scale;
            painter.line_segment(
                [p + lo * em, p + hi * em],
                Stroke::new(1.5, theme::accent()),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reloaded_multilingual_layer_uses_the_same_textures_after_rotation() {
        use mypdf_milestone0::{annotations, convert, text_layer, text_style::TextFormat};
        let text = "رقم 123\nשלום עולם";
        let bytes = text_layer::add(
            &convert::blank(595., 842.).unwrap(),
            1,
            text,
            [100., 100., 200., 90.],
            16.,
            [0.; 3],
            &TextFormat::default(),
            &[],
        )
        .unwrap();
        let doc = lopdf::Document::load_mem(&bytes).unwrap();
        let mut a = annotations::load(&doc).pop().unwrap();
        let ctx = egui::Context::default();
        let page = Rect::from_min_size(pos2(20., 40.), vec2(595., 842.));
        let draw = |a: &annotations::Annotation| {
            let frame = ctx.run(egui::RawInput::default(), |ctx| {
                assert!(paint_layer(
                    ctx,
                    &ctx.layer_painter(egui::LayerId::background()),
                    a,
                    text,
                    page,
                    1.
                ));
            });
            frame
                .shapes
                .into_iter()
                .filter_map(|s| match s.shape {
                    egui::Shape::Mesh(mesh) => Some((mesh.texture_id, mesh.vertices[0].pos)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let original = draw(&a);
        assert_eq!(original.len(), 2);
        a.rotation = 15.;
        let rotated = draw(&a);
        assert_eq!(rotated.len(), 2);
        for ((id, p), (next_id, q)) in original.into_iter().zip(rotated) {
            assert_eq!(id, next_id);
            let expected = a.rotated([p.x - page.min.x, p.y - page.min.y]);
            assert!(q.distance(page.min + vec2(expected[0], expected[1])) < 0.01);
            assert!(p.distance(q) > 1.);
        }
    }

    #[test]
    fn cursor_follows_wrapped_rtl_and_empty_rows_and_cache_respects_width() {
        let ctx = egui::Context::default();
        let text = "שלום עולם שלום עולם שלום עולם\n\nرقم 42";
        let last = text.find("رقم").unwrap();
        let spans = [
            Span {
                range: 0..last,
                font: None,
                size: 18.,
                color: [0.; 3],
            },
            Span {
                range: last..text.len(),
                font: None,
                size: 20.,
                color: [0., 0., 1.],
            },
        ];
        let draw = |width, x| {
            render(
                &ctx,
                text,
                Rect::from_min_size(pos2(x, 30.), vec2(width, 300.)),
                1.,
                &spans,
                &[],
                Alignment::Right,
                false,
            )
            .unwrap()
        };
        let _ = ctx.run(egui::RawInput::default(), |_| {
            let wide = draw(500., 0.);
            let narrow = draw(110., 10.);
            assert_eq!(wide.rows.len(), 3);
            assert!(narrow.rows.len() > 3);
            let translated = draw(500., 72.);
            assert!(Arc::ptr_eq(&wide.rows, &translated.rows));
            for row in narrow.rows.iter() {
                let x = row.cells.first().map_or(0., |c| c.1[0]);
                let caret = narrow.cursor_at(narrow.point(row, x)).unwrap();
                assert_eq!(caret.index, row.start);
                assert!(caret.prefer_next_row);
            }
            assert_eq!(
                narrow.rows.last().unwrap().start,
                text[..last].chars().count()
            );
            assert!(narrow.rows[narrow.rows.len() - 2].texture.is_none());
        });
    }
}
