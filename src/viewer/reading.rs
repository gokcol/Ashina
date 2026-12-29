//! Recover logical rows before ordering columns and merging style spans.
use super::*;

struct Line {
    glyphs: Range<usize>,
    left: f32,
    baseline: f32,
}

impl TextDevice {
    // Keep the reading index in logical order, but retain the individual
    // painted rectangles, including when the PDF draws the rightmost run first.
    pub(super) fn logical_rows(&mut self) {
        use crate::text_order::{logical, strong_rtl};
        let page = &self.result;
        if page.limited || !crate::text_order::contains_rtl(&page.text) {
            return;
        }
        let mut out = PageText::default();
        let mut styles = Vec::with_capacity(page.glyphs.len());
        let mut start = 0;
        for (row, line) in page.lines.iter().enumerate() {
            let end =
                start + page.glyphs[start..].partition_point(|g| g.range.end <= line.range.end);
            let raw = &page.text[line.range.clone()];
            if row > 0 {
                out.text.push('\n');
            }
            let offset = out.text.len();

            let mut physical = String::new();
            let mut sources = Vec::new();
            let converted = if crate::text_order::contains_rtl(raw)
                && end - start <= 32_768
                && raw.len() <= 131_072
            {
                let mut order: Vec<_> = (start..end).collect();
                order.sort_by(|&a, &b| self.positions[a].0.total_cmp(&self.positions[b].0));
                let mut last: Option<f32> = None;
                for &i in &order {
                    let glyph =
                        crate::text_order::physical_glyph(&page.text[page.glyphs[i].range.clone()]);
                    let s = glyph.as_ref();
                    let (x, right) = self.positions[i];
                    if right > x
                        && last.is_some_and(|v| x - v > self.glyph_styles[i].size * 0.2)
                        && !physical.ends_with(char::is_whitespace)
                        && !s.starts_with(char::is_whitespace)
                    {
                        physical.push(' ');
                    }
                    sources.push((physical.len()..physical.len() + s.len(), i));
                    physical.push_str(s);
                    last = Some(last.map_or(right, |prev| prev.max(right)));
                }
                logical(
                    &physical,
                    self.actual_rows.get(&row).map(AsRef::as_ref),
                    strong_rtl(raw),
                )
            } else {
                None
            };
            let mut add = |i: usize, range: Range<usize>| {
                let glyph = &page.glyphs[i];
                let j = page
                    .corrections
                    .partition_point(|c| c.range.start < glyph.range.start);
                if let Some(c) = page
                    .corrections
                    .get(j)
                    .filter(|c| c.range == glyph.range && c.range.len() == range.len())
                {
                    out.corrections.push(TextCorrection {
                        range: range.clone(),
                        original: c.original.clone(),
                    });
                }
                out.glyphs.push(GlyphBox {
                    range,
                    rect: glyph.rect,
                });
                styles.push(self.glyph_styles[i].clone());
            };
            if let Some(converted) = converted {
                out.text.push_str(&converted.text);
                for (range, source) in converted.clusters {
                    let j = sources.partition_point(|(r, _)| r.end <= source);
                    if let Some((_, i)) = sources.get(j).filter(|(r, _)| r.contains(&source)) {
                        add(*i, offset + range.start..offset + range.end);
                    }
                }
            } else {
                out.text.push_str(raw);
                for i in start..end {
                    let r = &page.glyphs[i].range;
                    add(
                        i,
                        offset + (r.start - line.range.start)..offset + (r.end - line.range.start),
                    );
                }
            }
            out.lines.push(TextLine {
                range: offset..out.text.len(),
                left: line.left,
                baseline: line.baseline,
            });
            start = end;
        }
        self.result = out;
        self.glyph_styles = styles;
    }

    pub(super) fn reading_order(&mut self) {
        let page = &self.result;
        if self.non_horizontal || page.lines.len() < 2 || page.limited {
            return;
        }
        let mut lines = Vec::with_capacity(page.lines.len());
        let mut reverse = false;
        let mut start = 0;
        for line in &page.lines {
            let end =
                start + page.glyphs[start..].partition_point(|g| g.range.end <= line.range.end);
            if start == end {
                return;
            }
            if let Some(prev) = lines.last() {
                let prev: &Line = prev;
                reverse |= prev.baseline - line.baseline > self.glyph_styles[start].size * 0.6;
            }
            lines.push(Line {
                glyphs: start..end,
                left: line.left,
                baseline: line.baseline,
            });
            start = end;
        }
        if start != page.glyphs.len() {
            return;
        }
        let columns = split_columns(&lines, &page.glyphs, &self.glyph_styles);
        if let Some((mut left, mut right)) = columns {
            left.sort_by(|a, b| a.baseline.total_cmp(&b.baseline));
            right.sort_by(|a, b| a.baseline.total_cmp(&b.baseline));
            left.extend(right);
            lines = left;
        } else if reverse {
            lines.sort_by(|a, b| a.baseline.total_cmp(&b.baseline));
        } else {
            return;
        }

        // Keep glyph offsets, ligature recovery and font runs aligned with UTF-8.
        let mut out = PageText::default();
        let mut styles = Vec::with_capacity(page.glyphs.len());
        for line in lines {
            if !out.lines.is_empty() {
                out.text.push('\n');
            }
            let start = out.text.len();
            let from = page.glyphs[line.glyphs.start].range.start;
            let to = page.glyphs[line.glyphs.end - 1].range.end;
            out.text.push_str(&page.text[from..to]);
            let shift = |r: &Range<usize>| (r.start - from + start)..(r.end - from + start);
            out.lines.push(TextLine {
                range: start..out.text.len(),
                left: line.left,
                baseline: line.baseline,
            });
            for i in line.glyphs {
                let g = &page.glyphs[i];
                out.glyphs.push(GlyphBox {
                    range: shift(&g.range),
                    rect: g.rect,
                });
                styles.push(std::mem::take(&mut self.glyph_styles[i]));
            }
            let first = page.corrections.partition_point(|c| c.range.start < from);
            for c in page.corrections[first..]
                .iter()
                .take_while(|c| c.range.end <= to)
            {
                out.corrections.push(TextCorrection {
                    range: shift(&c.range),
                    original: c.original.clone(),
                });
            }
        }
        self.result = out;
        self.glyph_styles = styles;
    }
}

// Recognize row-interleaved columns only when every row has one wide,
// overlapping gutter and the starts of both columns are aligned. Leave
// mixed layouts, narrow gaps and tables with several gaps in paint order.
fn split_columns(
    lines: &[Line],
    glyphs: &[GlyphBox],
    styles: &[GlyphStyle],
) -> Option<(Vec<Line>, Vec<Line>)> {
    let mut left = Vec::new();
    let mut right = Vec::new();
    let (mut low, mut high) = (f32::NEG_INFINITY, f32::INFINITY);
    let mut origins = None;
    for line in lines {
        let mut gaps = (line.glyphs.start + 1..line.glyphs.end).filter(|&i| {
            glyphs[i].rect[0] - glyphs[i - 1].rect[2] > 5. * styles[i].size.max(styles[i - 1].size)
        });
        let cut = gaps.next()?;
        if gaps.next().is_some() {
            return None;
        }
        let x = glyphs[cut].rect[0];
        let size = styles[cut].size;
        let (l, r) = *origins.get_or_insert((line.left, x));
        if (l - line.left).abs() > size || (r - x).abs() > size {
            return None;
        }
        low = low.max(glyphs[cut - 1].rect[2]);
        high = high.min(x);
        if high - low < 4. * size {
            return None;
        }
        left.push(Line {
            glyphs: line.glyphs.start..cut,
            left: line.left,
            baseline: line.baseline,
        });
        right.push(Line {
            glyphs: cut..line.glyphs.end,
            left: x,
            baseline: line.baseline,
        });
    }
    Some((left, right))
}
