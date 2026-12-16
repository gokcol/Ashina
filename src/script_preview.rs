//! Live outlines for scripts that the desktop's ordinary one-character,
//! one-glyph layout cannot draw. Reuse the PDF writer's faces and shaping.
use super::{Preferred, Writer};
use crate::rich_text::{Span, directed_spans};
use anyhow::{Context, Result, ensure};
use resvg::tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Transform};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

struct Outline(PathBuilder);
impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.0.quad_to(x1, y1, x, y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.0.cubic_to(x1, y1, x2, y2, x, y);
    }
    fn close(&mut self) {
        self.0.close();
    }
}

pub struct Preview {
    pub image: Pixmap,
    /// Logical character offsets and the corresponding start/end advance
    /// along the line. Decreasing coordinates indicate right-to-left text.
    pub cells: Vec<(Range<usize>, [f32; 2])>,
}

pub fn line(text: &str, spans: &[Span], vertical: bool, pixels: f32) -> Result<Preview> {
    ensure!(
        !text.is_empty()
            && text.len() <= 8192
            && !text.contains(['\n', '\r'])
            && pixels.is_finite()
            && pixels > 0.
    );
    let mut ranges = Vec::new();
    let mut size = 0f32;
    let mut end = 0;
    for (index, span) in spans.iter().enumerate() {
        ensure!(
            span.range.start == end
                && text.get(span.range.clone()).is_some()
                && span.size.is_finite()
                && span.size > 0.
        );
        end = span.range.end;
        size = size.max(span.size * pixels);
        ranges.push((span.range.clone(), index));
    }
    ensure!(end == text.len() && size <= 1024.);
    let mut parts = Vec::new();
    let mut writers = vec![];
    let mut width = 0.;
    for (range, i, rtl) in directed_spans(text, &ranges) {
        let span = &spans[i];
        let preferred = span
            .font
            .clone()
            .map(Preferred::File)
            .unwrap_or_else(|| Preferred::LikePdfFont("Arial".into()));
        let mut writer = Writer::new(&preferred)?;
        let line = writer.shape_segment(text, range, rtl, false)?;
        width += line.width(span.size * pixels);
        writers.push(writer);
        parts.push((line, span, rtl));
    }
    rasterize(
        text,
        vertical,
        pixels,
        size,
        width,
        0.,
        writers
            .iter()
            .zip(parts)
            .map(|(writer, (line, span, rtl))| (writer, line, span, rtl)),
    )
}

/// Geometry is in PDF points, cell advances are in pixels within this row.
pub struct PreviewRow {
    pub left: f32,
    pub baseline: f32,
    pub em: f32,
    pub start: usize,
    pub preview: Option<Preview>,
}

pub fn block(
    text: &str,
    spans: &[Span],
    width: f32,
    alignment: crate::text_style::Alignment,
    layout: &[crate::rich_text::LineLayout],
    pixels: f32,
) -> Result<Vec<PreviewRow>> {
    ensure!(
        !text.is_empty()
            && text.len() <= 8192
            && !text.contains(['\r', '\t'])
            && pixels.is_finite()
            && pixels > 0.
            && width.is_finite()
            && width >= 10.
    );
    ensure!(
        layout.is_empty()
            || layout
                .iter()
                .map(|l| l.start)
                .eq(std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i + 1)))
                && layout
                    .iter()
                    .all(|l| l.left.is_finite() && l.left < width && l.baseline.is_finite())
    );
    let block = crate::rich_text::shape_rows(
        text,
        spans,
        [0., 0., width, f32::MAX],
        alignment,
        layout,
        false,
    )?;
    ensure!(block.rows.len() <= 256);
    let mut offset = 0;
    let mut remaining = text;
    let mut budget = 4_000_000usize;
    let mut output = Vec::with_capacity(block.rows.len());
    for row in block.rows {
        // Never show a caret against a different string from the native editor.
        remaining = remaining
            .strip_prefix(&row.logical)
            .context("Text layout mismatch")?;
        let start = offset;
        offset += row.logical.chars().count();
        if row.hard_break && !remaining.is_empty() {
            remaining = remaining
                .strip_prefix('\n')
                .context("Line break mismatch")?;
            offset += 1;
        }
        let preview = if row.runs.is_empty() {
            None
        } else {
            let size = row.height * pixels;
            let length = (row
                .runs
                .iter()
                .map(|r| r.line.width(block.styles[r.style].size))
                .sum::<f32>()
                + row.gap * row.logical.matches(' ').count() as f32)
                * pixels;
            ensure!(size <= 1024. && length <= width * pixels + 1.);
            let image = rasterize(
                &row.logical,
                false,
                pixels,
                size,
                length,
                row.gap * pixels,
                row.runs.into_iter().map(|run| {
                    (
                        &block.writers[run.style],
                        run.line,
                        &block.styles[run.style],
                        run.rtl,
                    )
                }),
            )?;
            budget = budget
                .checked_sub(image.image.data().len() / 4)
                .context("Preview too large")?;
            Some(image)
        };
        output.push(PreviewRow {
            left: row.origin,
            baseline: row.baseline,
            em: row.height,
            start,
            preview,
        });
    }
    ensure!(remaining.is_empty());
    Ok(output)
}

fn rasterize<'a>(
    text: &str,
    vertical: bool,
    pixels: f32,
    size: f32,
    width: f32,
    gap: f32,
    parts: impl Iterator<Item = (&'a Writer, super::Line, &'a Span, bool)>,
) -> Result<Preview> {
    // The shaper exposes byte offsets, egui uses scalar indices and the
    // pointer should target whole graphemes. Marks can have their own glyph,
    // and one ligature can cover several selectable graphemes.
    let mut character = 0;
    let offsets: Vec<_> = text
        .grapheme_indices(true)
        .map(|(byte, g)| {
            let start = character;
            character += g.chars().count();
            (byte, start..character)
        })
        .collect();
    let length = if vertical {
        offsets.len() as f32 * size
    } else {
        width
    };
    let (w, h) = if vertical {
        (size * 1.4, length + size * 0.4)
    } else {
        (length + size * 0.4, size * 1.6)
    };
    ensure!(w.max(h) <= 8192. && w * h <= 4_000_000.);
    let mut image = Pixmap::new(w.ceil() as u32, h.ceil() as u32).context("Invalid text size")?;
    let mut extents = vec![None::<([f32; 2], bool)>; offsets.len()];
    let mut pos = 0.;
    for (writer, line, span, rtl) in parts {
        let em = span.size * pixels;
        let mut paint = Paint::default();
        let [r, g, b] = span.color.map(|c| (c * 255.).round() as u8);
        paint.set_color_rgba8(r, g, b, 255);
        for piece in line.pieces {
            let face = writer.used[piece.font]
                .face
                .parse()
                .context("Invalid font")?;
            let scale = em / f32::from(face.units_per_em());
            for glyph in piece.glyphs {
                let from = offsets.partition_point(|(i, _)| *i <= glyph.source.start) - 1;
                let to = offsets.partition_point(|(i, _)| *i < glyph.source.end);
                let count = to - from;
                ensure!(count > 0, "Empty glyph cluster");
                let advance = glyph.advance * em / 1000. + if glyph.space { gap } else { 0. };
                let (x, y, step) = if vertical {
                    (
                        (w - advance) / 2.,
                        size * (from as f32 + 1.05),
                        size * count as f32,
                    )
                } else {
                    (pos + size * 0.2, size * 1.15, advance)
                };
                let mut path = Outline(PathBuilder::new());
                face.outline_glyph(ttf_parser::GlyphId(glyph.gid), &mut path);
                if let Some(path) = path.0.finish() {
                    let x = x + glyph.x_offset * em / 1000.;
                    let y = y - glyph.y_offset * em / 1000.;
                    image.fill_path(
                        &path,
                        &paint,
                        FillRule::Winding,
                        Transform::from_row(scale, 0., 0., -scale, x, y),
                        None,
                    );
                }
                let origin = if vertical { size * from as f32 } else { pos };
                let unit = step / count as f32;
                for (i, extent) in extents[from..to].iter_mut().enumerate() {
                    let a =
                        origin + unit * (if rtl && !vertical { count - 1 - i } else { i }) as f32;
                    let b = a + unit;
                    let ([lo, hi], reverse) = extent.unwrap_or(([a, b], rtl && !vertical));
                    *extent = Some(([lo.min(a), hi.max(b)], reverse));
                }
                pos += step;
            }
        }
    }
    let cells = offsets
        .into_iter()
        .zip(extents)
        .filter_map(|((_, range), extent)| {
            extent.map(|([lo, hi], reverse)| (range, if reverse { [hi, lo] } else { [lo, hi] }))
        })
        .collect();
    Ok(Preview { image, cells })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn combining_marks_and_ligatures_have_one_pointer_cell_per_grapheme() {
        for (text, vertical) in [
            ("رَقْم 123", false),
            ("שלום 42", false),
            ("سلام", false),
            ("a\u{301}b", true),
        ] {
            let result = line(
                text,
                &[Span {
                    range: 0..text.len(),
                    font: None,
                    size: 18.,
                    color: [0.; 3],
                }],
                vertical,
                2.,
            )
            .unwrap();
            let mut at = 0;
            let mut iter = result.cells.iter();
            for g in text.graphemes(true) {
                let (range, [start, end]) = iter.next().unwrap();
                let next = at + g.chars().count();
                assert_eq!(range, &(at..next), "{text}");
                assert!((end - start).abs() > 0., "{text}: {range:?}");
                if vertical {
                    assert_eq!(end - start, 36.);
                }
                at = next;
            }
            assert!(iter.next().is_none());
        }
    }

    #[test]
    fn mixed_text_hit_boxes_follow_the_shaped_outlines() {
        let text = "رقم 123 ABC";
        let result = line(
            text,
            &[Span {
                range: 0..text.len(),
                font: None,
                size: 18.,
                color: [0.; 3],
            }],
            false,
            2.,
        )
        .unwrap();
        assert!(result.image.data().iter().any(|&b| b > 0));
        let at = |i| result.cells.iter().find(|(r, _)| r.contains(&i)).unwrap().1;
        assert!(at(0)[0] > at(1)[0] && at(4)[0] < at(5)[0]);
        assert!(at(0)[0] > at(9)[0]);
    }
}
