//! AcroForm dictionary management.
//!
//! Handles creating or updating the document's `/AcroForm` dictionary,
//! including `/SigFlags` and the `/Fields` array. Also handles adding
//! signature field references to the AcroForm and page annotations.

use lopdf::{Dictionary, Document, Object, ObjectId};

use crate::error::CoreError;

/// SigFlags bits for the AcroForm dictionary.
///
/// Bit 1 (value 1): SignaturesExist — the document contains signatures.
/// Bit 2 (value 2): AppendOnly — the document was signed with append-only mode.
const SIG_FLAGS: i64 = 3; // bits 1 + 2

/// Ensures the document has an AcroForm dictionary with the correct SigFlags,
/// adds the signature field to the Fields array, and adds the annotation
/// reference to the target page's /Annots array.
///
/// This function modifies the document's catalog in-place.
///
/// # Arguments
///
/// * `doc` — the parsed PDF document (lopdf)
/// * `sig_field_id` — the object ID of the signature field (combined field+widget)
/// * `page_index` — the 0-indexed page number to place the annotation on
pub fn ensure_acroform(
    doc: &mut Document,
    sig_field_id: ObjectId,
    page_index: u32,
) -> Result<(), CoreError> {
    // 1. Get the root catalog object ID
    let catalog_id = doc
        .trailer
        .get(b"Root")
        .and_then(Object::as_reference)
        .map_err(|_| CoreError::InvalidStructure("trailer missing /Root reference".into()))?;

    // 2. Add signature field reference to AcroForm/Fields
    add_field_to_acroform(doc, catalog_id, sig_field_id)?;

    // 3. Add annotation reference to page /Annots
    add_annot_to_page(doc, sig_field_id, page_index)?;

    // MyPDF interoperability patch: the widget names its page (/P), as
    // Acrobat-created signature widgets do.
    if let Some(page_id) = doc.get_pages().get(&(page_index + 1)).copied() {
        if let Ok(field) = doc
            .get_object_mut(sig_field_id)
            .and_then(Object::as_dict_mut)
        {
            field.set("P", Object::Reference(page_id));
        }
    }

    Ok(())
}

/// MyPDF patch: mark the form as holding signatures, for a signature placed
/// in a field the form already has.
pub fn set_sig_flags(doc: &mut Document) -> Result<(), CoreError> {
    let catalog_id = doc
        .trailer
        .get(b"Root")
        .and_then(Object::as_reference)
        .map_err(|_| CoreError::InvalidStructure("trailer missing /Root reference".into()))?;
    let form = doc
        .get_object(catalog_id)
        .and_then(Object::as_dict)
        .and_then(|c| c.get(b"AcroForm"))
        .cloned()
        .map_err(|_| CoreError::AcroForm("the document has no form".into()))?;
    match form {
        Object::Reference(id) => {
            let form = doc
                .get_object_mut(id)
                .and_then(Object::as_dict_mut)
                .map_err(|e| CoreError::AcroForm(format!("AcroForm is not a dictionary: {e}")))?;
            form.set("SigFlags", Object::Integer(SIG_FLAGS));
        }
        Object::Dictionary(mut form) => {
            form.set("SigFlags", Object::Integer(SIG_FLAGS));
            let id = doc.add_object(Object::Dictionary(form));
            doc.get_object_mut(catalog_id)
                .and_then(Object::as_dict_mut)
                .map_err(|e| CoreError::AcroForm(format!("catalog is not a dictionary: {e}")))?
                .set("AcroForm", Object::Reference(id));
        }
        _ => return Err(CoreError::AcroForm("AcroForm is not a dictionary".into())),
    }
    Ok(())
}

/// Adds the signature field to the AcroForm's /Fields array and sets SigFlags.
///
/// If the catalog doesn't have an /AcroForm yet, creates one as a new indirect
/// object and adds it to the catalog.
fn add_field_to_acroform(
    doc: &mut Document,
    catalog_id: ObjectId,
    sig_field_id: ObjectId,
) -> Result<(), CoreError> {
    let catalog = doc
        .get_dictionary(catalog_id)
        .map_err(|e| CoreError::AcroForm(format!("failed to get catalog: {e}")))?;
    if !catalog.has(b"AcroForm") {
        let mut form = Dictionary::new();
        form.set(
            "Fields",
            Object::Array(vec![Object::Reference(sig_field_id)]),
        );
        form.set("SigFlags", Object::Integer(SIG_FLAGS));
        let id = doc.add_object(form);
        doc.get_dictionary_mut(catalog_id)
            .map_err(|e| CoreError::AcroForm(format!("failed to get catalog: {e}")))?
            .set("AcroForm", id);
        return Ok(());
    }

    // set_sig_flags promotes an inline form to an indirect dictionary.
    set_sig_flags(doc)?;
    let form_id = doc
        .get_dictionary(catalog_id)
        .and_then(|catalog| catalog.get(b"AcroForm"))
        .and_then(Object::as_reference)
        .map_err(|e| CoreError::AcroForm(format!("failed to get form: {e}")))?;
    append_reference(doc, form_id, b"Fields", sig_field_id)
}

/// The incremental writer emits the page and form. Copy indirect lists into
/// those parents to preserve both their entries and any other users of the
/// original arrays. A malformed list must never be silently overwritten.
fn append_reference(
    doc: &mut Document,
    owner: ObjectId,
    key: &[u8],
    id: ObjectId,
) -> Result<(), CoreError> {
    let dict = doc
        .get_dictionary_mut(owner)
        .map_err(|e| CoreError::AcroForm(format!("invalid object {owner:?}: {e}")))?;
    let invalid_list =
        || CoreError::AcroForm(format!("invalid /{} array", String::from_utf8_lossy(key)));
    let array_id = match dict.get_mut(key) {
        Err(_) | Ok(Object::Null) => {
            dict.set(key, Object::Array(vec![Object::Reference(id)]));
            return Ok(());
        }
        Ok(Object::Array(list)) => {
            list.push(Object::Reference(id));
            return Ok(());
        }
        Ok(Object::Reference(array_id)) => *array_id,
        _ => return Err(invalid_list()),
    };
    let mut list = doc
        .get_object(array_id)
        .and_then(Object::as_array)
        .map_err(|_| invalid_list())?
        .clone();
    list.push(Object::Reference(id));
    doc.get_dictionary_mut(owner)
        .map_err(|e| CoreError::AcroForm(format!("invalid object {owner:?}: {e}")))?
        .set(key, Object::Array(list));
    Ok(())
}

/// Adds the signature annotation reference to the target page's /Annots array.
fn add_annot_to_page(
    doc: &mut Document,
    annot_id: ObjectId,
    page_index: u32,
) -> Result<(), CoreError> {
    // Get the page object ID (pages are 1-indexed in lopdf's get_pages())
    let pages = doc.get_pages();
    let page_num = page_index + 1; // convert 0-indexed to 1-indexed
    let page_id = pages.get(&page_num).copied().ok_or_else(|| {
        CoreError::AcroForm(format!(
            "page {page_index} (1-indexed: {page_num}) not found"
        ))
    })?;

    append_reference(doc, page_id, b"Annots", annot_id)
}
