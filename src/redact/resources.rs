//! A resource name is a strong reference even if no "Do" ever uses it.
//! Only retire the specific sources replaced by this operation. Never erase
//! an image that a different drawing actually uses.
use super::*;
use crate::content;

pub(crate) fn source(doc: &Document, page: ObjectId, op: &Operation) -> Result<ObjectId> {
    let resources = content::resources(doc, page)?;
    let objects = resources.get_deref(b"XObject", doc)?.as_dict()?;
    let name = op
        .operands
        .first()
        .context("Missing image name")?
        .as_name()?;
    doc.dereference(objects.get(name)?)?
        .0
        .context("Missing image object")
}

/// All potentially retired XObjects of a flattened page, including nested
/// form resources. A shared dictionary may list more than the page draws.
pub(super) fn collect(
    doc: &Document,
    page: ObjectId,
    retired: &mut HashSet<ObjectId>,
) -> Result<()> {
    let resources = content::resources(doc, page)?;
    let mut stack = vec![&resources];
    while let Some(dict) = stack.pop() {
        let Ok(objects) = dict.get(b"XObject") else {
            continue;
        };
        for (_, obj) in doc.dereference(objects)?.1.as_dict()?.iter() {
            let (Some(id), value) = doc.dereference(obj)? else {
                continue;
            };
            if retired.insert(id)
                && let Ok(stream) = value.as_stream()
                && let Ok(resources) = stream.dict.get(b"Resources")
            {
                stack.push(doc.dereference(resources)?.1.as_dict()?);
            }
        }
    }
    Ok(())
}

/// Old PDFs let Form XObjects and Type 3 glyphs borrow their page's
/// resources. Removing a name just by inspecting top-level Do's is unsafe
/// in that case.
fn may_borrow(
    doc: &Document,
    res: &Dictionary,
    objects: &Dictionary,
    used: &HashSet<&[u8]>,
) -> Result<bool> {
    for name in used {
        let stream = objects.get_deref(name, doc)?.as_stream()?;
        if stream.dict.get(b"Subtype")?.as_name()? == b"Form" && !stream.dict.has(b"Resources") {
            return Ok(true);
        }
    }
    if let Ok(fonts) = res.get(b"Font") {
        for (_, value) in doc.dereference(fonts)?.1.as_dict()?.iter() {
            let font = doc.dereference(value)?.1.as_dict()?;
            if font.get(b"Subtype")?.as_name()? == b"Type3" && !font.has(b"Resources") {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Materialize only affected dictionaries. An unused inherited dictionary
/// must also go: a page-local override does not unlink it from /Pages.
pub(crate) fn retire(doc: &mut Document, targets: &HashSet<ObjectId>) -> Result<HashSet<ObjectId>> {
    let mut in_use = HashSet::new();
    if targets.is_empty() {
        return Ok(in_use);
    }
    let mut ancestors = HashSet::new();
    for page in doc.get_pages().into_values() {
        let mut node = page;
        while let Ok(parent) = doc
            .get_dictionary(node)?
            .get(b"Parent")
            .and_then(Object::as_reference)
        {
            if !ancestors.insert(parent) {
                break;
            }
            node = parent;
        }
        let mut res = content::resources(doc, page)?;
        let Ok(xo) = res.get(b"XObject") else {
            continue;
        };
        let objects = doc.dereference(xo)?.1.as_dict()?;
        let mut candidates = Vec::new();
        for (name, object) in objects.iter() {
            if let Some(id) = doc.dereference(object)?.0
                && targets.contains(&id)
            {
                candidates.push((name, id));
            }
        }
        if candidates.is_empty() {
            continue;
        }
        let content = content::for_rewrite(doc, page)?;
        let used: HashSet<&[u8]> = content
            .operations
            .iter()
            .filter(|op| op.operator == "Do")
            .map(|op| {
                Ok(op
                    .operands
                    .first()
                    .context("Missing XObject name")?
                    .as_name()?)
            })
            .collect::<Result<_>>()?;
        let mut cleanup = Vec::new();
        for (name, id) in candidates {
            if used.contains(name.as_slice()) {
                in_use.insert(id);
            } else {
                cleanup.push(name.clone());
            }
        }
        if !cleanup.is_empty() {
            ensure!(
                !may_borrow(doc, &res, objects, &used)?,
                "An older form or font may depend on this image. Ashina cannot safely remove it."
            );
            let mut objects = objects.clone();
            for name in cleanup {
                objects.remove(&name);
            }
            res.set("XObject", objects);
            doc.get_dictionary_mut(page)?.set("Resources", res);
        } else if !doc.get_dictionary(page)?.has(b"Resources") {
            doc.get_dictionary_mut(page)?.set("Resources", res);
        }
    }
    for id in ancestors {
        let node = doc.get_dictionary(id)?;
        if let Ok(res) = node.get_deref(b"Resources", doc)
            && let Ok(xo) = res.as_dict()?.get_deref(b"XObject", doc)
            && xo.as_dict()?.iter().any(|(_, item)| {
                doc.dereference(item)
                    .ok()
                    .and_then(|(id, _)| id)
                    .is_some_and(|id| targets.contains(&id))
            })
        {
            doc.get_dictionary_mut(id)?.remove(b"Resources");
        }
    }
    Ok(in_use)
}
