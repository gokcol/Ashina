use anyhow::{Context, Result, bail, ensure};
use hayro::{PixmapSettings, RenderSettings, hayro_syntax::Pdf};
use lopdf::{
    Dictionary, Document, Object, Stream, StringFormat,
    content::{Content, Operation},
    dictionary,
};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    time::Instant,
};

pub const ORIGINAL: &str = "Invoice total: 1250.00 EUR";
pub const REPLACEMENT: &str = "Invoice total: 1450.00 EUR";
pub const TURKISH_ORIGINAL: &str = "İstanbul: sözleşme gözden geçirildi.";
pub const TURKISH_REPLACEMENT: &str = "İstanbul: sözleşme onaylandı.";

#[derive(Clone, Debug, Serialize)]
pub struct TextRun {
    pub operator_index: usize,
    pub operator: String,
    pub font: String,
    pub base_font: String,
    pub text: String,
    pub rect: Option<[f32; 4]>,
    pub size: f32,
    pub color: [f32; 3],
    /// Display geometry and reconstructed word gaps. `text` above remains the
    /// exact decoded operator contents used to validate replacement transactions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<RunLayout>,
}

/// Baseline geometry uses glyph advances, which include sidebearings; an ink
/// bounding box alone cannot distinguish a word gap from a narrow digit.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RunLayout {
    pub vertical: bool,
    #[serde(skip)]
    pub actual_text: Option<std::sync::Arc<str>>,
    pub text: String,
    pub origin: [f32; 2],
    pub end: [f32; 2],
    pub direction: [f32; 2],
    pub space_width: f32,
}

impl RunLayout {
    /// Whether the advance gap to a following fragment represents a word space.
    /// Existing whitespace is always retained; different baselines are not joined.
    pub fn needs_space_before(&self, next: &Self) -> bool {
        if self.text.ends_with(char::is_whitespace)
            || next.text.starts_with(char::is_whitespace)
            || self.direction[0] * next.direction[0] + self.direction[1] * next.direction[1] < 0.99
        {
            return false;
        }
        let delta = [next.origin[0] - self.end[0], next.origin[1] - self.end[1]];
        let along = delta[0] * self.direction[0] + delta[1] * self.direction[1];
        let across = (delta[0] * self.direction[1] - delta[1] * self.direction[0]).abs();
        let space = self.space_width.max(next.space_width);
        space > 0. && across <= (space * 0.5).max(0.1) && along > space * 0.5 + 0.01
    }
}

pub fn has_signatures(doc: &Document) -> bool {
    crate::signature_edit::signature_dictionaries(doc)
        .next()
        .is_some()
}

pub(crate) fn shown_bytes(op: &Operation) -> Result<Option<Vec<u8>>> {
    Ok(match op.operator.as_str() {
        "Tj" | "'" => Some(
            op.operands
                .first()
                .context("missing text operand")?
                .as_str()?
                .to_vec(),
        ),
        "\"" => Some(
            op.operands
                .get(2)
                .context("missing quoted text operand")?
                .as_str()?
                .to_vec(),
        ),
        "TJ" => Some(
            op.operands
                .first()
                .context("missing TJ operand")?
                .as_array()?
                .iter()
                .filter_map(|o| o.as_str().ok())
                .flatten()
                .copied()
                .collect(),
        ),
        _ => None,
    })
}

/// Do not leave a stale accessibility string over deleted/replaced text.
/// A shared ActualText span can only be replaced as one unit. Keep MCIDs,
/// clipping, and other marked-content properties in place.
pub(crate) fn clear_replaced_text(
    ops: &mut [Operation],
    selected: &std::collections::HashSet<usize>,
) -> Result<()> {
    let mut stack = Vec::new();
    let mut count = 0;
    let mut replaced = 0;
    for i in 0..ops.len() {
        let op = &ops[i];
        match op.operator.as_str() {
            "BDC" | "BMC" => stack.push((i, count, replaced)),
            "EMC" => {
                if let Some((start, total, edits)) = stack.pop()
                    && edits != replaced
                    && let Some(Object::Dictionary(props)) = ops[start].operands.get_mut(1)
                    && props.has(b"ActualText")
                {
                    ensure!(
                        count - total == replaced - edits,
                        "This line shares a text description. Select the complete line to edit it safely."
                    );
                    props.remove(b"ActualText");
                }
            }
            "Tj" | "TJ" | "'" | "\"" if shown_bytes(op)?.is_some_and(|v| !v.is_empty()) => {
                count += 1;
                if selected.contains(&i) {
                    replaced += 1;
                }
            }
            _ => {}
        }
    }
    ensure!(
        !stack.iter().any(|&(start, _, edits)| edits != replaced
            && ops[start]
                .operands
                .get(1)
                .and_then(|o| o.as_dict().ok())
                .is_some_and(|d| d.has(b"ActualText"))),
        "The text description is incomplete. Cannot safely replace this text."
    );
    Ok(())
}

fn vertical_codes(name: &[u8], old: &str, text: &str) -> Result<()> {
    ensure!(
        name.starts_with(b"Uni") && (name.ends_with(b"-UCS2-V") || name.ends_with(b"-UTF16-V")),
        "This vertical font has no supported Unicode mapping. The original text is unchanged."
    );
    ensure!(
        text.is_empty() || old.chars().count() == text.chars().count(),
        "Keep the same number of characters to preserve vertical spacing."
    );
    ensure!(
        unicode_codes_mapped(name, text),
        "This vertical font cannot display one of the replacement characters."
    );
    Ok(())
}

fn unicode_codes_mapped(name: &[u8], text: &str) -> bool {
    use hayro::hayro_interpret::hayro_cmap::{CMap, CMapName};
    let resolver = crate::render_fonts::settings().cmap_resolver;
    let Some(data) = resolver(CMapName::from_bytes(name)) else {
        return false;
    };
    let Some(cmap) = CMap::parse(data, move |n| resolver(n)) else {
        return false;
    };
    text.chars().all(|c| {
        c.len_utf16() == 1
            && cmap
                .lookup_cid_code(c as u32, 2)
                .is_some_and(|cid| cid != 0)
    })
}

/// These CMaps never represent a space with a single byte, so Tw cannot
/// affect their advances. UTF-16 CMaps can also contain four-byte codes.
fn multibyte_cmap(name: &[u8]) -> bool {
    let Some(base) = name
        .strip_suffix(b"-H")
        .or_else(|| name.strip_suffix(b"-V"))
    else {
        return false;
    };
    base == b"Identity"
        || base.starts_with(b"Uni") && (base.ends_with(b"-UCS2") || base.ends_with(b"-UTF16"))
}

fn positioned_span(parts: &[Object]) -> (usize, usize) {
    let ink = |part: &Object| part.as_str().is_ok_and(|s| !s.is_empty());
    let start = parts.iter().position(ink).unwrap_or(parts.len());
    let end = parts.iter().rposition(ink).map_or(start, |i| i + 1);
    (start, end)
}

/// Keep the positioning numbers in a TJ array when character boundaries
/// are known. Never split a variable-length character code by byte count.
fn replace_positioned(op: &mut Operation, codes: &[u8], width: usize) -> Result<()> {
    let array = op.operands[0].as_array_mut()?;
    let mut rest = codes;
    for obj in array {
        if let Object::String(data, _) = obj {
            ensure!(
                data.len().is_multiple_of(width) && data.len() <= rest.len(),
                "Unsupported glyph spacing"
            );
            let len = data.len();
            data.copy_from_slice(&rest[..len]);
            rest = &rest[data.len()..];
        }
    }
    ensure!(rest.is_empty(), "Positioned text length changed");
    Ok(())
}

// The next show can rely on this run's advance, even across changes of
// font or color. A new line or an explicit text matrix breaks the dependency.
fn dependent_show(ops: &[Operation], index: usize) -> Option<usize> {
    for (i, op) in ops.iter().enumerate().skip(index + 1) {
        match op.operator.as_str() {
            "Tj" | "TJ"
                if shown_bytes(op)
                    .ok()
                    .flatten()
                    .is_some_and(|b| !b.is_empty()) =>
            {
                return Some(i);
            }
            "BT" | "ET" | "Tm" | "Td" | "TD" | "T*" | "'" | "\"" => break,
            _ => {}
        }
    }
    None
}

fn show_bounds(bytes: &[u8], page: u32, index: usize) -> Result<[f32; 4]> {
    crate::text_geometry::runs(bytes, page)?
        .into_iter()
        .find(|run| run.operator_index == index)
        .and_then(|run| run.rect)
        .context("Cannot verify neighboring text. Select the complete line to edit it safely.")
}

pub fn text_runs(bytes: &[u8], page: u32) -> Result<Vec<TextRun>> {
    let doc = Document::load_mem(bytes)?;
    let page_id = *doc
        .get_pages()
        .get(&page)
        .context("page numbers start at 1")?;
    let content = doc.get_and_decode_page_content(page_id)?;
    text_runs_from(&doc, page_id, &content)
}

pub(crate) fn text_runs_from(
    doc: &Document,
    page_id: lopdf::ObjectId,
    content: &Content,
) -> Result<Vec<TextRun>> {
    let fonts = doc.get_page_fonts(page_id)?;
    let encodings = fonts
        .iter()
        .map(|(name, font)| Ok((name.clone(), font.get_font_encoding(doc)?)))
        .collect::<Result<BTreeMap<_, _>>>()?;
    let mut font = Vec::new();
    let mut size = 14.;
    let mut color = [0.; 3];
    let mut stack = Vec::new();
    let mut runs = Vec::new();
    for (i, op) in content.operations.iter().enumerate() {
        match op.operator.as_str() {
            "Tf" => {
                font = op
                    .operands
                    .first()
                    .context("missing font")?
                    .as_name()?
                    .to_vec();
                size = op
                    .operands
                    .get(1)
                    .and_then(|o| o.as_float().ok())
                    .unwrap_or(14.);
            }
            "rg" if op.operands.len() == 3 => {
                for (out, v) in color.iter_mut().zip(&op.operands) {
                    *out = v.as_float().unwrap_or(0.);
                }
            }
            "g" => {
                color = [op
                    .operands
                    .first()
                    .and_then(|o| o.as_float().ok())
                    .unwrap_or(0.); 3];
            }
            "k" if op.operands.len() == 4 => {
                let k = op.operands[3].as_float().unwrap_or(0.);
                for (out, v) in color.iter_mut().zip(&op.operands) {
                    *out = 1. - (v.as_float().unwrap_or(0.) + k).min(1.);
                }
            }
            "q" => stack.push((font.clone(), size, color)),
            "Q" => (font, size, color) = stack.pop().context("unbalanced graphics state")?,
            _ => {}
        }
        if let Some(raw) = shown_bytes(op)? {
            let encoding = encodings.get(&font).context("unsupported font encoding")?;
            runs.push(TextRun {
                operator_index: i,
                operator: op.operator.clone(),
                font: String::from_utf8_lossy(&font).into(),
                base_font: fonts
                    .get(&font)
                    .and_then(|f| f.get(b"BaseFont").ok())
                    .and_then(|n| n.as_name().ok())
                    .map(|n| String::from_utf8_lossy(n).into_owned())
                    .unwrap_or_default(),
                text: encoding.bytes_to_string(&raw)?,
                rect: None,
                size,
                color,
                layout: None,
            });
        }
    }
    Ok(runs)
}

/// Bounded editing: replace exactly one complete page-level text-showing run.
/// Encoding round trips prevent silently dropping glyphs. A fresh stream prevents
/// accidental changes to other pages sharing the old content stream.
pub fn replace_run(bytes: &[u8], page: u32, find: &str, replacement: &str) -> Result<Vec<u8>> {
    ensure!(!find.is_empty(), "search text must not be empty");
    ensure!(
        !replacement.contains(['\n', '\r']),
        "paragraph reflow is outside this proof"
    );
    let runs = text_runs(bytes, page)?;
    let matches: Vec<_> = runs.iter().filter(|r| r.text == find).collect();
    ensure!(
        matches.len() == 1,
        "Expected one complete text run; found {}",
        matches.len()
    );
    replace_text_object(bytes, page, matches[0].operator_index, find, replacement)
}

/// Edit a particular occurrence, even when the same words occur more than once.
pub fn replace_text_object(
    bytes: &[u8],
    page: u32,
    index: usize,
    expected: &str,
    replacement: &str,
) -> Result<Vec<u8>> {
    replace_text_object_reporting(bytes, page, index, expected, replacement).map(|(b, _)| b)
}

/// Like [`replace_text_object`], also returning the installed font families that
/// set the text when the PDF's own font cannot draw it (empty otherwise).
///
/// The run keeps its font when that font's program really contains every glyph.
/// Otherwise it is re-set with [`crate::unicode_text`]: the closest installed
/// match to the original font, falling back per character across installed
/// fonts, shaped and embedded as a subset, so any Unicode text can be written.
pub fn replace_text_object_reporting(
    bytes: &[u8],
    page: u32,
    index: usize,
    expected: &str,
    replacement: &str,
) -> Result<(Vec<u8>, Vec<String>)> {
    replace_text_object_inner(bytes, page, index, expected, replacement, true)
}

/// Let the line editor keep its own reflow and fallback path if the
/// original PDF font cannot represent this correction.
pub fn replace_in_original_font(
    bytes: &[u8],
    page: u32,
    index: usize,
    expected: &str,
    replacement: &str,
) -> Result<Vec<u8>> {
    replace_text_object_inner(bytes, page, index, expected, replacement, false).map(|(b, _)| b)
}

fn replace_text_object_inner(
    bytes: &[u8],
    page: u32,
    index: usize,
    expected: &str,
    replacement: &str,
    allow_substitution: bool,
) -> Result<(Vec<u8>, Vec<String>)> {
    ensure!(
        replacement.len() <= 32_768 && !replacement.contains(['\n', '\r']),
        "Use a single text run of at most 32 KB; paragraph reflow is not supported"
    );
    let mut doc = crate::content::editable(bytes)?;
    let page_id = *doc
        .get_pages()
        .get(&page)
        .context("Page numbers start at 1")?;
    let mut content = crate::content::for_rewrite(&doc, page_id)?;
    let runs = text_runs_from(&doc, page_id, &content)?;
    let selected = runs
        .iter()
        .find(|r| r.operator_index == index)
        .context("Text object no longer exists")?;
    ensure!(
        selected.text == expected,
        "The text changed; select it again before editing"
    );
    ensure!(
        !crate::text_order::unsafe_to_edit(expected)
            && !crate::text_order::unsafe_to_edit(replacement),
        "This text contains unsupported or unmapped characters. The original text is unchanged."
    );
    if expected == replacement {
        // Re-encoding may choose a different glyph for the same Unicode
        // value. Keep the original codes, positioning and ActualText intact.
        return Ok((bytes.to_vec(), Vec::new()));
    }
    clear_replaced_text(&mut content.operations, &[index].into_iter().collect())?;
    let seen: std::collections::HashSet<char> = runs
        .iter()
        .filter(|r| r.font == selected.font)
        .flat_map(|r| r.text.chars())
        .collect();
    let (own, fixed_width, space_is_word_code) = {
        let fonts = doc.get_page_fonts(page_id)?;
        let font = fonts
            .get(selected.font.as_bytes())
            .context("font disappeared")?;
        let encoding = font.get_font_encoding(&doc)?;
        let name = font
            .get_deref(b"Encoding", &doc)
            .and_then(Object::as_name)
            .unwrap_or_default();
        let vertical = name.ends_with(b"-V");
        if vertical {
            vertical_codes(name, expected, replacement)?;
        }
        let encoded = encoding.string_to_bytes(replacement);
        let supported =
            vertical || !name.starts_with(b"Uni") || unicode_codes_mapped(name, replacement);
        let reuse = supported
            && !crate::unicode_text::complex(replacement)
            && encoding
                .bytes_to_string(&encoded)
                .is_ok_and(|s| s == replacement)
            && crate::unicode_text::missing_glyphs(
                &doc,
                font,
                &selected.base_font,
                &seen,
                replacement,
            )
            .is_empty();
        ensure!(
            !vertical || reuse,
            "Cannot replace vertical text without its original font."
        );
        ensure!(
            allow_substitution || reuse,
            "The original font cannot display this replacement."
        );
        // Identity uses two-byte CIDs. The supported Unicode CMaps
        // also use two bytes for the BMP characters checked above.
        let width = if multibyte_cmap(name)
            && (!name.starts_with(b"Uni") || expected.chars().all(|c| c.len_utf16() == 1))
        {
            Some(2)
        } else if matches!(
            encoding,
            lopdf::Encoding::OneByteEncoding(_)
                | lopdf::Encoding::Differences(_)
                | lopdf::Encoding::SimpleEncoding(b"WinAnsiEncoding")
        ) || matches!(
            font.get_deref(b"Subtype", &doc).and_then(Object::as_name),
            Ok(b"Type1" | b"TrueType" | b"MMType1" | b"Type3")
        ) {
            Some(1)
        } else {
            None
        };
        // A Differences encoding can map the space glyph to a code other
        // than 0x20, or assign the 0x20 code to a different glyph.
        let space_is_word_code = !reuse
            && width == Some(1)
            && encoding.string_to_bytes(" ") == b" "
            && encoding.bytes_to_string(b" ").is_ok_and(|s| s == " ");
        (reuse.then_some(encoded), width, space_is_word_code)
    };
    let first = selected.operator_index;
    let next = dependent_show(&content.operations, first);
    let mut rise = 0.;
    let mut mode = 0;
    let mut word_spacing = 0.;
    let mut saved = Vec::new();
    for op in &content.operations[..=first] {
        match op.operator.as_str() {
            "q" => saved.push((rise, mode, word_spacing)),
            "Q" => (rise, mode, word_spacing) = saved.pop().context("Unbalanced graphics state")?,
            // The double-quote operator sets word spacing before showing
            // its own string. Its setting persists for subsequent runs.
            "Tw" | "\"" => {
                word_spacing = op
                    .operands
                    .first()
                    .context("Missing word spacing")?
                    .as_float()?
            }
            "Ts" => {
                rise = op
                    .operands
                    .first()
                    .context("Missing text rise")?
                    .as_float()?
            }
            "Tr" => {
                mode = op
                    .operands
                    .first()
                    .context("Missing text render mode")?
                    .as_i64()?
            }
            _ => {}
        }
    }
    ensure!(
        mode < 4,
        "Text used as a clipping mask cannot be replaced safely."
    );
    let mut families = vec![];
    let mut painted = replacement.to_owned();
    let inserted = match own {
        Some(encoded) => {
            let op = &mut content.operations[first];
            if op.operator == "TJ"
                && !encoded.is_empty()
                && let Some(width) = fixed_width
                && shown_bytes(op)?.is_some_and(|raw| raw.len() == encoded.len())
            {
                replace_positioned(op, &encoded, width)?;
            } else {
                let value = Object::String(encoded, StringFormat::Hexadecimal);
                match op.operator.as_str() {
                    "TJ" => {
                        // Keep the original start offset and final advance even
                        // if a longer word requires replacing internal kerning.
                        let parts = op.operands[0].as_array_mut()?;
                        let (start, end) = positioned_span(parts);
                        parts.splice(start..end, [value]);
                    }
                    "\"" => op.operands[2] = value,
                    _ => op.operands[0] = value,
                }
            }
            1
        }
        None => {
            use crate::unicode_text::{Preferred, Writer};
            let mut writer = Writer::new(&Preferred::LikePdfFont(selected.base_font.clone()))?;
            let line = writer.shape(replacement)?;
            painted = line.painted();
            let ids = writer.embed(&mut doc)?;
            let mut resources = crate::content::resources(&doc, page_id)?;
            let mut fonts = doc
                .dereference(resources.get(b"Font")?)?
                .1
                .as_dict()?
                .clone();
            let mut suffix = doc.max_id;
            let names: Vec<Option<String>> = ids
                .iter()
                .map(|id| {
                    id.map(|id| {
                        while fonts.has(format!("MyPDFText{suffix}").as_bytes()) {
                            suffix += 1;
                        }
                        let name = format!("MyPDFText{suffix}");
                        fonts.set(name.as_str(), id);
                        name
                    })
                })
                .collect();
            resources.set("Font", fonts);
            doc.get_dictionary_mut(page_id)?.set("Resources", resources);
            let op = &content.operations[first];
            // Quote operators move to the next line (and set spacing) before showing.
            let mut ops = match op.operator.as_str() {
                "'" => vec![Operation::new("T*", vec![])],
                "\"" => vec![
                    Operation::new("Tw", vec![op.operands[0].clone()]),
                    Operation::new("Tc", vec![op.operands[1].clone()]),
                    Operation::new("T*", vec![]),
                ],
                _ => vec![],
            };
            // Tw applies only to the single-byte space code. The fallback
            // font uses two-byte CIDs, so carry the original gap via TJ.
            let gap = if space_is_word_code && selected.size != 0. {
                word_spacing
            } else {
                0.
            };
            let mut shaped = writer.operations(&line, &names, selected.size, gap, rise)?;
            if op.operator == "TJ" {
                let parts = op.operands[0].as_array()?;
                let (start, end) = positioned_span(parts);
                if let Some(first) = shaped.iter_mut().find(|op| op.operator == "TJ") {
                    first.operands[0]
                        .as_array_mut()?
                        .splice(..0, parts[..start].iter().cloned());
                }
                if let Some(last) = shaped.iter_mut().rev().find(|op| op.operator == "TJ") {
                    last.operands[0]
                        .as_array_mut()?
                        .extend_from_slice(&parts[end..]);
                }
            }
            ops.extend(shaped);
            ops.push(Operation::new(
                "Tf",
                vec![
                    Object::Name(selected.font.as_bytes().to_vec()),
                    selected.size.into(),
                ],
            ));
            let count = ops.len();
            content.operations.splice(first..first + 1, ops);
            families = writer.families();
            count
        }
    };
    let stream = doc.add_object(Stream::new(Dictionary::new(), content.encode()?));
    doc.get_dictionary_mut(page_id)?.set("Contents", stream);
    let output = crate::content::serialize(&mut doc)?;
    // Compare exact ordered cluster labels. Sorting or deduplicating would
    // accept transposed words, missing repeats and broken character maps.
    let shown: String = text_runs(&output, page)?
        .iter()
        .filter(|r| (first..first + inserted).contains(&r.operator_index))
        .map(|r| r.text.as_str())
        .collect();
    ensure!(
        shown == painted,
        "Cannot verify the exact text in this font. The original is unchanged."
    );
    if let Some(next) = next {
        let before = show_bounds(bytes, page, next)?;
        let after = show_bounds(&output, page, next + inserted - 1)?;
        ensure!(
            before
                .into_iter()
                .zip(after)
                .all(|(a, b)| (a - b).abs() < 0.1),
            "This edit would move nearby text. Select the complete line and try again."
        );
    }
    Ok((output, families))
}

#[derive(Debug, Serialize)]
pub struct RenderEvidence {
    pub page: usize,
    pub width: u32,
    pub height: u32,
    pub milliseconds: u128,
    pub output: String,
}

pub fn render(bytes: &[u8], out: &Path, scale: f32) -> Result<Vec<RenderEvidence>> {
    ensure!(
        scale.is_finite() && scale > 0.0 && scale <= 4.0,
        "scale must be in (0, 4]"
    );
    let pdf = Pdf::new(bytes.to_vec()).map_err(|e| anyhow::anyhow!("Hayro parse failed: {e:?}"))?;
    std::fs::create_dir_all(out)?;
    let mut cache = crate::viewer::ExportCache::new(hayro::ImageCache::default());
    let mut evidence = Vec::new();
    for (i, page) in pdf.pages().iter().enumerate() {
        let (w, h) = page.render_dimensions();
        ensure!(
            w.is_finite()
                && h.is_finite()
                && w > 0.0
                && h > 0.0
                && w * scale <= 8192.0
                && h * scale <= 8192.0
                && w * h * scale * scale <= 32_000_000.0,
            "page exceeds proof rendering memory budget"
        );
        let start = Instant::now();
        let pixmap = hayro::render(
            page,
            cache.next_page(),
            &crate::render_fonts::settings(),
            &RenderSettings::default(),
            &PixmapSettings {
                x_scale: scale,
                y_scale: scale,
                bg_color: hayro::vello_cpu::color::palette::css::WHITE,
            },
        );
        let path = out.join(format!("page-{}.png", i + 1));
        crate::write_new(&path, &pixmap.into_png()?)?;
        evidence.push(RenderEvidence {
            page: i + 1,
            width: (w * scale) as u32,
            height: (h * scale) as u32,
            milliseconds: start.elapsed().as_millis(),
            output: path.display().to_string(),
        });
    }
    Ok(evidence)
}

fn op(name: &str, operands: Vec<Object>) -> Operation {
    Operation::new(name, operands)
}
fn line(font: &str, size: i64, y: i64, text: Object) -> Vec<Operation> {
    vec![
        op("BT", vec![]),
        op("Tf", vec![font.into(), size.into()]),
        op("Td", vec![72.into(), y.into()]),
        op("Tj", vec![text]),
        op("ET", vec![]),
    ]
}

/// Fixture with vector artwork, a raster image, a split TJ, an embedded Unicode
/// font, and a second cropped/rotated page sharing the original content stream.
pub fn fixture(font_path: &Path) -> Result<Vec<u8>> {
    let font_bytes =
        std::fs::read(font_path).context("provide a TrueType font with Turkish glyphs")?;
    let face = ttf_parser::Face::parse(&font_bytes, 0)?;
    let mut doc = Document::with_version("1.7");
    doc.reference_table.cross_reference_type = lopdf::xref::XrefType::CrossReferenceTable;
    let pages = doc.new_object_id();
    let latin_font = doc.add_object(dictionary! { "Type"=>"Font", "Subtype"=>"Type1", "BaseFont"=>"Courier", "Encoding"=>"WinAnsiEncoding" });
    let chars: BTreeSet<_> = [TURKISH_ORIGINAL, TURKISH_REPLACEMENT]
        .concat()
        .chars()
        .collect();
    let mut gid_map = vec![0u8; 131072];
    let mut widths = Vec::new();
    let mut mappings = String::new();
    for c in &chars {
        let code = *c as usize;
        let glyph = face.glyph_index(*c).context("font missing Turkish glyph")?;
        gid_map[code * 2..code * 2 + 2].copy_from_slice(&glyph.0.to_be_bytes());
        let width = i64::from(face.glyph_hor_advance(glyph).unwrap_or(0)) * 1000
            / i64::from(face.units_per_em());
        widths.extend([
            Object::Integer(code as i64),
            Object::Array(vec![width.into()]),
        ]);
        mappings.push_str(&format!("<{code:04X}> <{code:04X}>\n"));
    }
    let cmap = format!(
        "/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def /CMapName /MyPDFUnicode def /CMapType 2 def 1 begincodespacerange <0000> <FFFF> endcodespacerange {} beginbfchar {} endbfchar endcmap CMapName currentdict /CMap defineresource pop end end",
        chars.len(),
        mappings
    );
    let cmap_id = doc.add_object(Stream::new(Dictionary::new(), cmap.into_bytes()));
    let map_id = doc.add_object(Stream::new(Dictionary::new(), gid_map));
    let bbox = face.global_bounding_box();
    let units = i64::from(face.units_per_em());
    let font_data = doc.add_object(Stream::new(
        dictionary! {"Length1"=>font_bytes.len() as i64},
        font_bytes.clone(),
    ));
    let desc = doc.add_object(dictionary! {"Type"=>"FontDescriptor", "FontName"=>"MyPDFUnicode", "Flags"=>32, "FontBBox"=>vec![(i64::from(bbox.x_min)*1000/units).into(), (i64::from(bbox.y_min)*1000/units).into(), (i64::from(bbox.x_max)*1000/units).into(), (i64::from(bbox.y_max)*1000/units).into()], "ItalicAngle"=>0, "Ascent"=>i64::from(face.ascender())*1000/units, "Descent"=>i64::from(face.descender())*1000/units, "CapHeight"=>700, "StemV"=>80, "FontFile2"=>font_data});
    let cid = doc.add_object(dictionary! {"Type"=>"Font", "Subtype"=>"CIDFontType2", "BaseFont"=>"MyPDFUnicode", "CIDSystemInfo"=>dictionary!{"Registry"=>Object::string_literal("Adobe"), "Ordering"=>Object::string_literal("Identity"), "Supplement"=>0}, "FontDescriptor"=>desc, "CIDToGIDMap"=>map_id, "W"=>widths, "DW"=>1000});
    let unicode_font = doc.add_object(dictionary! {"Type"=>"Font", "Subtype"=>"Type0", "BaseFont"=>"MyPDFUnicode", "Encoding"=>"Identity-H", "DescendantFonts"=>vec![cid.into()], "ToUnicode"=>cmap_id});
    let pixels: Vec<u8> = (0..16)
        .flat_map(|i| {
            if (i + i / 4) % 2 == 0 {
                vec![30, 100, 200]
            } else {
                vec![235, 180, 60]
            }
        })
        .collect();
    let image = doc.add_object(Stream::new(dictionary! {"Type"=>"XObject", "Subtype"=>"Image", "Width"=>4, "Height"=>4, "ColorSpace"=>"DeviceRGB", "BitsPerComponent"=>8}, pixels));
    let resources = doc.add_object(dictionary! {"Font"=>dictionary!{"F1"=>latin_font, "F2"=>unicode_font}, "XObject"=>dictionary!{"Im1"=>image}});
    let mut operations = vec![
        op("q", vec![]),
        op("rg", vec![0.90.into(), 0.95.into(), 1.0.into()]),
        op("re", vec![50.into(), 560.into(), 512.into(), 100.into()]),
        op("f", vec![]),
        op("Q", vec![]),
    ];
    operations.extend(line("F1", 24, 716, Object::string_literal("Ashina")));
    operations.extend(line(
        "F1",
        12,
        684,
        Object::string_literal("Real content editing + digital signatures"),
    ));
    operations.extend(line("F1", 14, 620, Object::string_literal(ORIGINAL)));
    operations.extend(line(
        "F2",
        14,
        580,
        Object::String(
            TURKISH_ORIGINAL
                .encode_utf16()
                .flat_map(u16::to_be_bytes)
                .collect(),
            StringFormat::Hexadecimal,
        ),
    ));
    operations.extend(vec![
        op("BT", vec![]),
        op("Tf", vec!["F1".into(), 14.into()]),
        op("Td", vec![72.into(), 520.into()]),
        op(
            "TJ",
            vec![Object::Array(vec![
                Object::string_literal("Split text "),
                0.into(),
                Object::string_literal("example"),
            ])],
        ),
        op("ET", vec![]),
    ]);
    operations.extend(vec![
        op("q", vec![]),
        op(
            "cm",
            vec![
                80.into(),
                0.into(),
                0.into(),
                80.into(),
                72.into(),
                350.into(),
            ],
        ),
        op("Do", vec!["Im1".into()]),
        op("Q", vec![]),
    ]);
    operations.extend(line(
        "F1",
        11,
        300,
        Object::string_literal("Vector background and raster image must survive edits."),
    ));
    operations.extend(line(
        "F1",
        10,
        84,
        Object::string_literal("Synthetic fixture. No personal document or identity used."),
    ));
    let content = doc.add_object(Stream::new(
        Dictionary::new(),
        Content { operations }.encode()?,
    ));
    let first = doc.add_object(dictionary! {"Type"=>"Page", "Parent"=>pages, "MediaBox"=>vec![0.into(),0.into(),612.into(),792.into()], "Resources"=>resources, "Contents"=>content});
    let second = doc.add_object(dictionary! {"Type"=>"Page", "Parent"=>pages, "MediaBox"=>vec![0.into(),0.into(),612.into(),792.into()], "CropBox"=>vec![36.into(),36.into(),576.into(),756.into()], "Rotate"=>90, "Resources"=>resources, "Contents"=>content});
    doc.objects.insert(
        pages,
        dictionary! {"Type"=>"Pages", "Kids"=>vec![first.into(),second.into()], "Count"=>2}.into(),
    );
    let catalog = doc.add_object(dictionary! {"Type"=>"Catalog", "Pages"=>pages});
    doc.trailer.set("Root", catalog);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes)?;
    Ok(bytes)
}

pub fn default_font() -> Result<std::path::PathBuf> {
    for path in [
        #[cfg(target_os = "android")]
        "/system/fonts/Roboto-Regular.ttf",
        #[cfg(target_os = "android")]
        "/system/fonts/RobotoFlex-Regular.ttf",
        #[cfg(target_os = "android")]
        "/system/fonts/NotoSans-Regular.ttf",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "C:\\Windows\\Fonts\\arial.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ] {
        if Path::new(path).is_file() {
            return Ok(path.into());
        }
    }
    bail!("provide --font pointing to a TrueType font with Turkish glyphs")
}

/// Explicitly prepare an unsigned copy for the signing writer's verified format.
/// Rewriting an already signed document here is forbidden.
pub fn prepare_signing_copy(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut doc = Document::load_mem(bytes)?;
    ensure!(
        !doc.is_encrypted(),
        "encrypted PDFs are outside milestone 0"
    );
    ensure!(
        !has_signatures(&doc),
        "signed bytes cannot be normalized; preserve the signed original"
    );
    doc.prune_objects();
    doc.renumber_objects();
    doc.reference_table.cross_reference_type = lopdf::xref::XrefType::CrossReferenceTable;
    let mut output = Vec::new();
    doc.save_to(&mut output)?;
    Ok(output)
}
