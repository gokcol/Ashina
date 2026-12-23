//! Replace a rectangular text selection while preserving layout or reflowing it.
use crate::annotations::{self, Annotation, PreparedDocument};
use anyhow::{Context, Result, ensure};
use lopdf::{Dictionary, Object, Stream, StringFormat};
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq)]
pub struct Selection {
    /// Stable text-showing ordinals and expected contents on the selected page.
    pub runs: Vec<(usize, String)>,
    pub annotations: Vec<(String, String)>,
}

#[derive(Clone, Debug)]
pub struct Replacement {
    pub selection: Selection,
    pub spans: Vec<crate::rich_text::Span>,
    /// Preserved hard-line origins; empty opts into the existing reflow writer.
    pub layout: Vec<crate::rich_text::LineLayout>,
    pub text: String,
    /// Displayed page coordinates: left, top, width, height.
    pub rect: [f32; 4],
    pub size: f32,
    pub color: [f32; 3],
    pub format: crate::text_style::TextFormat,
}

/// Rotate edited document text as one content layer, in the same undoable edit.
pub fn replace_rotated(
    bytes: &[u8],
    page: u32,
    block: &Replacement,
    rotation: f32,
) -> Result<Vec<u8>> {
    ensure!(rotation.is_finite(), "Invalid text rotation");
    replace_with_rotation(bytes, page, block, Some(rotation))
}

pub fn replace(bytes: &[u8], page: u32, block: &Replacement) -> Result<Vec<u8>> {
    replace_with_rotation(bytes, page, block, None)
}

fn replace_with_rotation(
    bytes: &[u8],
    page: u32,
    block: &Replacement,
    rotation: Option<f32>,
) -> Result<Vec<u8>> {
    let doc = crate::content::editable(bytes)?;
    if let Some(marks) = updated_layer(&doc, page, block, rotation)? {
        return annotations::write_parsed(doc, &annotations::page_geometry(bytes)?, &marks, true);
    }
    replace_selection(doc, bytes, page, block, rotation)
}

/// Prepare a session edit on the worker, retaining the result of the writer's
/// reopen check for text layers. Native blocks follow the same checked writer.
pub fn prepare_change(
    bytes: &[u8],
    page: u32,
    block: &Replacement,
    rotation: Option<f32>,
) -> Result<PreparedDocument> {
    ensure!(rotation.is_none_or(f32::is_finite), "Invalid text rotation");
    let doc = crate::content::editable(bytes)?;
    if let Some(marks) = updated_layer(&doc, page, block, rotation)? {
        return annotations::prepare_annotations(doc, &annotations::page_geometry(bytes)?, &marks);
    }
    PreparedDocument::from_bytes(replace_selection(doc, bytes, page, block, rotation)?)
}

fn updated_layer(
    doc: &lopdf::Document,
    page: u32,
    block: &Replacement,
    rotation: Option<f32>,
) -> Result<Option<Vec<Annotation>>> {
    if block.selection.runs.is_empty() && block.selection.annotations.len() == 1 {
        let (id, expected) = &block.selection.annotations[0];
        let mut marks = annotations::load(doc);
        if marks.iter().any(|a| &a.id == id && a.object.text.is_some()) {
            crate::text_layer::update_layer(&mut marks, page, id, expected, block, rotation)?;
            return Ok(Some(marks));
        }
    }
    Ok(None)
}

fn replace_selection(
    doc: lopdf::Document,
    bytes: &[u8],
    page: u32,
    block: &Replacement,
    rotation: Option<f32>,
) -> Result<Vec<u8>> {
    validate_replacement(block)?;
    let stripped = strip_selection(doc, bytes, page, &block.selection)?;
    if block.text.trim().is_empty() {
        return Ok(stripped);
    }
    write_replacement(&stripped, page, block, rotation)
}

/// A validated, text-free background shared by the live preview and the writer.
/// Only native text can use this shortcut. Annotation-backed layers have their
/// own identity and must be updated in place by the regular replacement path.
pub struct NativeBackground {
    page: u32,
    selection: Selection,
    bytes: Vec<u8>,
}

impl NativeBackground {
    pub fn prepare(bytes: &[u8], page: u32, selection: Selection) -> Result<Self> {
        ensure!(
            !selection.runs.is_empty() && selection.annotations.is_empty(),
            "Expected native PDF text"
        );
        let doc = crate::content::editable(bytes)?;
        let bytes = strip_selection(doc, bytes, page, &selection)?;
        Ok(Self {
            page,
            selection,
            bytes,
        })
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Apply only to the exact selection that was removed. The replacement
    /// text and its formatting may have changed since preview generation.
    pub fn replace(
        &self,
        page: u32,
        block: &Replacement,
        rotation: Option<f32>,
    ) -> Result<Vec<u8>> {
        ensure!(
            page == self.page && block.selection == self.selection,
            "The selected text changed"
        );
        ensure!(rotation.is_none_or(f32::is_finite), "Invalid text rotation");
        validate_replacement(block)?;
        if block.text.trim().is_empty() {
            return Ok(self.bytes.clone());
        }
        write_replacement(&self.bytes, page, block, rotation)
    }
}

fn validate_replacement(block: &Replacement) -> Result<()> {
    ensure!(
        block.selection.runs.is_empty() || !crate::text_order::unsafe_to_edit(&block.text),
        "The replacement contains unsupported or unmapped characters. The original text is unchanged."
    );
    Ok(())
}

fn strip_selection(
    mut doc: lopdf::Document,
    bytes: &[u8],
    page: u32,
    selection: &Selection,
) -> Result<Vec<u8>> {
    let id = *doc.get_pages().get(&page).context("Page not found")?;
    ensure!(
        selection.runs.len() + selection.annotations.len() <= 2000,
        "Select at most 2,000 text objects at a time"
    );
    ensure!(
        !selection.runs.is_empty() || !selection.annotations.is_empty(),
        "Select some text first"
    );
    let before = crate::text_geometry::runs(bytes, page)?;
    let fonts = doc.get_page_fonts(id)?;
    let mut selected = HashSet::new();
    let mut operators = HashSet::new();
    for (ordinal, expected) in &selection.runs {
        let run = before
            .get(*ordinal)
            .context("Selected text no longer exists")?;
        ensure!(
            run.text == *expected && run.rect.is_some(),
            "The text changed; select it again"
        );
        ensure!(
            !crate::text_order::unsafe_to_edit(expected),
            "This selection contains unsupported or unmapped characters. The original text is unchanged."
        );
        ensure!(
            !run.layout.as_ref().is_some_and(|g| g.vertical)
                && !fonts.get(run.font.as_bytes()).is_some_and(|font| font
                    .get_deref(b"Encoding", &doc)
                    .and_then(Object::as_name)
                    .is_ok_and(|name| name.ends_with(b"-V"))),
            "Edit a single vertical run to preserve its writing direction."
        );
        ensure!(selected.insert(*ordinal), "Duplicate text selection");
        operators.insert(run.operator_index);
    }
    let mut content = crate::content::for_rewrite(&doc, id)?;
    crate::document::clear_replaced_text(&mut content.operations, &operators)?;
    let mut render_mode = 0;
    let mut stack = Vec::new();
    for (index, op) in content.operations.iter_mut().enumerate() {
        match op.operator.as_str() {
            "q" => stack.push(render_mode),
            "Q" => render_mode = stack.pop().context("Unbalanced graphics state")?,
            "Tr" => {
                render_mode = op
                    .operands
                    .first()
                    .context("Missing text render mode")?
                    .as_i64()?
            }
            _ => {}
        }
        if operators.contains(&index) {
            ensure!(
                render_mode < 4,
                "Text used as a clipping mask cannot be grouped"
            );
            // Keep quote operators' line movement/spacing but remove their actual
            // strings. Never conceal the original words in an invisible text layer.
            let empty = Object::String(vec![], StringFormat::Hexadecimal);
            match op.operator.as_str() {
                "TJ" => op.operands = vec![Object::Array(vec![empty])],
                "\"" => op.operands[2] = empty,
                _ => op.operands[0] = empty,
            }
        }
    }
    let stream = doc.add_object(Stream::new(Dictionary::new(), content.encode()?));
    doc.get_dictionary_mut(id)?.set("Contents", stream);
    let mut annotations = if selection.annotations.is_empty() {
        Vec::new()
    } else {
        crate::annotations::load(&doc)
    };
    let mut ids = HashSet::new();
    for (id, expected) in &selection.annotations {
        let a = annotations
            .iter()
            .find(|a| &a.id == id)
            .context("Text box no longer exists")?;
        ensure!(
            a.page + 1 == page as usize
                && matches!(&a.kind, crate::annotations::Kind::Text { text } if text == expected),
            "The text box changed; select it again"
        );
        ensure!(ids.insert(id.clone()), "Duplicate text box selection");
    }
    annotations.retain(|a| !ids.contains(&a.id));
    let stripped = crate::content::serialize(&mut doc)?;
    drop(doc);
    let stripped = if ids.is_empty() {
        stripped
    } else {
        crate::annotations::export(&stripped, &annotations)?
    };
    // A removed show operation may have advanced another, unselected run in the
    // same text object. Reject that transaction rather than moving neighboring text.
    let after = crate::text_geometry::runs(&stripped, page)?;
    ensure!(
        before.len() == after.len(),
        "Text structure changed unexpectedly"
    );
    for (ordinal, (a, b)) in before.iter().zip(&after).enumerate() {
        if selected.contains(&ordinal) {
            continue;
        }
        let unchanged = match (a.rect, b.rect) {
            (Some(a), Some(b)) => a.into_iter().zip(b).all(|(a, b)| (a - b).abs() < 0.1),
            (None, None) => true,
            _ => false,
        };
        ensure!(
            a.text == b.text && unchanged,
            "This selection shares positioning with nearby text. Include the complete line and try again."
        );
    }
    Ok(stripped)
}

fn write_replacement(
    stripped: &[u8],
    page: u32,
    block: &Replacement,
    rotation: Option<f32>,
) -> Result<Vec<u8>> {
    // Check the actual replacement and all neighboring runs before
    // converting native page text to a rotated editable layer.
    if let Some(angle) = rotation {
        return crate::text_layer::add_rotated(stripped, page, block, angle);
    }
    if !block.layout.is_empty() {
        let fallback;
        let spans = if block.spans.is_empty() {
            fallback = vec![crate::rich_text::Span {
                range: 0..block.text.len(),
                font: block.format.font.clone(),
                size: block.size,
                color: block.color,
            }];
            &fallback
        } else {
            &block.spans
        };
        return crate::rich_text::add_positioned(
            stripped,
            page,
            &block.text,
            block.rect,
            spans,
            &block.layout,
        );
    }
    if !block.spans.is_empty() {
        return crate::rich_text::add_aligned(
            stripped,
            page,
            &block.text,
            block.rect,
            &block.spans,
            block.format.alignment,
        );
    }
    crate::content::add_text_styled(
        stripped,
        page,
        &block.text,
        block.rect,
        block.size,
        block.color,
        &block.format,
    )
}
