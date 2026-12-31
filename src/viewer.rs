//! Portable document worker and searchable glyph geometry for the desktop viewer.
mod reading;
use anyhow::{Context as _, Result, bail};
use hayro::hayro_interpret::{self as interpret, Device, font::Glyph};
use hayro::hayro_syntax::{LoadPdfError, Pdf};
use hayro::kurbo::{BezPath, Rect, Shape};
use interpret::{
    BlendMode, ClipPath, DrawMode, DrawProps, Image, ImageDrawProps, SoftMask, TransformExt,
};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
    mpsc,
};

pub const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;
pub const MAX_RASTER_PIXELS: f32 = 12_000_000.0;
const MAX_INDEX_BYTES: usize = 64 * 1024 * 1024;
const MAX_PAGE_GLYPHS: usize = 100_000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageSize {
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Debug)]
pub struct GlyphBox {
    pub range: Range<usize>,
    pub rect: [f32; 4],
}

/// Portable text styling for copying editable text to another application.
#[derive(Clone, Debug, PartialEq)]
pub struct TextStyle {
    pub family: String,
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
    pub color: [u8; 3],
}
impl Default for TextStyle {
    fn default() -> Self {
        Self {
            family: "sans-serif".into(),
            size: 12.,
            bold: false,
            italic: false,
            color: [0; 3],
        }
    }
}

#[derive(Clone, Debug)]
pub struct TextSpan {
    pub range: Range<usize>,
    pub style: TextStyle,
}

/// A visual text line in page coordinates (points, with the origin at top left).
#[derive(Clone, Debug)]
pub struct TextLine {
    pub range: Range<usize>,
    pub left: f32,
    pub baseline: f32,
}

/// An independently verified glyph expansion and its original PDF mapping.
/// Ranges refer to the corrected `PageText.text`, preserving safe correspondence
/// with raw text objects that still use the PDF's original ToUnicode values.
#[derive(Clone, Debug)]
pub struct TextCorrection {
    pub range: Range<usize>,
    pub original: String,
}

#[derive(Clone, Default, Debug)]
pub struct PageText {
    pub text: String,
    pub glyphs: Vec<GlyphBox>,
    pub spans: Vec<TextSpan>,
    pub lines: Vec<TextLine>,
    pub corrections: Vec<TextCorrection>,
    pub limited: bool,
}

#[derive(Clone, Debug)]
pub struct SearchHit {
    pub page: usize,
    pub range: Range<usize>,
    pub rects: Vec<[f32; 4]>,
    pub snippet: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SearchOptions {
    pub case_sensitive: bool,
    pub whole_word: bool,
}

fn word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || ('\u{300}'..='\u{36f}').contains(&c)
}

impl PageText {
    /// Map Unicode lowercase expansions back to original UTF-8 character spans.
    pub fn find(&self, query: &str, page: usize) -> Vec<SearchHit> {
        self.find_with(query, page, SearchOptions::default())
    }
    pub fn find_with(&self, query: &str, page: usize, options: SearchOptions) -> Vec<SearchHit> {
        self.find_ranges(query, options)
            .into_iter()
            .map(|range| SearchHit {
                page,
                rects: self.match_rects(&range).collect(),
                snippet: self.match_snippet(&range, options),
                range,
            })
            .collect()
    }

    /// Cross-document search keeps just these byte ranges. Resolve the snippets
    /// and glyph rectangles from the same immutable page only when displayed.
    pub fn find_ranges(&self, query: &str, options: SearchOptions) -> Vec<Range<usize>> {
        if query.trim().is_empty() {
            return vec![];
        }
        let needle = query.split_whitespace().collect::<Vec<_>>().join(" ");
        let needle = if options.case_sensitive {
            needle
        } else {
            needle.to_lowercase()
        };
        let mut folded = String::new();
        let mut mapping = Vec::new();
        for (start, c) in self.text.char_indices() {
            if c.is_whitespace() {
                if !folded.ends_with(' ') {
                    folded.push(' ');
                    mapping.push(start..start + c.len_utf8());
                }
                continue;
            }
            let mut push = |lower: char| {
                for _ in 0..lower.len_utf8() {
                    mapping.push(start..start + c.len_utf8());
                }
                folded.push(lower);
            };
            if options.case_sensitive {
                push(c);
            } else {
                c.to_lowercase().for_each(push);
            }
        }
        folded
            .match_indices(&needle)
            .filter(|(start, matched)| {
                if !options.whole_word {
                    return true;
                }
                let a = mapping[*start].start;
                let b = mapping[*start + matched.len() - 1].end;
                !self.text[..a].chars().next_back().is_some_and(word_char)
                    && !self.text[b..].chars().next().is_some_and(word_char)
            })
            .take(MAX_PAGE_SEARCH_HITS)
            .map(|(start, matched)| mapping[start].start..mapping[start + matched.len() - 1].end)
            .collect()
    }

    pub fn match_rects(&self, range: &Range<usize>) -> impl Iterator<Item = [f32; 4]> + '_ {
        let first = self.glyphs.partition_point(|g| g.range.end <= range.start);
        let end = range.end;
        self.glyphs[first..]
            .iter()
            .take_while(move |g| g.range.start < end)
            .map(|g| g.rect)
    }

    /// Walk only the nearby characters rather than indexing the entire page
    /// again for each visible result.
    pub fn match_snippet(&self, range: &Range<usize>, options: SearchOptions) -> String {
        if self.text.get(range.clone()).is_none() {
            return String::new();
        }
        let before = &self.text[..range.start];
        let after = &self.text[range.end..];
        let mut first = before.char_indices().rev().nth(23).map_or(0, |(i, _)| i);
        let mut end = after
            .char_indices()
            .nth(50)
            .map_or(self.text.len(), |(i, _)| range.end + i);
        if options.whole_word {
            // A cut word at the context edge must not create a new match.
            while first < range.start
                && self.text[..first]
                    .chars()
                    .next_back()
                    .is_some_and(word_char)
            {
                first += self.text[first..].chars().next().unwrap().len_utf8();
            }
            while end > range.end && self.text[end..].chars().next().is_some_and(word_char) {
                end -= self.text[..end].chars().next_back().unwrap().len_utf8();
            }
        }
        self.text[first..end]
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }
}

struct SearchRequest {
    generation: u64,
    pages: Vec<Option<Arc<PageText>>>,
    query: String,
    options: SearchOptions,
}
pub const MAX_PAGE_SEARCH_HITS: usize = 1_000;
pub const MAX_SEARCH_HITS: usize = 10_000;
/// A bounded, cancellable search queue. No PDF or platform objects cross threads.
pub struct SearchWorker<T = SearchHit> {
    pub results: mpsc::Receiver<(u64, Vec<T>)>,
    requests: mpsc::SyncSender<SearchRequest>,
    generation: Arc<AtomicU64>,
    alive: Arc<AtomicBool>,
}
impl<T> Drop for SearchWorker<T> {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::Relaxed);
    }
}
impl SearchWorker {
    pub fn new(wake: impl Fn() + Send + 'static) -> Self {
        Self::with_finder(wake, PageText::find_with)
    }
}
impl<T: Send + 'static> SearchWorker<T> {
    pub fn with_finder(
        wake: impl Fn() + Send + 'static,
        find: fn(&PageText, &str, usize, SearchOptions) -> Vec<T>,
    ) -> Self {
        let (requests, rx) = mpsc::sync_channel::<SearchRequest>(1);
        let (tx, results) = mpsc::sync_channel(1);
        let generation = Arc::new(AtomicU64::new(0));
        let current = generation.clone();
        let alive = Arc::new(AtomicBool::new(true));
        let running = alive.clone();
        std::thread::spawn(move || {
            while let Ok(request) = rx.recv() {
                if !running.load(Ordering::Relaxed) {
                    break;
                }
                let mut hits = vec![];
                for (page, text) in request.pages.iter().enumerate() {
                    if current.load(Ordering::Relaxed) != request.generation
                        || !running.load(Ordering::Relaxed)
                    {
                        break;
                    }
                    if let Some(text) = text {
                        hits.extend(find(text, &request.query, page, request.options));
                    }
                    if hits.len() >= MAX_SEARCH_HITS {
                        hits.truncate(MAX_SEARCH_HITS);
                        break;
                    }
                }
                if current.load(Ordering::Relaxed) == request.generation
                    && running.load(Ordering::Relaxed)
                {
                    let _ = tx.send((request.generation, hits));
                    wake();
                }
            }
        });
        Self {
            results,
            requests,
            generation,
            alive,
        }
    }
    pub fn invalidate(&self) {
        self.generation.fetch_add(1, Ordering::Relaxed);
    }
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Relaxed)
    }
    pub fn request(&self, pages: Vec<Option<Arc<PageText>>>, query: String) -> bool {
        self.request_with(pages, query, SearchOptions::default())
    }
    pub fn request_with(
        &self,
        pages: Vec<Option<Arc<PageText>>>,
        query: String,
        options: SearchOptions,
    ) -> bool {
        let generation = self.generation.fetch_add(1, Ordering::Relaxed) + 1;
        self.requests
            .try_send(SearchRequest {
                generation,
                pages,
                query,
                options,
            })
            .is_ok()
    }
}

#[derive(Clone)]
struct FontStyle {
    family: Rc<str>,
    bold: bool,
    italic: bool,
}

impl FontStyle {
    fn from_glyph(glyph: &interpret::font::OutlineGlyph) -> Self {
        let data = glyph.font_data();
        let face = data
            .as_ref()
            .and_then(|data| ttf_parser::Face::parse(data.data.as_ref().as_ref(), 0).ok());
        let family = face.as_ref().and_then(|face| {
            [
                ttf_parser::name_id::TYPOGRAPHIC_FAMILY,
                ttf_parser::name_id::FAMILY,
            ]
            .into_iter()
            .find_map(|id| {
                face.names()
                    .into_iter()
                    .filter(|name| name.name_id == id)
                    .find_map(|name| name.to_string().filter(|s| !s.trim().is_empty()))
            })
        });
        let name = glyph.font_name().unwrap_or("");
        let name = name
            .split_once('+')
            .filter(|(prefix, _)| prefix.len() == 6)
            .map_or(name, |(_, rest)| rest);
        let lower = name.to_ascii_lowercase();
        let family = family.unwrap_or_else(|| {
            if name.starts_with('.') || name.is_empty() {
                if data.as_ref().is_some_and(|data| data.is_monospace) {
                    "monospace".into()
                } else if data.as_ref().is_some_and(|data| data.is_serif) {
                    "serif".into()
                } else {
                    "sans-serif".into()
                }
            } else if name.starts_with("TimesNewRoman") {
                "Times New Roman".into()
            } else if name.starts_with("Arial") {
                "Arial".into()
            } else {
                name.split('-').next().unwrap_or(name).to_owned()
            }
        });
        // Keep untrusted font names bounded even for a page with many styles.
        let family: String = family.chars().take(256).collect();
        Self {
            family: family.into(),
            bold: data
                .as_ref()
                .and_then(|data| data.weight)
                .is_some_and(|weight| weight >= 600)
                || face.as_ref().is_some_and(|face| face.is_bold())
                || lower.contains("bold")
                || lower.contains("demi"),
            italic: data.as_ref().is_some_and(|data| data.is_italic)
                || face.as_ref().is_some_and(|face| face.is_italic())
                || lower.contains("italic")
                || lower.contains("oblique"),
        }
    }
}

// Page-local only. Share the font name while deduplicating and reordering
// glyphs. Only the final style spans need an owned, portable family name.
#[derive(Clone, Default)]
struct GlyphStyle {
    family: Option<Rc<str>>,
    size: f32,
    bold: bool,
    italic: bool,
    color: [u8; 3],
}

impl GlyphStyle {
    fn family(&self) -> &str {
        self.family.as_deref().unwrap_or("sans-serif")
    }

    fn matches(&self, style: &TextStyle) -> bool {
        self.size == style.size
            && self.bold == style.bold
            && self.italic == style.italic
            && self.color == style.color
            && self.family() == style.family
    }

    fn into_span_style(self) -> TextStyle {
        TextStyle {
            family: self.family().to_owned(),
            size: self.size,
            bold: self.bold,
            italic: self.italic,
            color: self.color,
        }
    }
}

struct ExtractedGlyph {
    text: String,
    original: Option<String>,
    rect: [f32; 4],
    origin: hayro::kurbo::Point,
    end: hayro::kurbo::Point,
    direction: hayro::kurbo::Vec2,
    font: Option<u128>,
    style: GlyphStyle,
}

struct PaintedRun {
    glyphs: Range<usize>,
    positions: Vec<(hayro::kurbo::Point, hayro::kurbo::Point)>,
}

#[derive(Default)]
struct TextDevice {
    marked: crate::text_order::MarkedText,
    non_horizontal: bool,
    result: PageText,
    previous: Option<(hayro::kurbo::Point, hayro::kurbo::Vec2, f32)>,
    glyph_styles: Vec<GlyphStyle>,
    positions: Vec<(f32, f32)>,
    actual_rows: HashMap<usize, Arc<str>>,
    fonts: HashMap<u128, FontStyle>,
    recoveries: HashMap<u128, crate::text_recovery::LigatureRecovery>,
    painted: HashMap<(u64, i32, i32), Vec<PaintedRun>>,
    last_fill: Option<Range<usize>>,
    visited: usize,
}

impl TextDevice {
    /// Quartz can synthesize bold by drawing the same text several times, each
    /// shifted by a fraction of a point. Those paint passes are one logical run.
    /// Compare both text/font and every glyph's placement; repeated words on
    /// another line or in another column must remain separate selections.
    fn duplicate_run(
        &mut self,
        glyphs: &[ExtractedGlyph],
        hash: u64,
        stroked: bool,
    ) -> Option<Range<usize>> {
        let first = &glyphs[0];
        let cell = (
            (first.origin.x / 2.).floor() as i32,
            (first.origin.y / 2.).floor() as i32,
        );
        for x in cell.0.saturating_sub(1)..=cell.0.saturating_add(1) {
            for y in cell.1.saturating_sub(1)..=cell.1.saturating_add(1) {
                let Some(runs) = self.painted.get(&(hash, x, y)) else {
                    continue;
                };
                for run in runs {
                    if run.glyphs.len() != glyphs.len() {
                        continue;
                    }
                    let mut offset = false;
                    let same = glyphs
                        .iter()
                        .zip(run.glyphs.clone())
                        .zip(&run.positions)
                        .all(|((glyph, index), (origin, end))| {
                            let old_style = &self.glyph_styles[index];
                            let tolerance = (glyph.style.size as f64 * 0.075).clamp(0.05, 1.);
                            let shift = (glyph.origin - *origin).hypot();
                            offset |= shift > 0.02;
                            self.result
                                .text
                                .get(self.result.glyphs[index].range.clone())
                                == Some(glyph.text.as_str())
                                && old_style.family == glyph.style.family
                                && old_style.italic == glyph.style.italic
                                && (old_style.color == glyph.style.color
                                    // FillStroke emits consecutive callbacks for
                                    // the same run even with different paint colors.
                                    || (stroked
                                        && self.last_fill.as_ref() == Some(&run.glyphs)
                                        && shift <= 0.001
                                        && (glyph.end - *end).hypot() <= 0.001))
                                && (old_style.size - glyph.style.size).abs() < 0.01
                                && shift <= tolerance
                                && (glyph.end - *end).hypot() <= tolerance
                        });
                    if same {
                        if offset || stroked {
                            for index in run.glyphs.clone() {
                                self.glyph_styles[index].bold = true;
                            }
                        }
                        return Some(run.glyphs.clone());
                    }
                }
            }
        }
        None
    }

    fn append(&mut self, glyph: &ExtractedGlyph) {
        self.non_horizontal |= glyph.direction.x < 0.999;
        let mut new_line = self.result.lines.is_empty();
        if let Some((previous, direction, size)) = self.previous {
            let delta = glyph.origin - previous;
            let across = delta.x * direction.y - delta.y * direction.x;
            new_line = across.abs() > f64::from(size.max(glyph.style.size)) * 0.35
                || direction.dot(glyph.direction) < 0.9;
            if new_line {
                self.result.text.push('\n');
            } else {
                let along = delta.dot(direction);
                if along > f64::from(glyph.style.size) * 0.25
                    && !self.result.text.ends_with(char::is_whitespace)
                    && !glyph.text.starts_with(char::is_whitespace)
                {
                    self.result.text.push(' ');
                }
            }
        }
        let start = self.result.text.len();
        self.result.text.push_str(&glyph.text);
        let end = self.result.text.len();
        if let Some(original) = &glyph.original {
            self.result.corrections.push(TextCorrection {
                range: start..end,
                original: original.clone(),
            });
        }
        self.result.glyphs.push(GlyphBox {
            range: start..end,
            rect: glyph.rect,
        });
        self.glyph_styles.push(glyph.style.clone());
        self.positions
            .push((glyph.origin.x as f32, glyph.end.x as f32));
        if new_line {
            self.result.lines.push(TextLine {
                range: start..end,
                left: glyph.origin.x as f32,
                baseline: glyph.origin.y as f32,
            });
        } else if let Some(line) = self.result.lines.last_mut() {
            line.range.end = end;
            line.left = line.left.min(glyph.origin.x as f32);
        }
        if let Some(actual) = self.marked.current() {
            self.actual_rows
                .entry(self.result.lines.len() - 1)
                .or_insert(actual);
        }
        self.previous = Some((glyph.end, glyph.direction, glyph.style.size));
    }

    fn finish(mut self) -> PageText {
        self.logical_rows();
        self.reading_order();
        for (glyph, style) in self.result.glyphs.iter().zip(self.glyph_styles) {
            match self.result.spans.last_mut() {
                Some(span) if style.matches(&span.style) => span.range.end = glyph.range.end,
                _ => self.result.spans.push(TextSpan {
                    range: glyph.range.clone(),
                    style: style.into_span_style(),
                }),
            }
        }
        // The index survives as long as the tab. Discard growth capacity
        // after reading order and style merging, off the UI thread.
        self.result.glyphs.shrink_to_fit();
        self.result.spans.shrink_to_fit();
        self.result.lines.shrink_to_fit();
        self.result.text.shrink_to_fit();
        self.result.corrections.shrink_to_fit();
        self.result
    }
}

impl<'a> Device<'a> for TextDevice {
    fn begin_marked_content(&mut self, _: &[u8], _: Option<i32>) {
        self.marked.begin();
    }
    fn actual_text(&mut self, bytes: &[u8]) {
        self.marked.actual(bytes);
    }
    fn end_marked_content(&mut self) {
        self.marked.end();
    }
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {
        self.last_fill = None;
    }
    fn push_clip_path(&mut self, _: &ClipPath) {
        self.last_fill = None;
    }
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode) {
        self.last_fill = None;
    }
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {
        self.last_fill = None;
    }
    fn pop_clip(&mut self) {
        self.last_fill = None;
    }
    fn pop_transparency_group(&mut self) {
        self.last_fill = None;
    }
    fn draw_glyph_run(
        &mut self,
        run: &interpret::font::GlyphRun<'_, 'a>,
        props: DrawProps<'a>,
        mode: &DrawMode,
    ) {
        let color = match props.paint {
            interpret::Paint::Color(color) => {
                let [r, g, b, _] = color.to_rgba().to_rgba8();
                [r, g, b]
            }
            _ => [0; 3],
        };
        let mut glyphs = Vec::new();
        let mut run_bytes = 0;
        let mut signature = std::collections::hash_map::DefaultHasher::new();
        for glyph in run.glyphs() {
            self.visited += 1;
            if self.visited > MAX_PAGE_GLYPHS * 8
                || self.result.glyphs.len() + glyphs.len() >= MAX_PAGE_GLYPHS
                || self.result.text.len() >= 2_000_000
            {
                self.result.limited = true;
                break;
            }
            let Some(unicode) = glyph.as_unicode() else {
                continue;
            };
            let mut text = match unicode {
                interpret::hayro_cmap::BfString::Char(c) => c.to_string(),
                interpret::hayro_cmap::BfString::String(s) => s,
            };
            let original = if let Glyph::Outline(g) = &**glyph {
                let recovery = self
                    .recoveries
                    .entry(g.font_cache_key())
                    .or_insert_with(|| crate::text_recovery::LigatureRecovery::for_font(g));
                recovery
                    .recover(g)
                    .filter(|recovered| *recovered != text)
                    .map(|recovered| std::mem::replace(&mut text, recovered.to_owned()))
            } else {
                None
            };
            if text.is_empty() {
                continue;
            }
            // Include reconstructed separators in the same byte budget.
            run_bytes += text.len().saturating_add(1) + original.as_ref().map_or(0, String::len);
            if self.result.text.len().saturating_add(run_bytes) > 2_000_000 {
                self.result.limited = true;
                break;
            }
            let transform = props.transform * glyph.transform();
            let origin = transform * hayro::kurbo::Point::ZERO;
            let advance = match &**glyph {
                Glyph::Outline(g) => g.advance_width().unwrap_or(500.0) as f64,
                Glyph::Type3(_) => 500.0,
            };

            let basis = transform * hayro::kurbo::Point::new(0.0, 1000.0) - origin;
            let axis = if run.vertical {
                -basis
            } else {
                transform * hayro::kurbo::Point::new(1000.0, 0.0) - origin
            };
            let end = origin
                + axis
                    * if run.vertical {
                        f64::from(-glyph.vertical_advance) / 1000.
                    } else {
                        advance / 1000.
                    };
            let size = basis.hypot() as f32;
            let fallback_bounds = || {
                (transform * Rect::new(0.0, -200.0, advance.max(200.0), 800.0).to_path(0.1))
                    .bounding_box()
            };
            let rect = match &**glyph {
                Glyph::Outline(g) => {
                    // Decoding an outline allocates and visits its curves. Reuse
                    // it for the empty check and bounds on this indexing pass.
                    let outline = g.outline();
                    if outline.is_empty() {
                        fallback_bounds()
                    } else {
                        (transform * outline).bounding_box()
                    }
                }
                _ => fallback_bounds(),
            };
            if !rect.is_finite()
                || !origin.is_finite()
                || !end.is_finite()
                || !size.is_finite()
                || size <= 0.
                || axis.hypot() <= 0.
            {
                continue;
            }
            let mut style = GlyphStyle {
                size,
                color,
                ..GlyphStyle::default()
            };
            let font = if let Glyph::Outline(g) = &**glyph {
                let key = g.font_cache_key();
                let metadata = self
                    .fonts
                    .entry(key)
                    .or_insert_with(|| FontStyle::from_glyph(g));
                style.family = Some(metadata.family.clone());
                style.bold = metadata.bold;
                style.italic = metadata.italic;
                Some(key)
            } else {
                None
            };
            text.hash(&mut signature);
            font.hash(&mut signature);
            glyphs.push(ExtractedGlyph {
                text,
                original,
                rect: [
                    rect.x0 as f32,
                    rect.y0 as f32,
                    rect.x1 as f32,
                    rect.y1 as f32,
                ],
                origin,
                end,
                direction: axis / axis.hypot(),
                font,
                style,
            });
        }
        if glyphs.is_empty() {
            self.last_fill = None;
            return;
        }
        let hash = signature.finish();
        let can_deduplicate = glyphs.iter().all(|glyph| glyph.font.is_some());
        if can_deduplicate
            && let Some(original) =
                self.duplicate_run(&glyphs, hash, matches!(mode, DrawMode::Stroke(_)))
        {
            self.last_fill = matches!(mode, DrawMode::Fill(_)).then_some(original);
            return;
        }
        let first = &glyphs[0];
        let cell = (
            (first.origin.x / 2.).floor() as i32,
            (first.origin.y / 2.).floor() as i32,
        );
        let start = self.result.glyphs.len();
        for glyph in &glyphs {
            self.append(glyph);
        }
        self.last_fill =
            matches!(mode, DrawMode::Fill(_)).then_some(start..self.result.glyphs.len());
        if can_deduplicate {
            self.painted
                .entry((hash, cell.0, cell.1))
                .or_default()
                .push(PaintedRun {
                    glyphs: start..self.result.glyphs.len(),
                    positions: glyphs
                        .iter()
                        .map(|glyph| (glyph.origin, glyph.end))
                        .collect(),
                });
        }
    }
}

pub fn extract_page<'a>(
    page: &hayro::hayro_syntax::page::Page<'a>,
    cache: &interpret::InterpreterCache<'a>,
) -> PageText {
    let (w, h) = page.render_dimensions();
    let mut context = interpret::Context::new(
        page.initial_transform(true).to_kurbo(),
        Rect::new(0.0, 0.0, w as f64, h as f64),
        cache,
        page.xref(),
        crate::render_fonts::settings(),
    );
    let mut device = TextDevice::default();
    interpret::interpret_page(page, &mut context, &mut device);
    device.finish()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct RasterKey {
    pub page: usize,
    pub scale: u16,
    pub thumbnail: bool,
}
impl RasterKey {
    pub fn factor(self) -> f32 {
        self.scale as f32 / 100.0
    }
}

pub enum Event {
    Loaded {
        bytes: Arc<[u8]>,
        pages: Vec<PageSize>,
        signed: bool,
        annotations: Vec<crate::annotations::Annotation>,
        capabilities: crate::annotations::Capabilities,
        editing_warning: Option<String>,
        recovered: bool,
        xfa: Option<crate::forms::xfa::Preview>,
    },
    Indexed {
        page: usize,
        text: PageText,
    },
    /// Consecutive pages in scan order, after the initial individual pages.
    IndexedBatch {
        first: usize,
        pages: Vec<PageText>,
    },
    IndexFinished {
        limited: bool,
    },
    Raster {
        key: RasterKey,
        image: epaint::ColorImage,
    },
    RasterFailed {
        key: RasterKey,
        error: String,
    },
    /// The file opens only with a password; these are its protected bytes.
    PasswordNeeded(Arc<[u8]>),
    Failed(String),
}

enum RenderCommand {
    Page(RasterKey),
    Layer(RasterKey, mpsc::Sender<epaint::ColorImage>),
    ReleaseCache,
}

/// The parser and its non-Send caches stay on their worker thread.
pub struct Worker {
    pub events: mpsc::Receiver<Event>,
    commands: mpsc::SyncSender<RenderCommand>,
    disk_hash: Arc<std::sync::OnceLock<crate::file_save::Fingerprint>>,
    alive: Arc<AtomicBool>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::Relaxed);
    }
}
struct RestrictedView {
    original: Arc<[u8]>,
    copy: bool,
    capabilities: crate::annotations::Capabilities,
}

impl Worker {
    pub fn open(path: PathBuf, wake: impl Fn() + Send + 'static) -> Self {
        Self::spawn(Some(path), None, None, wake)
    }
    pub fn from_bytes(bytes: Arc<[u8]>, wake: impl Fn() + Send + 'static) -> Self {
        Self::spawn(None, Some(bytes), None, wake)
    }
    pub(crate) fn restricted(
        clear: Arc<[u8]>,
        original: Arc<[u8]>,
        copy: bool,
        capabilities: crate::annotations::Capabilities,
        wake: impl Fn() + Send + 'static,
    ) -> Self {
        Self::spawn(
            None,
            Some(clear),
            Some(RestrictedView {
                original,
                copy,
                capabilities,
            }),
            wake,
        )
    }
    fn spawn(
        path: Option<PathBuf>,
        bytes: Option<Arc<[u8]>>,
        restricted: Option<RestrictedView>,
        wake: impl Fn() + Send + 'static,
    ) -> Self {
        let (tx, events) = mpsc::sync_channel(2);
        let (commands, rx) = mpsc::sync_channel(8);
        let alive = Arc::new(AtomicBool::new(true));
        let running = alive.clone();
        let disk_hash = Arc::new(std::sync::OnceLock::new());
        let baseline = disk_hash.clone();
        std::thread::spawn(move || {
            let send = |event| {
                let _ = tx.send(event);
                wake();
            };
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                if let Some(bytes) = bytes {
                    return run_worker(bytes, &rx, &running, &send, restricted);
                }
                let input = read_input(path.as_deref().context("Missing PDF input")?)?;
                if !running.load(Ordering::Relaxed) {
                    return Ok(());
                }
                // Hash only the original, immutable disk buffer. For large
                // scans overlap the checksum with parsing, but never expose
                // Loaded or PasswordNeeded before the save baseline is ready.
                if input.len() < 4 * 1024 * 1024 {
                    let _ = baseline.set(crate::file_save::fingerprint(&input));
                    return run_worker(input, &rx, &running, &send, restricted);
                }
                std::thread::scope(|scope| {
                    let original = input.clone();
                    let hash = std::cell::Cell::new(Some(
                        scope.spawn(move || crate::file_save::fingerprint(&original)),
                    ));
                    run_worker(
                        input,
                        &rx,
                        &running,
                        &|event| {
                            if let Some(job) = hash.take() {
                                let _ = baseline.set(job.join().expect("disk fingerprint"));
                            }
                            send(event);
                        },
                        restricted,
                    )
                })
            }));
            match outcome {
                Ok(Err(e)) => send(Event::Failed(format!("{e:#}"))),
                Err(_) => send(Event::Failed(
                    "This PDF could not be processed. Other documents are still available.".into(),
                )),
                _ => {}
            }
        });
        Self {
            events,
            commands,
            disk_hash,
            alive,
        }
    }
    /// Hash of the bytes read from disk. Memory-backed workers do not own
    /// the save baseline, which must survive subsequent render refreshes.
    pub fn disk_fingerprint(&self) -> Option<crate::file_save::Fingerprint> {
        self.disk_hash.get().copied()
    }
    pub fn request(&self, key: RasterKey) -> bool {
        self.commands.try_send(RenderCommand::Page(key)).is_ok()
    }

    /// Render the page's ink without the paper, for compositing a preview.
    /// Keep the result out of the opaque page and thumbnail caches. A full
    /// queue means retry later; a closed reply channel means rendering failed.
    pub fn request_layer(&self, key: RasterKey) -> Option<mpsc::Receiver<epaint::ColorImage>> {
        let (reply, image) = mpsc::channel();
        match self.commands.try_send(RenderCommand::Layer(key, reply)) {
            Err(mpsc::TrySendError::Full(_)) => None,
            Ok(()) | Err(mpsc::TrySendError::Disconnected(_)) => Some(image),
        }
    }

    /// Keep the parsed PDF and original file fingerprint. Only disposable
    /// renderer state is rebuilt on the next request. Never block the UI.
    pub fn release_render_cache(&self) {
        let _ = self.commands.try_send(RenderCommand::ReleaseCache);
    }
}

fn read_input(path: &Path) -> Result<Arc<[u8]>> {
    use std::io::Read;
    // Opening a named pipe can block indefinitely. Reject it before open,
    // then check the actual handle as the path may have changed.
    if !std::fs::metadata(path)
        .context("Could not open the file")?
        .is_file()
    {
        bail!("Choose a PDF file.");
    }
    let mut file = std::fs::File::open(path).context("Could not open the file")?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        bail!("Choose a PDF file.");
    }
    if metadata.len() > MAX_FILE_BYTES {
        bail!("The PDF exceeds the 256 MB limit.");
    }
    // Read directly into the shared document allocation. Converting a
    // full-size Vec into Arc<[u8]> briefly held a second copy of large scans.
    let mut bytes: Arc<[u8]> = std::iter::repeat_n(0, metadata.len() as usize).collect();
    let destination = Arc::get_mut(&mut bytes).expect("new document buffer");
    for chunk in destination.chunks_mut(1024 * 1024) {
        file.read_exact(chunk)
            .context("Could not read the entire PDF")?;
    }
    if file.read(&mut [0])? != 0 {
        bail!("The PDF grew while opening. Try opening it again.");
    }
    Ok(bytes)
}
fn run_worker(
    mut bytes: Arc<[u8]>,
    rx: &mpsc::Receiver<RenderCommand>,
    alive: &AtomicBool,
    send: &impl Fn(Event),
    restricted: Option<RestrictedView>,
) -> Result<()> {
    // Reuse the password probe as the renderer. Copying and parsing the whole
    // source twice competes with the other tabs opening at the same time.
    let original = Pdf::new(Arc::new(bytes.clone()));
    if matches!(original, Err(LoadPdfError::Decryption(_))) {
        send(Event::PasswordNeeded(bytes));
        return Ok(());
    }
    let mut recovered = false;
    let mut xfa = None;
    let allow_copy = restricted.as_ref().is_none_or(|view| view.copy);
    let (annotations, capabilities, rendering, editing_warning) = if let Some(view) = &restricted {
        (
            vec![],
            view.capabilities.clone(),
            None,
            Some("Protected PDF. Editing and export are unavailable in this session.".to_string()),
        )
    } else {
        match lopdf::Document::load_mem(&bytes) {
            Ok(doc) if doc.is_encrypted() => {
                send(Event::PasswordNeeded(bytes));
                return Ok(());
            }
            Ok(mut doc) => {
                let caps = crate::annotations::inspect(&doc);
                if caps.xfa {
                    xfa = Some(crate::forms::xfa::preview(&doc));
                }
                if doc.xref_start == 0 && caps.rewritable() {
                    // Rebase only reconstructed, unsigned files. Keep the damaged input
                    // on disk until the user has explicitly chosen a destination.
                    bytes = crate::content::serialize(&mut doc)?.into();
                    recovered = true;
                }
                let annotations = crate::annotations::load(&doc);
                let rendering = if caps.rewritable() {
                    if annotations.is_empty() {
                        None
                    } else {
                        Some(crate::annotations::render_without_managed(&mut doc)?)
                    }
                } else {
                    image_render_copy(&mut doc)
                };
                (annotations, caps, rendering, None)
            }
            Err(e) => (
                vec![],
                crate::annotations::Capabilities {
                    xfa: false,
                    signed: bytes.windows(10).any(|w| w == b"/ByteRange"),
                    certified: true,
                    encrypted: false,
                    needs_signing_preparation: false,
                    unlocked: false,
                },
                None,
                Some(format!("Editing is unavailable for this PDF: {e}")),
            ),
        }
    };
    let mut pdf = open_render_pdf(rendering, || {
        if recovered {
            // Repair replaced the source, including its cross-reference table.
            Pdf::new(Arc::new(bytes.clone()))
        } else {
            original
        }
    })?;
    if pdf.pages().is_empty() || pdf.pages().len() > 10_000 {
        bail!("The PDF must contain between 1 and 10,000 pages.");
    }
    let pages: Vec<_> = pdf
        .pages()
        .iter()
        .map(|p| {
            let (width, height) = p.render_dimensions();
            PageSize { width, height }
        })
        .collect();
    if pages.iter().any(|p| {
        !p.width.is_finite()
            || !p.height.is_finite()
            || p.width < 1.0
            || p.height < 1.0
            || p.width > 100_000.0
            || p.height > 100_000.0
    }) {
        bail!("The PDF has unsupported page dimensions.");
    }
    // A badge reports presence only, never cryptographic validity or trust.
    let signed = capabilities.signed;
    send(Event::Loaded {
        bytes: restricted.map_or(bytes, |view| view.original),
        pages: pages.clone(),
        signed,
        annotations,
        capabilities,
        editing_warning,
        xfa,
        recovered,
    });
    let mut render_cache = hayro::RenderCache::new();
    let mut text_cache = allow_copy.then(interpret::InterpreterCache::new);
    let mut indexed = if allow_copy { 0 } else { pages.len() };
    let mut index_bytes = 0;
    let mut index_limited = false;
    let mut index_finished = false;
    // The two-slot queue bounds full-resolution rasters. Bundle small text
    // pages instead of widening that queue or waking the UI for every page.
    let mut batch = Vec::new();
    let mut batch_bytes = 0;
    let mut batch_start = std::time::Instant::now();
    // A group of newly opened tabs shares CPU with the document the user is
    // waiting for. Bound speculative work until a view requests pixels from
    // this document. Background tabs still complete indexing without a view.
    let mut batch_limit = 2;
    while alive.load(Ordering::Relaxed) {
        let done = indexed == pages.len() || index_bytes >= MAX_INDEX_BYTES;
        if !batch.is_empty()
            && (done
                // Loaded and page one fill the queue. Sending page two alone
                // waits for the UI to take Loaded before a full batch can run.
                || indexed <= 2
                || batch.len() >= batch_limit
                || batch_bytes >= 256 * 1024
                || batch_start.elapsed() >= std::time::Duration::from_millis(6))
        {
            if batch.len() == 1 {
                send(Event::Indexed {
                    page: indexed - 1,
                    text: batch.pop().unwrap(),
                });
            } else {
                send(Event::IndexedBatch {
                    first: indexed - batch.len(),
                    pages: std::mem::take(&mut batch),
                });
            }
            batch_bytes = 0;
        }
        if !index_finished && done {
            // The UI owns the searchable index now. The interpreter's PDF
            // objects and font programs are only needed while building it.
            drop(text_cache.take());
            index_limited |= indexed < pdf.pages().len();
            send(Event::IndexFinished {
                limited: index_limited,
            });
            index_finished = true;
        }
        let request = if !index_finished {
            rx.try_recv().ok()
        } else {
            // Dropping Worker disconnects this channel. Idle tabs need no
            // periodic polling, even when the last page has finished indexing.
            let Ok(command) = rx.recv() else { break };
            Some(command)
        };
        if let Some(command) = request {
            let (key, layer) = match command {
                RenderCommand::Page(key) => (key, None),
                RenderCommand::Layer(key, reply) => (key, Some(reply)),
                RenderCommand::ReleaseCache => {
                    // Text extraction decodes every page. Those buffers live
                    // on the PDF itself, beyond the lifetime of either cache.
                    drop(render_cache);
                    drop(text_cache);
                    pdf.release_page_streams();
                    render_cache = hayro::RenderCache::new();
                    text_cache =
                        (!index_finished && allow_copy).then(interpret::InterpreterCache::new);
                    continue;
                }
            };
            let Some(page) = pdf.pages().get(key.page) else {
                continue;
            };
            batch_limit = 24;
            let size = pages[key.page];
            let scale = key
                .factor()
                .min((MAX_RASTER_PIXELS / (size.width * size.height)).sqrt())
                .min(8192.0 / size.width.max(size.height))
                .max(0.001);
            if size.width * scale < 1.0 || size.height * scale < 1.0 {
                if layer.is_none() {
                    send(Event::RasterFailed {
                        key,
                        error: "Page dimensions exceed the render limit.".into(),
                    });
                }
                continue;
            }
            let image = render_display_layer(page, &render_cache, scale, None, layer.is_some());
            if !alive.load(Ordering::Relaxed) {
                break;
            }
            if let Some(reply) = layer {
                let _ = reply.send(image);
            } else {
                send(Event::Raster { key, image });
            }
        } else if !index_finished {
            if batch.is_empty() {
                batch_start = std::time::Instant::now();
            }
            let text = extract_page(
                &pdf.pages()[indexed],
                text_cache.as_ref().expect("indexing"),
            );
            let bytes = text.text.len()
                + text.glyphs.len() * std::mem::size_of::<GlyphBox>()
                + text.lines.len() * std::mem::size_of::<TextLine>()
                + text
                    .corrections
                    .iter()
                    .map(|correction| {
                        std::mem::size_of::<TextCorrection>() + correction.original.len()
                    })
                    .sum::<usize>()
                + text
                    .spans
                    .iter()
                    .map(|span| std::mem::size_of::<TextSpan>() + span.style.family.len())
                    .sum::<usize>();
            index_limited |= text.limited;
            index_bytes += bytes;
            batch_bytes += bytes;
            batch.push(text);
            indexed += 1;
        }
    }
    Ok(())
}

/// Render into the final premultiplied RGBA buffer instead of allocating a
/// pixmap and a second full-size copy for egui. Match Hayro's render() scale,
/// page transform, crop and background exactly (see the pixel parity test).
pub(crate) fn render_display_layer<'a>(
    page: &'a hayro::hayro_syntax::page::Page<'a>,
    cache: &hayro::RenderCache<'a>,
    scale: f32,
    region: Option<[f32; 4]>,
    transparent: bool,
) -> epaint::ColorImage {
    rasterize_layer(page, cache, scale, region, transparent, None)
}

// A smaller destination clips only the final rasterization. PDF transforms,
// page clipping and antialiasing still use the original full-size scene.
fn rasterize_layer<'a>(
    page: &'a hayro::hayro_syntax::page::Page<'a>,
    cache: &hayro::RenderCache<'a>,
    scale: f32,
    region: Option<[f32; 4]>,
    transparent: bool,
    output_limit: Option<[u16; 2]>,
) -> epaint::ColorImage {
    use hayro::vello_cpu::color::palette::css;
    use hayro::vello_cpu::{PixmapMut, RasterizerSettings, RenderContext, Resources, TargetInit};
    let (w, h) = page.render_dimensions();
    let [x, y, width, height] = region.unwrap_or([0., 0., w * scale, h * scale]);
    let (width, height) = (width as u16, height as u16);
    let mut ctx = RenderContext::new(width, height);
    let transform = hayro::kurbo::Affine::translate((-f64::from(x), -f64::from(y)))
        * hayro::kurbo::Affine::scale(f64::from(scale))
        * page.initial_transform(true).to_kurbo();
    hayro::render_into(
        page,
        cache,
        &crate::render_fonts::settings(),
        &hayro::RenderSettings::default(),
        &mut ctx,
        transform,
    );
    ctx.flush();
    let [width, height] = output_limit.unwrap_or([width, height]);
    let mut image =
        epaint::ColorImage::filled([width.into(), height.into()], epaint::Color32::TRANSPARENT);
    let target =
        PixmapMut::new(width, height, image.as_raw_mut()).expect("matching page dimensions");
    ctx.render_with(
        target,
        &mut Resources::default(),
        RasterizerSettings {
            target_init: TargetInit::Clear(if transparent {
                css::TRANSPARENT
            } else {
                css::WHITE
            }),
            ..Default::default()
        },
    );
    image
}

/// Bound pixel density in the worker; callers may still display larger pages.
pub fn raster_key(page: usize, size: PageSize, desired: f32, thumbnail: bool) -> RasterKey {
    let scale = desired
        .min((MAX_RASTER_PIXELS / (size.width * size.height)).sqrt())
        .min(8192.0 / size.width.max(size.height))
        .clamp(0.01, 8.0);
    RasterKey {
        page,
        scale: (scale * 100.0).ceil() as u16,
        thumbnail,
    }
}

/// A parsed document and bounded image cache for one immutable source.
/// Full-page buffers always belong to the caller.
pub struct PageRenderer {
    pdf: Pdf,
    images: hayro::ImageCache,
}

/// Scoped font and outline reuse for a sequence of pages from the same PDF.
/// Keeping the borrow here avoids a self-referential document or global cache.
pub struct PageBatch<'a> {
    pdf: &'a Pdf,
    resources: ExportCache<'a>,
}

pub(crate) struct ExportCache<'a> {
    images: hayro::ImageCache,
    cache: hayro::RenderCache<'a>,
    remaining: usize,
}

impl<'a> ExportCache<'a> {
    // Drop borrowed fonts and glyph paths regularly even on very long jobs.
    const WINDOW: usize = 16;

    pub(crate) fn new(images: hayro::ImageCache) -> Self {
        Self {
            cache: hayro::RenderCache::with_images(&images),
            images,
            remaining: Self::WINDOW,
        }
    }

    pub(crate) fn next_page(&mut self) -> &hayro::RenderCache<'a> {
        if self.remaining == 0 {
            self.cache = hayro::RenderCache::with_images(&self.images);
            self.remaining = Self::WINDOW;
        }
        self.remaining -= 1;
        &self.cache
    }
}

impl PageRenderer {
    pub fn new(bytes: &[u8]) -> Result<Self> {
        let rendering = match lopdf::Document::load_mem(bytes) {
            Ok(mut doc) => image_render_copy(&mut doc),
            Err(
                err @ lopdf::Error::Decompress(lopdf::DecompressError::MemoryLimitExceeded {
                    ..
                }),
            ) => {
                return Err(err.into());
            }
            Err(_) => None,
        };
        Ok(Self {
            pdf: open_render_pdf(rendering, || Pdf::new(bytes.to_vec()))?,
            images: hayro::ImageCache::default(),
        })
    }
    pub(crate) fn page_sizes(&self) -> impl Iterator<Item = PageSize> + '_ {
        self.pdf.pages().iter().map(|p| {
            let (width, height) = p.render_dimensions();
            PageSize { width, height }
        })
    }
    pub fn batch(&self) -> PageBatch<'_> {
        PageBatch {
            pdf: &self.pdf,
            resources: ExportCache::new(self.images.clone()),
        }
    }

    pub fn render(&self, page: usize, scale: f32) -> Result<([usize; 2], Vec<u8>)> {
        self.batch().render(page, scale)
    }

    /// A full-resolution patch for a text edit. Both the requested bounds and
    /// the returned pixel-aligned bounds are in displayed page coordinates.
    pub fn render_region(
        &self,
        page: usize,
        scale: f32,
        [left, top, right, bottom]: [f32; 4],
    ) -> Result<([f32; 4], epaint::ColorImage)> {
        let page = self.pdf.pages().get(page).context("Page not found")?;
        let (width, height) = page.render_dimensions();
        let scale = page_scale(width, height, scale)?;
        let w = (width * scale).floor();
        let h = (height * scale).floor();
        anyhow::ensure!(w >= 1. && h >= 1., "Empty page");
        // A page texture stretches its whole number of pixels across the page.
        // Keep its pixel grid even at fractional zoom and retain a texel around
        // each edge for linear interpolation.
        let dx = width / w;
        let dy = height / h;
        let x = ((left / dx).floor() - 1.).max(0.);
        let y = ((top / dy).floor() - 1.).max(0.);
        let r = ((right / dx).ceil() + 1.).min(w);
        let b = ((bottom / dy).ceil() + 1.).min(h);
        anyhow::ensure!(x < r && y < b, "Empty page region");
        // Render with the page's exact clip and origin. Moving the renderer's
        // origin by even a whole pixel can change antialiasing or interpolation.
        let keep_full = (r - x) * (b - y) >= w * h * 0.5;
        let pixels = rasterize_layer(
            page,
            &hayro::RenderCache::with_images(&self.images),
            scale,
            None,
            false,
            (!keep_full).then_some([r as u16, b as u16]),
        );
        if keep_full {
            return Ok(([0., 0., width, height], pixels));
        }
        let patch = if x == 0. && y == 0. {
            pixels
        } else {
            pixels.region_by_pixels(
                [x as usize, y as usize],
                [(r - x) as usize, (b - y) as usize],
            )
        };
        Ok(([x * dx, y * dy, r * dx, b * dy], patch))
    }
}

fn page_scale(width: f32, height: f32, scale: f32) -> Result<f32> {
    anyhow::ensure!(scale.is_finite() && scale > 0., "Invalid page render scale");
    Ok(scale
        .min((MAX_RASTER_PIXELS / (width * height)).sqrt())
        .min(8192.0 / width.max(height))
        .max(0.001))
}

impl PageBatch<'_> {
    pub fn render(&mut self, page: usize, scale: f32) -> Result<([usize; 2], Vec<u8>)> {
        let page = self.pdf.pages().get(page).context("Page not found")?;
        let (width, height) = page.render_dimensions();
        let scale = page_scale(width, height, scale)?;
        // The viewer may display a best-effort page. A flattened export
        // cannot recover missing pixels once that rendering replaces it.
        anyhow::ensure!(
            !page.raw().contains_key(b"Contents")
                || page.page_stream().is_some()
                || page
                    .raw()
                    .get::<hayro::hayro_syntax::object::Null>(b"Contents")
                    .is_some(),
            "The complete page content could not be decoded."
        );
        let failed = Arc::new(AtomicBool::new(false));
        let signal = failed.clone();
        let mut settings = crate::render_fonts::settings();
        settings.warning_sink = Arc::new(move |warning| {
            if matches!(warning, interpret::InterpreterWarning::ImageDecodeFailure) {
                signal.store(true, Ordering::Relaxed);
            }
        });
        let raster = hayro::render(
            page,
            self.resources.next_page(),
            &settings,
            &hayro::RenderSettings::default(),
            &hayro::PixmapSettings {
                x_scale: scale,
                y_scale: scale,
                bg_color: hayro::vello_cpu::color::palette::css::WHITE,
            },
        );
        anyhow::ensure!(
            !failed.load(Ordering::Relaxed),
            "An image on this page could not be decoded. The page may be incomplete."
        );
        Ok((
            [raster.width() as usize, raster.height() as usize],
            raster.take_rgba8(hayro::vello_cpu::peniko::ImageAlphaType::AlphaPremultiplied),
        ))
    }
}
/// Render one displayed page to premultiplied RGBA, outside any worker.
pub fn render_page(bytes: &[u8], page: usize, scale: f32) -> Result<([usize; 2], Vec<u8>)> {
    PageRenderer::new(bytes)?.render(page, scale)
}

fn image_render_copy(doc: &mut lopdf::Document) -> Option<Vec<u8>> {
    // Display preparation must never prevent a PDF from opening. Preserve the
    // source on malformed/unsupported appearance metadata or serialization errors.
    crate::annotations::interpolated_image_override(doc)
        .ok()
        .flatten()
}

// Only an actual appearance override needs a second buffer. Keep the original lazy
// so a borrowed PageRenderer input is copied only if Hayro needs to own it.
fn open_render_pdf(
    rendering: Option<Vec<u8>>,
    original: impl FnOnce() -> Result<Pdf, LoadPdfError>,
) -> Result<Pdf> {
    if let Some(bytes) = rendering
        && let Ok(pdf) = Pdf::new(bytes)
    {
        return Ok(pdf);
    }
    original().map_err(|error| anyhow::anyhow!("Could not read this PDF ({error:?})"))
}

/// Exact original bytes, atomically published to a fresh path. Existing files are never replaced.
pub fn save_copy(destination: &Path, bytes: &[u8]) -> Result<()> {
    crate::write_new(destination, bytes)
}

#[cfg(test)]
mod render_copy_tests {
    use super::*;

    #[test]
    fn unmodified_rendering_uses_the_shared_document_buffer() {
        let bytes: Arc<[u8]> = crate::convert::blank(200., 100.).unwrap().into();
        let mut doc = lopdf::Document::load_mem(&bytes).unwrap();
        let rendering = image_render_copy(&mut doc);
        assert!(rendering.is_none());
        let pdf = open_render_pdf(rendering, || Pdf::new(Arc::new(bytes.clone()))).unwrap();
        assert_eq!(pdf.data().as_ref().as_ptr(), bytes.as_ptr());
    }

    #[test]
    fn unsupported_derived_pdf_falls_back_to_original_without_changing_it() {
        let source = crate::convert::blank(200., 100.).unwrap();
        let original = source.clone();
        let parsed = open_render_pdf(Some(b"invalid viewing copy".to_vec()), || {
            Pdf::new(source.clone())
        })
        .unwrap();
        assert_eq!(parsed.pages().len(), 1);
        assert_eq!(parsed.pages()[0].render_dimensions(), (200., 100.));
        assert_eq!(source, original);
        assert!(
            open_render_pdf(Some(b"invalid viewing copy".to_vec()), || {
                Pdf::new(b"invalid original".to_vec())
            })
            .is_err()
        );
    }
}
