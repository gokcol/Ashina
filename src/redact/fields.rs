//! Removing a visible widget from /Annots is insufficient. Its field,
//! popup, structure entries or replies can still keep it reachable.
use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn remove(
    doc: &mut Document,
    id: ObjectId,
    page: usize,
    bytes: &[u8],
    areas: &[Rect],
    hits: &mut [bool],
    report: &mut Report,
    audit: &mut Audit,
) -> Result<usize> {
    let Ok(annots) = doc.get_dictionary(id)?.get(b"Annots") else {
        return Ok(0);
    };
    let annots = doc.dereference(annots)?.1;
    if annots == &Object::Null {
        return Ok(0);
    }
    let (_, transform) = *crate::annotations::page_geometry(bytes)?
        .get(page)
        .context("Page geometry missing")?;
    let mut kept = vec![];
    let mut removed = HashSet::new();
    let mut inline = vec![];
    let mut count = 0;
    let mut direct_parents = HashSet::new();
    for item in annots.as_array()? {
        let (oid, object) = doc.dereference(item)?;
        if object == &Object::Null {
            continue;
        }
        let dict = object.as_dict()?;
        let rect = dict.get_deref(b"Rect", doc)?.as_array()?;
        ensure!(
            rect.len() == 4,
            "Cannot verify the position of a PDF annotation"
        );
        let mut coords = [0.; 4];
        for (v, number) in coords.iter_mut().zip(rect) {
            *v = doc.dereference(number)?.1.as_float()?;
            ensure!(v.is_finite(), "Invalid annotation rectangle");
        }
        let [x, y, r, b] = crate::content::displayed_rect(coords, transform).map(f64::from);
        let rect = Rect::new(x, y, r, b).abs();
        let mut overlaps = false;
        for (i, area) in areas.iter().enumerate() {
            if area.overlaps(rect) {
                overlaps = true;
                if let Some(hit) = hits.get_mut(i) {
                    *hit = true;
                }
            }
        }
        if overlaps {
            count += 1;
            if let Some(oid) = oid {
                removed.insert(oid);
            } else {
                inline.push(object.clone());
            }
            if let Ok(popup) = dict.get(b"Popup").and_then(Object::as_reference) {
                removed.insert(popup);
            }
            if dict
                .get(b"Subtype")
                .and_then(Object::as_name)
                .is_ok_and(|kind| kind == b"Widget")
                && let Ok(parent) = dict.get(b"Parent")
            {
                direct_parents.insert(parent.as_reference()?);
            }
        } else {
            kept.push(item.clone());
        }
    }
    if count == 0 {
        return Ok(0);
    }
    doc.get_dictionary_mut(id)?.set("Annots", kept);
    // Walk from each removed child towards the root. A parent containing
    // no other widgets must itself go, including V, DV, RV, AP and actions.
    let mut parents = Vec::new();
    for (&oid, obj) in &doc.objects {
        let Ok(d) = obj.as_dict() else { continue };
        if d.get(b"Subtype")
            .and_then(Object::as_name)
            .is_ok_and(|s| s == b"Popup")
            && d.get(b"Parent")
                .and_then(Object::as_reference)
                .is_ok_and(|p| removed.contains(&p))
        {
            removed.insert(oid);
        }
        if let Ok(kids) = d.get_deref(b"Kids", doc).and_then(Object::as_array) {
            parents.push((oid, kids));
        }
    }
    let gone = |v: &Object, removed: &HashSet<ObjectId>| {
        v.as_reference().is_ok_and(|r| removed.contains(&r)) || inline.contains(v)
    };
    for depth in 0..=64 {
        let before = removed.len();
        for &(id, kids) in &parents {
            if !kids.is_empty() && kids.iter().all(|v| gone(v, &removed)) {
                removed.insert(id);
            }
        }
        if before == removed.len() {
            break;
        }
        ensure!(
            depth < 64,
            "The form hierarchy is too deep to redact safely"
        );
    }
    for parent in direct_parents {
        ensure!(
            removed.contains(&parent)
                || parents
                    .iter()
                    .any(|(id, kids)| *id == parent && kids.iter().any(|v| gone(v, &removed))),
            "A signature or form field has an incomplete widget list. Its value cannot be removed safely."
        );
    }
    for (id, kids) in parents {
        if !removed.contains(&id) && kids.iter().any(|v| gone(v, &removed)) {
            report.shared_content = true;
        }
    }
    let mut lists = HashSet::new();
    for (_, object) in doc.trailer.iter_mut() {
        unlink(object, &removed, &inline, &mut lists);
    }
    for object in doc.objects.values_mut() {
        unlink(object, &removed, &inline, &mut lists);
    }
    for id in lists {
        if let Ok(items) = doc.get_object_mut(id).and_then(Object::as_array_mut) {
            items.retain(|item| item != &Object::Null);
        }
    }
    audit.removed.extend(removed);
    Ok(count)
}

/// Visit direct values of every indirect object exactly once. Remove entries
/// from field/annotation lists (including indirect arrays). Null references
/// in positional arrays and dictionaries instead of shifting their indices.
fn unlink(
    value: &mut Object,
    removed: &HashSet<ObjectId>,
    inline: &[Object],
    lists: &mut HashSet<ObjectId>,
) {
    if matches!(value, Object::Dictionary(_)) && inline.contains(value) {
        *value = Object::Null;
        return;
    }
    match value {
        Object::Reference(id) if removed.contains(id) => *value = Object::Null,
        Object::Dictionary(d) => {
            for key in [b"IRT".as_slice(), b"Parent", b"Popup"] {
                if d.get(key)
                    .and_then(Object::as_reference)
                    .is_ok_and(|id| removed.contains(&id))
                {
                    d.remove(key);
                    if key == b"IRT" {
                        d.remove(b"RT");
                    }
                }
            }
            for (key, item) in d.iter_mut() {
                unlink(item, removed, inline, lists);
                if matches!(key.as_slice(), b"Annots" | b"Fields" | b"Kids" | b"CO") {
                    match item {
                        Object::Reference(id) => {
                            lists.insert(*id);
                        }
                        Object::Array(items) => items.retain(|v| v != &Object::Null),
                        _ => {}
                    }
                }
            }
        }
        Object::Stream(stream) => {
            for (_, item) in stream.dict.iter_mut() {
                unlink(item, removed, inline, lists)
            }
        }
        Object::Array(entries) => {
            for item in entries {
                unlink(item, removed, inline, lists)
            }
        }
        _ => {}
    }
}
