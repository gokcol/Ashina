//! Edit signed PDFs without breaking their signatures.
//!
//! Signed bytes are never rewritten. After the user explicitly unlocks a signed
//! document, edits work on an in-memory copy, and saving appends only the changed
//! objects as an incremental update (ISO 32000-1, 7.5.6). Every signature still
//! verifies for the revision it covers; readers report that the document changed
//! after signing. Removing a signature is an incremental update too.
use anyhow::{Context, Result, ensure};
use lopdf::{Dictionary, Document, IncrementalDocument, Object, ObjectId, Stream, dictionary};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

const REMOVED_SIGNATURES: &str = "AshinaRemovedSignatures";

fn registry() -> &'static Mutex<HashSet<[u8; 32]>> {
    static UNLOCKED: OnceLock<Mutex<HashSet<[u8; 32]>>> = OnceLock::new();
    UNLOCKED.get_or_init(Default::default)
}

/// Signature dictionaries: `/Type /Sig` (or `/DocTimeStamp`) with a byte range.
pub(crate) fn signature_dictionaries(
    doc: &Document,
) -> impl Iterator<Item = (ObjectId, &Dictionary)> {
    doc.objects.iter().filter_map(|(id, o)| {
        let d = o.as_dict().ok()?;
        // A /V entry may carry the whole signature dictionary inline.
        // Protect it on opening, unlocking and incremental saves as well.
        let is_signature = |dict: &Dictionary| {
            dict.get(b"Type")
                .and_then(Object::as_name)
                .is_ok_and(|v| v == b"Sig" || v == b"DocTimeStamp")
                || dict.has(b"ByteRange") && dict.has(b"Contents")
        };
        if is_signature(d) {
            Some((*id, d))
        } else {
            let inline = d.get(b"V").and_then(Object::as_dict).ok()?;
            is_signature(inline).then_some((*id, inline))
        }
    })
}
/// Each signature is identified by its signature value, which survives rewrites.
fn fingerprints(doc: &Document) -> Vec<[u8; 32]> {
    signature_dictionaries(doc)
        .map(|(_, d)| {
            let contents = d.get(b"Contents").and_then(Object::as_str).unwrap_or(&[]);
            Sha256::digest(contents).into()
        })
        .collect()
}

/// Permit edits to this signed document for the rest of the session. Saving must
/// then use [`incremental_update`] against these bytes.
pub fn unlock(bytes: &[u8]) -> Result<()> {
    let doc = Document::load_mem(bytes)?;
    ensure!(
        !crate::forms::xfa::present(&doc),
        crate::forms::xfa::READ_ONLY
    );
    ensure!(!doc.is_encrypted(), "Encrypted PDFs cannot be edited");
    registry().lock().unwrap().extend(fingerprints(&doc));
    Ok(())
}
/// True when the document is signed and the user unlocked every signature in it.
pub fn is_unlocked(doc: &Document) -> bool {
    let prints = fingerprints(doc);
    let registry = registry().lock().unwrap();
    !prints.is_empty() && prints.iter().all(|p| registry.contains(p))
}

/// Objects equal for saving purposes; a stream's file offset is not content.
fn same(a: &Object, b: &Object) -> bool {
    match (a, b) {
        (Object::Stream(x), Object::Stream(y)) => x.dict == y.dict && x.content == y.content,
        _ => a == b,
    }
}
fn container(object: &Object) -> bool {
    object
        .type_name()
        .is_ok_and(|name| [b"ObjStm".as_slice(), b"XRef".as_slice()].contains(&name))
}

/// Append `edited`'s changes to `original` as an incremental update, so the
/// original bytes (and the signatures over them) stay intact.
pub fn incremental_update(original: &[u8], edited: &[u8]) -> Result<Vec<u8>> {
    let prev = Document::load_mem(original)?;
    let next = Document::load_mem(edited)?;
    append_changes(original, &prev, &next)
}

fn append_changes(original: &[u8], prev: &Document, next: &Document) -> Result<Vec<u8>> {
    ensure!(
        !crate::forms::xfa::present(prev),
        crate::forms::xfa::READ_ONLY
    );
    ensure!(!prev.is_encrypted(), "Encrypted PDFs cannot be edited");
    let mut update = IncrementalDocument::create_from(original.to_vec(), prev.clone());
    let mut changed = 0;
    for (id, object) in &next.objects {
        if container(object) || prev.objects.get(id).is_some_and(|old| same(old, object)) {
            continue;
        }
        update.new_document.objects.insert(*id, object.clone());
        changed += 1;
    }
    for key in [b"Root".as_slice(), b"Info"] {
        if let Ok(value) = next.trailer.get(key) {
            update.new_document.trailer.set(key, value.clone());
        }
    }
    update.new_document.max_id = prev.max_id.max(next.max_id);
    if changed == 0 {
        return Ok(original.to_vec());
    }
    let mut output = vec![];
    update.save_to(&mut output)?;
    ensure!(output.starts_with(original), "The signed bytes changed");
    verify_preserved(original, &output, prev, next)?;
    Ok(output)
}

/// Every signature that verified before still verifies for its revision,
/// unless the update deliberately cleared its field or detached its placed widget.
fn verify_preserved(
    original: &[u8],
    output: &[u8],
    prev: &Document,
    next: &Document,
) -> Result<()> {
    let ok = |bytes: &[u8]| -> Result<HashSet<ObjectId>> {
        Ok(crate::signing::verify(bytes, None)?
            .into_iter()
            .filter(|s| s.crypto_valid && s.digest_matches && s.byte_range_valid)
            .map(|s| s.field_id)
            .collect())
    };
    let removed = removal_records(next)
        .iter()
        .filter_map(|record| record.as_reference().ok())
        .filter(|id| matches!(next.objects.get(id), Some(Object::Null)))
        .collect::<HashSet<_>>();
    let mut cleared: HashSet<ObjectId> = signature_widgets(next)
        .into_iter()
        .filter(|(_, field, _)| !field.has(b"V"))
        .map(|(field_id, _, _)| field_id)
        .collect();
    cleared.extend(
        signature_widgets(prev)
            .into_iter()
            .filter_map(|(field_id, field, _)| {
                let id = field.get(b"V").ok()?.as_reference().ok()?;
                removed.contains(&id).then_some(field_id)
            }),
    );
    let before = ok(original)?;
    let after = ok(output)?;
    ensure!(
        before.difference(&cleared).all(|f| after.contains(f)),
        "The update would invalidate an existing signature"
    );
    Ok(())
}

// Referenced null objects survive ordinary document edits that prune unused objects.
// This lets a later save distinguish deliberate removals from dropped signatures.
fn removal_records(doc: &Document) -> &[Object] {
    doc.catalog()
        .and_then(|catalog| catalog.get(REMOVED_SIGNATURES.as_bytes()))
        .and_then(|records| doc.dereference(records))
        .and_then(|(_, records)| records.as_array())
        .map_or(&[], Vec::as_slice)
}

/// A signature form field and where its widget sits on the page.
#[derive(Clone, Debug, PartialEq)]
pub struct SignatureField {
    pub id: ObjectId,
    pub name: String,
    /// The reusable field's unsigned prompt, separate from the signer's name.
    pub caption: String,
    /// Zero-based page index of the widget, when it has one.
    pub page: Option<usize>,
    /// Displayed page coordinates (left, top, right, bottom); `None` when invisible.
    pub rect: Option<[f32; 4]>,
    pub signed: bool,
}

/// The field's own name, decoded as the signature verifier reports it.
fn field_name(dict: &Dictionary) -> String {
    dict.get(b"T")
        .ok()
        .and_then(|t| lopdf::decode_text_string(t).ok())
        .unwrap_or_default()
}
/// Signature fields with their widgets: `(field id, field, widget ids)`.
fn signature_widgets(doc: &Document) -> Vec<(ObjectId, Dictionary, Vec<ObjectId>)> {
    let Ok(fields) = doc
        .catalog()
        .and_then(|c| c.get(b"AcroForm"))
        .and_then(|a| doc.dereference(a))
        .and_then(|(_, a)| a.as_dict())
        .and_then(|a| a.get(b"Fields"))
        .and_then(|f| doc.dereference(f))
        .and_then(|(_, f)| f.as_array())
        .cloned()
    else {
        return vec![];
    };
    let mut out = vec![];
    let mut stack: Vec<_> = fields
        .iter()
        .filter_map(|entry| entry.as_reference().ok())
        .map(|id| (id, false))
        .collect();
    let mut seen = HashSet::new();
    while let Some((id, inherited_sig)) = stack.pop() {
        if !seen.insert(id) || seen.len() > 10_000 {
            continue;
        }
        let Ok(dict) = doc.get_dictionary(id) else {
            continue;
        };
        let kids: Vec<ObjectId> = dict
            .get_deref(b"Kids", doc)
            .and_then(Object::as_array)
            .map(|k| k.iter().filter_map(|o| o.as_reference().ok()).collect())
            .unwrap_or_default();
        let is_sig = dict
            .get(b"FT")
            .and_then(Object::as_name)
            .map_or(inherited_sig, |ft| ft == b"Sig");
        let (fields, kids): (Vec<_>, Vec<_>) = kids.into_iter().partition(|&kid| {
            !is_sig
                || doc
                    .get_dictionary(kid)
                    .is_ok_and(|d| d.has(b"T") || d.has(b"FT") || d.has(b"V"))
        });
        let terminal = fields.is_empty();
        stack.extend(fields.into_iter().map(|kid| (kid, is_sig)));
        if is_sig && (terminal || dict.has(b"V")) {
            // Widgets are the field itself (merged) or kids without their own /T.
            let widgets = if kids.is_empty() { vec![id] } else { kids };
            out.push((id, dict.clone(), widgets));
        }
    }
    out
}

/// Signature fields in the document, signed or not, with their page positions.
pub fn signature_fields(bytes: &[u8]) -> Result<Vec<SignatureField>> {
    let doc = Document::load_mem(bytes)?;
    let geometry = crate::annotations::page_geometry(bytes)?;
    let pages: Vec<ObjectId> = doc.get_pages().into_values().collect();
    Ok(signature_widgets(&doc)
        .into_iter()
        .map(|(id, field, widgets)| {
            let widget = widgets
                .first()
                .and_then(|w| doc.get_dictionary(*w).ok())
                .unwrap_or(&field);
            let page = widget
                .get(b"P")
                .and_then(Object::as_reference)
                .ok()
                .and_then(|p| pages.iter().position(|id| *id == p))
                .or_else(|| {
                    // Widgets without /P: find the page whose /Annots lists them.
                    let widget_id = widgets.first()?;
                    pages.iter().position(|page| {
                        doc.get_dictionary(*page)
                            .ok()
                            .and_then(|d| d.get(b"Annots").ok())
                            .and_then(|a| doc.dereference(a).ok())
                            .and_then(|(_, a)| a.as_array().ok())
                            .is_some_and(|a| {
                                a.iter().any(|o| o.as_reference().ok() == Some(*widget_id))
                            })
                    })
                });
            let rect = widget
                .get(b"Rect")
                .and_then(Object::as_array)
                .ok()
                .map(|r| {
                    r.iter()
                        .filter_map(|v| v.as_float().ok())
                        .collect::<Vec<_>>()
                })
                .filter(|r| r.len() == 4 && (r[2] - r[0]).abs() > 0.5 && (r[3] - r[1]).abs() > 0.5)
                .zip(page.and_then(|p| geometry.get(p)))
                .map(|(r, (_, transform))| {
                    crate::content::displayed_rect([r[0], r[1], r[2], r[3]], *transform)
                });
            SignatureField {
                id,
                name: field_name(&field),
                caption: crate::form_design::widget_caption(&doc, widget),
                page,
                rect,
                signed: field.get(b"V").is_ok(),
            }
        })
        .collect())
}

fn signature_dictionary<'a>(
    doc: &'a Document,
    name: &str,
) -> Result<(ObjectId, Option<ObjectId>, &'a Dictionary)> {
    let mut matches = signature_widgets(doc)
        .into_iter()
        .filter(|(_, f, _)| field_name(f) == name);
    let (field_id, _, _) = matches
        .next()
        .with_context(|| format!("Signature field “{name}” not found"))?;
    ensure!(
        matches.next().is_none(),
        "Several signature fields share that name"
    );
    let value = doc
        .get_dictionary(field_id)?
        .get(b"V")
        .context("That field is not signed")?;
    let (sig_id, signature) = doc.dereference(value)?;
    Ok((field_id, sig_id, signature.as_dict()?))
}

/// The document exactly as it was when `field` was signed.
pub fn signed_revision(bytes: &[u8], field: &str) -> Result<Vec<u8>> {
    let doc = Document::load_mem(bytes)?;
    let (_, _, sig) = signature_dictionary(&doc, field)?;
    let range: Vec<i64> = sig
        .get(b"ByteRange")?
        .as_array()?
        .iter()
        .map(|v| v.as_i64())
        .collect::<std::result::Result<_, _>>()?;
    ensure!(range.len() == 4, "Malformed signature byte range");
    let end = usize::try_from(range[2])
        .ok()
        .and_then(|offset| offset.checked_add(usize::try_from(range[3]).ok()?))
        .context("Malformed signature byte range")?;
    ensure!(end <= bytes.len(), "The signed revision is incomplete");
    Ok(bytes[..end].to_vec())
}

/// A signature placed by Ashina owns its widget. Earlier versions can be
/// recognized by their generated name and by allocating the widget after the
/// signature object. Signing an existing form uses its earlier widget ID.
fn placed_widget(field: &Dictionary, field_id: ObjectId, sig_id: ObjectId) -> bool {
    if field.has(b"Parent") || field.has(b"Kids") {
        return false;
    }
    field
        .get(b"AshinaPlacedSignature")
        .and_then(Object::as_bool)
        .is_ok_and(|placed| placed)
        || (field_id.0 > sig_id.0
            && field_name(field)
                .strip_prefix("MyPDF_")
                .is_some_and(|suffix| {
                    suffix.len() == 8 && suffix.bytes().all(|b| b.is_ascii_hexdigit())
                }))
}

/// Remove a placed signature and its box, or clear a reusable form field.
/// Earlier revisions and the validity of other signatures are preserved.
pub fn remove_signature(bytes: &[u8], field: &str) -> Result<Vec<u8>> {
    let doc = Document::load_mem(bytes)?;
    ensure!(!doc.is_encrypted(), "Encrypted PDFs cannot be edited");
    ensure!(
        !crate::forms::xfa::present(&doc),
        crate::forms::xfa::READ_ONLY
    );
    let (field_id, sig_id, _) = signature_dictionary(&doc, field)?;
    let sig_id = sig_id.context("Removing an inline signature is not supported")?;
    let widgets = signature_widgets(&doc)
        .into_iter()
        .find(|(id, _, _)| *id == field_id)
        .map(|(_, _, w)| w)
        .unwrap_or_default();
    let mut next = doc.clone();
    if placed_widget(doc.get_dictionary(field_id)?, field_id, sig_id) {
        crate::form_design::detach_field(&mut next, field_id, &widgets)?;
        next.set_object(field_id, Object::Null);
    } else {
        let field_dict = next.get_dictionary_mut(field_id)?;
        field_dict.remove(b"V");
        field_dict.remove(b"Lock");
        // Restore a reusable request's prompt. Fields without one keep their
        // previous clearing behavior, including invisible and legacy fields.
        for widget in widgets {
            if let Some(appearance) =
                crate::form_design::signature_prompt(&mut next, field_id, widget)
            {
                next.get_dictionary_mut(widget)?
                    .set("AP", dictionary! { "N" => appearance });
                continue;
            }
            let size = next
                .get_dictionary(widget)?
                .get(b"Rect")
                .and_then(Object::as_array)
                .ok()
                .map(|r| {
                    r.iter()
                        .filter_map(|v| v.as_float().ok())
                        .collect::<Vec<_>>()
                })
                .filter(|r| r.len() == 4)
                .map(|r| ((r[2] - r[0]).abs(), (r[3] - r[1]).abs()))
                .unwrap_or((0., 0.));
            let appearance = next.add_object(Stream::new(
                dictionary! {
                    "Type" => "XObject",
                    "Subtype" => "Form",
                    "BBox" => vec![0.into(), 0.into(), size.0.into(), size.1.into()],
                },
                vec![],
            ));
            next.get_dictionary_mut(widget)?
                .set("AP", dictionary! { "N" => appearance });
        }
    }
    // A certification that pointed at this signature no longer applies.
    let certifies = doc
        .catalog()?
        .get(b"Perms")
        .and_then(|p| doc.dereference(p))
        .and_then(|(_, p)| p.as_dict())
        .and_then(|p| p.get(b"DocMDP"))
        .and_then(Object::as_reference)
        .is_ok_and(|r| r == sig_id);
    let mut removed = removal_records(&next).to_vec();
    removed.push(Object::Reference(sig_id));
    let catalog = next.catalog_mut()?;
    if certifies {
        catalog.remove(b"Perms");
    }
    catalog.set(REMOVED_SIGNATURES, removed);
    next.set_object(sig_id, Object::Null);
    ensure!(
        signature_widgets(&next)
            .iter()
            .all(|(_, f, _)| !f.has(b"V") || field_name(f) != field),
        "The signature is still present"
    );
    append_changes(bytes, &doc, &next)
}
