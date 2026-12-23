//! Styled ranges survive local edits; reflow and PDF output use installed fonts.
use crate::unicode_text::{Preferred, WordWidths, Writer};
use anyhow::{Context, Result, ensure};
use lopdf::{
    Object, Stream,
    content::{Content, Operation},
    dictionary,
};
use std::{ops::Range, path::PathBuf};
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Span {
    pub range: Range<usize>,
    pub font: Option<PathBuf>,
    pub size: f32,
    pub color: [f32; 3],
}

/// One explicit line's UTF-8 start and text origin, relative to a block's
/// top-left corner in displayed PDF points. Soft wrapping is not stored here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineLayout {
    pub start: usize,
    pub left: f32,
    pub baseline: f32,
}

fn line_starts(text: &str) -> impl Iterator<Item = usize> + '_ {
    std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i + 1))
}

/// Remap a contiguous edit without reflowing untouched lines. New hard lines
/// inherit the preceding indentation. Adding/removing hard breaks shifts later
/// original baselines by `line_height` points per break, retaining their gaps.
pub fn edited_layout(
    before: &str,
    after: &str,
    layout: &[LineLayout],
    line_height: f32,
) -> Vec<LineLayout> {
    if layout.is_empty() || before == after {
        return layout.to_vec();
    }
    if after.is_empty() {
        return vec![LineLayout {
            start: 0,
            ..layout[0]
        }];
    }
    let line_height = if line_height.is_finite() && line_height > 0. {
        line_height
    } else {
        16.
    };
    let prefix = before
        .chars()
        .zip(after.chars())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum::<usize>();
    let suffix = before[prefix..]
        .chars()
        .rev()
        .zip(after[prefix..].chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum::<usize>();
    let cut = before.len() - suffix;
    let end = after.len() - suffix;
    let breaks = |text: &str| text.bytes().filter(|b| *b == b'\n').count() as f32;
    let shift = (breaks(&after[prefix..end]) - breaks(&before[prefix..cut])) * line_height;
    let original_at = |offset| {
        let n = layout.partition_point(|line| line.start <= offset);
        layout[n.saturating_sub(1)]
    };
    let mut out: Vec<LineLayout> = Vec::new();
    for start in line_starts(after) {
        // An edit at the start of an existing line retains that line's
        // origin. Inserting a complete line *before* it leaves the original
        // in the suffix, with the new line inheriting the previous indent.
        let replacing_start = start == prefix && start < end && !after[prefix..end].ends_with('\n');
        let mut line = if start < prefix || replacing_start {
            original_at(start)
        } else if start >= end {
            let mut line = original_at(cut + start - end);
            line.baseline += shift;
            line
        } else if let Some(previous) = out.last() {
            LineLayout {
                baseline: previous.baseline + line_height,
                ..*previous
            }
        } else {
            original_at(prefix)
        };
        line.start = start;
        // Removing an unusually tight line must not produce a negative or
        // reversed baseline. Ordinary edits keep the original gaps exactly.
        line.baseline = line.baseline.max(layout[0].baseline);
        if let Some(previous) = out.last()
            && line.baseline <= previous.baseline
        {
            line.baseline = previous.baseline + line_height;
        }
        out.push(line);
    }
    out
}
impl Span {
    fn same_style(&self, b: &Self) -> bool {
        self.font == b.font && self.size == b.size && self.color == b.color
    }
}
/// Change only a byte range, keeping every other attribute and range intact.
/// Callers convert character selections to UTF-8 boundaries before applying.
pub fn restyle(
    spans: &[Span],
    range: Range<usize>,
    mut change: impl FnMut(&mut Span),
) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    for span in spans {
        let start = span.range.start.max(range.start);
        let end = span.range.end.min(range.end);
        let mut pieces = Vec::new();
        if start < end {
            if span.range.start < start {
                let mut prefix = span.clone();
                prefix.range.end = start;
                pieces.push(prefix);
            }
            let mut selected = span.clone();
            selected.range = start..end;
            change(&mut selected);
            pieces.push(selected);
            if end < span.range.end {
                let mut suffix = span.clone();
                suffix.range.start = end;
                pieces.push(suffix);
            }
        } else {
            pieces.push(span.clone());
        }
        for piece in pieces {
            if let Some(last) = out.last_mut()
                && last.range.end == piece.range.start
                && last.same_style(&piece)
            {
                last.range.end = piece.range.end;
            } else {
                out.push(piece);
            }
        }
    }
    out
}
/// A contiguous replacement inherits the style at its insertion point. Untouched
/// prefixes/suffixes retain their ranges, even with multi-byte characters.
pub fn edited(before: &str, after: &str, spans: &[Span]) -> Vec<Span> {
    if spans.is_empty() {
        return vec![];
    }
    let prefix = before
        .chars()
        .zip(after.chars())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum::<usize>();
    let suffix = before[prefix..]
        .chars()
        .rev()
        .zip(after[prefix..].chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum::<usize>();
    let cut = before.len() - suffix;
    let end = after.len() - suffix;
    let inherit = spans
        .iter()
        .find(|s| s.range.contains(&prefix))
        .or_else(|| spans.last())
        .unwrap();
    // Source offsets are monotone on both sides of a contiguous edit.
    // Keep a cursor instead of rescanning thousands of spans per keystroke.
    let mut remaining = spans;
    let mut out: Vec<Span> = vec![];
    for (i, c) in after.char_indices() {
        let original = if i < prefix {
            Some(i)
        } else if i >= end {
            Some(cut + i - end)
        } else {
            None
        };
        let style = original
            .and_then(|i| {
                while remaining.first().is_some_and(|s| s.range.end <= i) {
                    remaining = &remaining[1..];
                }
                remaining.first().filter(|s| s.range.contains(&i))
            })
            .unwrap_or(inherit);
        if let Some(last) = out.last_mut()
            && last.range.end == i
            && last.same_style(style)
        {
            last.range.end = i + c.len_utf8();
        } else {
            let mut s = style.clone();
            s.range = i..i + c.len_utf8();
            out.push(s);
        }
    }
    out
}
struct Piece {
    text: String,
    style: usize,
    width: f32,
}
struct WrappedRows {
    styles: Vec<Span>,
    writers: Vec<Writer>,
    rows: Vec<WrappedRow>,
}
struct WrappedRow {
    pieces: Vec<Piece>,
    indent: f32,
    baseline: f32,
    height: f32,
    hard_break: bool,
}

/// A grapheme cannot be split across lines. Distinguish this from missing
/// fonts and invalid input, which shrinking the text cannot fix.
#[derive(Debug)]
pub struct GlyphTooWide;
impl std::fmt::Display for GlyphTooWide {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("A character is too wide. Enlarge the block.")
    }
}
impl std::error::Error for GlyphTooWide {}

fn validate_spans(text: &str, spans: &[Span]) -> Result<()> {
    ensure!(
        text.len() <= 32768 && !spans.is_empty() && spans.len() <= 4096,
        "Text block exceeds its style limit"
    );
    let mut end = 0;
    for s in spans {
        ensure!(
            s.range.start == end
                && s.range.end <= text.len()
                && text.is_char_boundary(s.range.start)
                && text.is_char_boundary(s.range.end)
                && s.size.is_finite()
                && (4.0..=144.).contains(&s.size)
                && s.color
                    .iter()
                    .all(|c| c.is_finite() && (0.0..=1.).contains(c)),
            "Invalid text style range"
        );
        end = s.range.end;
    }
    ensure!(end == text.len(), "Incomplete text styles");
    Ok(())
}

// Resolve the whole logical line first. Splitting by font or color
// before bidi resolution reverses the order of styled RTL fragments.
pub(crate) fn directed_spans(
    logical: &str,
    ranges: &[(Range<usize>, usize)],
) -> Vec<(Range<usize>, usize, bool)> {
    let mut output = Vec::new();
    let bidi = unicode_bidi::BidiInfo::new(logical, None);
    for paragraph in &bidi.paragraphs {
        let (levels, runs) = bidi.visual_runs(paragraph, paragraph.range.clone());
        for run in runs {
            let rtl = levels[run.start].is_rtl();
            let lo = ranges.partition_point(|(r, _)| r.end <= run.start);
            let hi = ranges.partition_point(|(r, _)| r.start < run.end);
            for i in lo..hi {
                let (span, style) = &ranges[if rtl { hi - 1 - (i - lo) } else { i }];
                let part = span.start.max(run.start)..span.end.min(run.end);

                output.push((part, *style, rtl));
            }
        }
    }
    output
}

fn wrap_rows(
    text: &str,
    w: f32,
    spans: &[Span],
    layout: &[LineLayout],
    mut widths: Option<&mut WordWidths>,
) -> Result<WrappedRows> {
    let mut styles: Vec<Span> = vec![];
    let mut writers = vec![];
    let mut rows: Vec<Vec<Piece>> = vec![vec![]];
    let mut row_layout = vec![layout.first().copied()];
    let mut logical_line = 0;
    let mut paragraph_ends = std::collections::HashSet::new();
    let mut used = 0.;
    let mut ids = Vec::with_capacity(spans.len());
    for span in spans {
        let style = if let Some(i) = styles.iter().position(|s| s.same_style(span)) {
            i
        } else {
            let font = Preferred::File(match &span.font {
                Some(path) => path.clone(),
                None => crate::document::default_font()?,
            });
            writers.push(Writer::new(&font)?);
            styles.push(span.clone());
            styles.len() - 1
        };
        ids.push(style);
    }
    // A font/color boundary is not a word break. Measure all fragments of
    // a token before deciding whether to move the word to the next row.
    let mut at = 0;
    let mut index = 0;
    let mut fragments = Vec::new();
    for token in text.split_inclusive([' ', '\n', '\t']) {
        let available = w - layout.get(logical_line).map_or(0., |line| line.left);
        let newline = token.ends_with('\n');
        let end = at + token.len() - usize::from(newline);
        let mut token_width = 0.;
        while at < end {
            while spans[index].range.end <= at {
                index += 1;
            }
            let next = spans[index].range.end.min(end);
            let style = ids[index];
            let mut part = text[at..next].to_owned();
            if part.ends_with('\t') {
                part.pop();
                part.push_str("    ");
            }
            let size = styles[style].size;
            let width = if let Some(cache) = widths.as_deref_mut() {
                cache.measure(&mut writers[style], &part, size)?
            } else {
                writers[style].measure(&part, size)?
            };
            fragments.push(Piece {
                text: part,
                style,
                width,
            });
            token_width += width;
            at = next;
        }
        let mut new_row = |rows: &mut Vec<Vec<Piece>>, used: &mut f32| {
            if !rows.last().unwrap().is_empty() {
                rows.push(vec![]);
                row_layout.push(None);
                *used = 0.;
            }
        };
        if used + token_width > available + 0.01 {
            new_row(&mut rows, &mut used);
        }
        for piece in fragments.drain(..) {
            if used + piece.width > available + 0.01 {
                new_row(&mut rows, &mut used);
            }
            if piece.width <= available + 0.01 {
                used += piece.width;
                rows.last_mut().unwrap().push(piece);
                continue;
            }
            let style = piece.style;
            let writer = &mut writers[style];
            let size = styles[style].size;
            for (n, (part, _)) in writer
                .wrap(&piece.text, size, available)?
                .into_iter()
                .enumerate()
            {
                if n > 0 {
                    new_row(&mut rows, &mut used);
                }
                let width = writer.measure(&part, size)?;
                ensure!(
                    width <= available + 0.01
                        || part.ends_with(' ')
                            && writer.measure(part.trim_end_matches(' '), size)?
                                <= available + 0.01,
                    GlyphTooWide
                );
                used += width;
                rows.last_mut().unwrap().push(Piece {
                    text: part,
                    style,
                    width,
                });
            }
        }
        if newline {
            at += 1;
            paragraph_ends.insert(rows.len() - 1);
            rows.push(vec![]);
            logical_line += 1;
            row_layout.push(layout.get(logical_line).copied());
            used = 0.;
        }
    }
    // Resolve local baselines once. Auto-height, preview and export must
    // all account for soft wraps above a retained paragraph gap.
    let mut baseline = 0.;
    let mut indent = 0.;
    let mut previous_height = spans[0].size;
    let mut shift = 0.;
    paragraph_ends.insert(rows.len() - 1);
    let rows = rows
        .into_iter()
        .zip(row_layout)
        .enumerate()
        .map(|(index, (pieces, line))| {
            let height = pieces
                .iter()
                .map(|p| styles[p.style].size)
                .fold(if layout.is_empty() { spans[0].size } else { 0. }, f32::max);
            let height = if height > 0. { height } else { spans[0].size };
            if layout.is_empty() {
                baseline = shift + height;
                shift += height * 1.3;
            } else if let Some(line) = line {
                indent = line.left;
                baseline = line.baseline + shift;
            } else {
                let advance = previous_height.max(height) * 1.3;
                baseline += advance;
                shift += advance;
            }
            previous_height = height;
            WrappedRow {
                pieces,
                indent,
                baseline,
                height,
                hard_break: paragraph_ends.contains(&index),
            }
        })
        .collect();
    Ok(WrappedRows {
        styles,
        writers,
        rows,
    })
}

/// Use precisely the same font measurement and wrapping as PDF export.
/// The UI can reserve enough vertical space before committing an auto-height block.
pub fn required_height(text: &str, width: f32, spans: &[Span]) -> Result<f32> {
    required_positioned_height(text, width, spans, &[])
}

pub fn required_positioned_height(
    text: &str,
    width: f32,
    spans: &[Span],
    layout: &[LineLayout],
) -> Result<f32> {
    Ok(measure_positioned(text, width, spans, layout, None)?.height)
}

/// Line extents in PDF points. Empty lines contribute height but have no ink.
#[derive(Clone, Debug, PartialEq)]
pub struct TextMeasure {
    pub height: f32,
    lines: Vec<LineExtent>,
}

#[derive(Clone, Debug, PartialEq)]
struct LineExtent {
    indent: f32,
    baseline: f32,
    size: f32,
    advance: f32,
    justify: bool,
}

impl TextMeasure {
    /// Estimate ink, excluding the interline gap. The empty part of a wide
    /// editing rectangle must not trigger a warning in the adjacent column.
    pub fn line_bounds(
        &self,
        width: f32,
        alignment: crate::text_style::Alignment,
    ) -> impl Iterator<Item = [f32; 4]> {
        use crate::text_style::Alignment;
        self.lines.iter().map(move |line| {
            let spare = (width - line.indent - line.advance).max(0.);
            let x = line.indent
                + match alignment {
                    Alignment::Center => spare / 2.,
                    Alignment::Right => spare,
                    _ => 0.,
                };
            let right = if alignment == Alignment::Justified && line.justify {
                width
            } else {
                x + line.advance
            };
            [
                x,
                line.baseline - line.size * 0.8,
                right,
                line.baseline + line.size * 0.2,
            ]
        })
    }
}

pub fn measure_positioned(
    text: &str,
    width: f32,
    spans: &[Span],
    layout: &[LineLayout],
    widths: Option<&mut WordWidths>,
) -> Result<TextMeasure> {
    validate_spans(text, spans)?;
    ensure!(
        width.is_finite() && width >= 10.,
        "Invalid text block width"
    );
    let wrapped = wrap_rows(text, width, spans, layout, widths)?;
    let mut height = 0_f32;
    let mut lines = Vec::with_capacity(wrapped.rows.len());
    for row in wrapped.rows {
        height = height.max(row.baseline + row.height * 0.3);
        if row.pieces.iter().any(|p| !p.text.trim().is_empty()) {
            lines.push(LineExtent {
                indent: row.indent,
                baseline: row.baseline,
                size: row.height,
                advance: row
                    .pieces
                    .iter()
                    .map(|p| p.width)
                    .sum::<f32>()
                    .min(width - row.indent),
                justify: !row.hard_break && row.pieces.iter().any(|p| p.text.contains(' ')),
            });
        }
    }
    Ok(TextMeasure { height, lines })
}

pub fn add(bytes: &[u8], page: u32, text: &str, rect: [f32; 4], spans: &[Span]) -> Result<Vec<u8>> {
    add_aligned(
        bytes,
        page,
        text,
        rect,
        spans,
        crate::text_style::Alignment::Left,
    )
}

pub fn add_aligned(
    bytes: &[u8],
    page: u32,
    text: &str,
    rect: [f32; 4],
    spans: &[Span],
    alignment: crate::text_style::Alignment,
) -> Result<Vec<u8>> {
    add_with_layout(bytes, page, text, rect, spans, alignment, &[])
}

/// Keep each explicit line's indentation and baseline. Soft wraps use the same
/// indentation and move subsequent lines down while retaining their original gaps.
pub fn add_positioned(
    bytes: &[u8],
    page: u32,
    text: &str,
    rect: [f32; 4],
    spans: &[Span],
    layout: &[LineLayout],
) -> Result<Vec<u8>> {
    add_with_layout(
        bytes,
        page,
        text,
        rect,
        spans,
        crate::text_style::Alignment::Left,
        layout,
    )
}

pub(crate) struct ShapedRun {
    pub style: usize,
    pub line: crate::unicode_text::Line,
    pub left: f32,
    pub rtl: bool,
}
pub(crate) struct ShapedRow {
    pub logical: String,
    pub runs: Vec<ShapedRun>,
    pub origin: f32,
    pub baseline: f32,
    pub gap: f32,
    pub height: f32,
    pub hard_break: bool,
}
pub(crate) struct ShapedBlock {
    pub styles: Vec<Span>,
    pub writers: Vec<Writer>,
    pub rows: Vec<ShapedRow>,
}

/// One layout for both the live preview and the final PDF. Only embedding
/// needs to collect a mapping for every glyph.
pub(crate) fn shape_rows(
    text: &str,
    spans: &[Span],
    rect: [f32; 4],
    alignment: crate::text_style::Alignment,
    layout: &[LineLayout],
    record: bool,
) -> Result<ShapedBlock> {
    use crate::text_style::Alignment;
    let [x, y, w, h] = rect;
    validate_spans(text, spans)?;
    let WrappedRows {
        styles,
        mut writers,
        rows,
    } = wrap_rows(text, w, spans, layout, None)?;
    let mut shaped = Vec::with_capacity(rows.len());
    for WrappedRow {
        pieces,
        indent,
        baseline,
        height,
        hard_break,
    } in rows
    {
        // Original positioned text may already reach the edge of its box.
        let bottom = if layout.is_empty() {
            baseline + height * 0.3
        } else {
            baseline
        };
        ensure!(
            bottom <= h + 0.1,
            "Text does not fit. Enlarge the block or use a smaller font."
        );
        let baseline = y + baseline;
        // Merge adjacent pieces of a face before shaping to preserve kerning.
        let mut merged: Vec<Piece> = vec![];
        for p in pieces {
            if let Some(last) = merged.last_mut()
                && last.style == p.style
            {
                last.text.push_str(&p.text);
                last.width += p.width;
            } else {
                merged.push(p);
            }
        }
        let mut logical = String::new();
        let mut ranges = Vec::new();
        for p in merged {
            let start = logical.len();
            logical.push_str(&p.text);
            ranges.push((start..logical.len(), p.style));
        }
        let mut lines = Vec::new();
        for (part, style, rtl) in directed_spans(&logical, &ranges) {
            let spaces = logical[part.clone()].chars().filter(|c| *c == ' ').count();
            let line = writers[style].shape_segment(&logical, part, rtl, record)?;
            let width = line.width(styles[style].size);
            lines.push((style, line, width, spaces, rtl));
        }
        let width = lines.iter().map(|p| p.2).sum::<f32>();
        let spaces = lines.iter().map(|p| p.3).sum::<usize>();
        let available = w - indent;
        let mut left = x
            + indent
            + match alignment {
                Alignment::Center => (available - width).max(0.) / 2.,
                Alignment::Right => (available - width).max(0.),
                _ => 0.,
            };
        // A word can fit exactly while its following space does not. Keep
        // the space for extraction and caret offsets, trimming only its advance.
        let gap = if width > available
            && spaces > 0
            && logical.trim_end_matches(' ').len() + spaces == logical.len()
        {
            (available - width) / spaces as f32
        } else if alignment == Alignment::Justified && !hard_break && spaces > 0 {
            (available - width).max(0.) / spaces as f32
        } else {
            0.
        };
        let mut row = vec![];
        let origin = left;
        for (style, line, width, spaces, rtl) in lines {
            row.push(ShapedRun {
                style,
                line,
                left,
                rtl,
            });
            left += width + gap * spaces as f32;
        }
        shaped.push(ShapedRow {
            logical,
            runs: row,
            origin,
            baseline,
            gap,
            height,
            hard_break,
        });
    }
    Ok(ShapedBlock {
        styles,
        writers,
        rows: shaped,
    })
}

fn add_with_layout(
    bytes: &[u8],
    page: u32,
    text: &str,
    rect: [f32; 4],
    spans: &[Span],
    alignment: crate::text_style::Alignment,
    layout: &[LineLayout],
) -> Result<Vec<u8>> {
    let mut doc = crate::content::editable(bytes)?;
    let id = *doc.get_pages().get(&page).context("Page not found")?;
    let geometry = crate::annotations::page_geometry(bytes)?;
    let (size, transform) = geometry
        .get(page as usize - 1)
        .context("Page geometry missing")?;
    let [x, y, w, h] = rect;
    ensure!(
        rect.iter().all(|v| v.is_finite())
            && x >= 0.
            && y >= 0.
            && w >= 10.
            && h >= 4.
            && x + w <= size[2] + 0.1
            && y + h <= size[3] + 0.1,
        "Text block must fit inside the page"
    );
    if !layout.is_empty() {
        ensure!(
            layout.len() <= 32769
                && layout.iter().map(|line| line.start).eq(line_starts(text))
                && layout.iter().all(|line| {
                    line.left.is_finite()
                        && line.baseline.is_finite()
                        && x + line.left >= 0.
                        && line.left < w
                        && line.baseline >= 0.
                        && line.baseline <= h + 0.1
                })
                && layout
                    .windows(2)
                    .all(|rows| rows[0].baseline < rows[1].baseline),
            "Invalid preserved line layout"
        );
    }
    let ShapedBlock {
        styles,
        mut writers,
        rows: shaped,
    } = shape_rows(text, spans, rect, alignment, layout, true)?;
    let mut resources = crate::content::resources(&doc, id)?;
    let mut fonts = resources
        .get(b"Font")
        .ok()
        .map(|o| doc.dereference(o))
        .transpose()?
        .map(|(_, o)| o.as_dict().cloned())
        .transpose()?
        .unwrap_or_default();
    let mut names = vec![];
    let mut serial = 0;
    for writer in &mut writers {
        let ids = writer.embed(&mut doc)?;
        names.push(
            ids.into_iter()
                .map(|id| {
                    id.map(|id| {
                        while fonts.has(format!("MyPDFRich{serial}").as_bytes()) {
                            serial += 1;
                        }
                        let name = format!("MyPDFRich{serial}");
                        fonts.set(name.as_str(), id);
                        serial += 1;
                        name
                    })
                })
                .collect::<Vec<_>>(),
        );
    }
    resources.set("Font", fonts);
    let old = crate::content::for_rewrite(&doc, id)?;
    let mut depth = 0;
    let mut text_open = false;
    for op in &old.operations {
        match op.operator.as_str() {
            "q" => depth += 1,
            "Q" => {
                ensure!(depth > 0, "Unbalanced page graphics");
                depth -= 1;
            }
            "BT" => {
                ensure!(!text_open, "Nested text object");
                text_open = true;
            }
            "ET" => {
                ensure!(text_open, "Unbalanced text object");
                text_open = false;
            }
            _ => {}
        }
    }
    ensure!(depth == 0 && !text_open, "Unbalanced page content");
    let mut ops = vec![Operation::new("q", vec![])];
    ops.extend(old.operations);
    ops.push(Operation::new("Q", vec![]));
    ops.push(Operation::new("q", vec![]));
    ops.push(Operation::new(
        "cm",
        transform.iter().map(|v| Object::Real(*v as f32)).collect(),
    ));
    ops.push(Operation::new("BT", vec![]));
    let start = ops.len();
    let mut expected = String::new();
    let verify = crate::unicode_text::has_rtl(text);
    for ShapedRow {
        logical,
        runs,
        baseline: y,
        gap,
        ..
    } in shaped
    {
        let actual = crate::unicode_text::complex(&logical);
        if actual {
            ops.push(crate::unicode_text::actual_text(&logical));
        }
        for ShapedRun {
            style,
            line,
            left: x,
            ..
        } in runs
        {
            if verify {
                expected.push_str(&line.painted());
            }
            let style_data = &styles[style];
            ops.push(Operation::new(
                "rg",
                style_data.color.iter().map(|v| Object::Real(*v)).collect(),
            ));
            ops.push(Operation::new(
                "Tm",
                vec![
                    1.into(),
                    0.into(),
                    0.into(),
                    (-1).into(),
                    x.into(),
                    y.into(),
                ],
            ));
            ops.extend(writers[style].glyph_operations(
                &line,
                &names[style],
                style_data.size,
                gap,
                0.,
            )?);
        }
        if actual {
            ops.push(Operation::new("EMC", vec![]));
        }
    }
    ops.push(Operation::new("ET", vec![]));
    ops.push(Operation::new("Q", vec![]));
    let stream = doc.add_object(Stream::new(
        dictionary! {},
        Content { operations: ops }.encode()?,
    ));
    let dict = doc.get_dictionary_mut(id)?;
    dict.set("Resources", resources);
    dict.set("Contents", stream);
    let output = crate::content::serialize(&mut doc)?;
    if verify {
        let shown: String = crate::document::text_runs(&output, page)?
            .into_iter()
            .filter(|r| r.operator_index >= start)
            .map(|r| r.text)
            .collect();
        ensure!(
            shown == expected,
            "Cannot verify the text in this font. The original is unchanged."
        );
    }
    Ok(output)
}
