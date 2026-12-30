//! A rendering cannot attest to the absence of invisible PDF objects.
//! Audit the saved graph as well, after *all* marked pages have changed.
use super::*;
use sha2::{Digest, Sha256};

#[derive(Default)]
pub(super) struct Audit {
    pub objects: HashSet<ObjectId>,
    pub contents: HashSet<ObjectId>,
    pub pages: HashSet<ObjectId>,
    pub removed: HashSet<ObjectId>,
    pub expected: HashMap<ObjectId, [u8; 32]>,
}

impl Audit {
    pub fn start_page(&mut self, doc: &mut Document, id: ObjectId) -> Result<()> {
        self.pages.insert(id);
        self.contents.extend(doc.get_page_contents(id));
        let page = doc.get_dictionary_mut(id)?;
        for key in [b"Thumb".as_slice(), b"PieceInfo"] {
            page.remove(key);
        }
        Ok(())
    }

    pub fn finish(self, bytes: &[u8], report: &mut Report) -> Result<Vec<u8>> {
        let mut doc = crate::content::editable(bytes)?;
        clear_structure(&mut doc, &self.pages)?;
        let used = resources::retire(&mut doc, &self.objects)?;
        let result = crate::content::serialize(&mut doc)?;
        drop(doc);
        let saved = Document::load_mem(&result)?;
        // Only an actual drawing or another page's live content stream
        // justifies keeping a source. Unknown references fail closed.
        let live: HashSet<_> = saved
            .get_pages()
            .into_values()
            .flat_map(|id| saved.get_page_contents(id))
            .collect();
        for (originals, active) in [(&self.objects, &used), (&self.contents, &live)] {
            for id in originals {
                if saved.objects.contains_key(id) {
                    ensure!(
                        active.contains(id),
                        "A hidden reference still contains original page data. Flatten the entire document before sharing."
                    );
                    report.shared_content = true;
                }
            }
        }
        ensure!(
            self.removed
                .iter()
                .all(|id| !saved.objects.contains_key(id)),
            "A removed annotation or field is still referenced. The document is unchanged."
        );
        for (page, expected) in self.expected {
            let content =
                saved.get_page_content_with_limit(page, crate::viewer::MAX_FILE_BYTES as usize)?;
            ensure!(
                Sha256::digest(&content)[..] == expected,
                "The rewritten page content could not be verified. The document is unchanged."
            );
        }
        Ok(result)
    }
}

fn clear_text(dict: &mut Dictionary) {
    for key in [b"ActualText".as_slice(), b"Alt", b"E"] {
        dict.remove(key);
    }
}

/// Remove logical copies only from spans that contained a removed run.
/// MCIDs and unrelated accessibility spans stay in place.
pub(super) fn clear_spans(
    ops: &mut [Operation],
    affected: &HashSet<usize>,
) -> Result<HashSet<Vec<u8>>> {
    let mut names = HashSet::new();
    let mut stack = Vec::new();
    let mut clear = HashSet::new();
    for (i, op) in ops.iter().enumerate() {
        match op.operator.as_str() {
            "BDC" | "BMC" => stack.push(i),
            "EMC" => {
                stack.pop();
            }
            _ if affected.contains(&i) => clear.extend(stack.iter().copied()),
            _ => {}
        }
    }
    for index in clear {
        let op = &mut ops[index];
        if op.operator != "BDC" {
            continue;
        }
        match op.operands.get_mut(1) {
            Some(Object::Dictionary(props)) => clear_text(props),
            Some(Object::Name(name)) => {
                names.insert(name.clone());
            }
            _ => bail!("A marked text description cannot be cleared safely. Use Flatten pages."),
        }
    }
    Ok(names)
}

/// A named BDC property can reside on a /Pages ancestor or be shared
/// through an indirect resource. Clear the actual storage location. Merely
/// placing a new dictionary on the page leaves the logical copy in the file.
pub(super) fn clear_properties(
    doc: &mut Document,
    page: ObjectId,
    names: Option<&HashSet<Vec<u8>>>,
) -> Result<()> {
    if names.is_some_and(HashSet::is_empty) {
        return Ok(());
    }
    let mut owner = page;
    for _ in 0..128 {
        let dict = doc.get_dictionary(owner)?;
        if dict.has(b"Resources") {
            break;
        }
        let Ok(parent) = dict.get(b"Parent") else {
            return Ok(());
        };
        owner = parent.as_reference()?;
    }
    let mut keys = vec![];
    let mut d = doc.get_dictionary(owner)?;
    for key in [b"Resources".as_slice(), b"Properties"] {
        let Ok(object) = d.get(key) else {
            return Ok(());
        };
        let (id, value) = doc.dereference(object)?;
        if let Some(id) = id {
            owner = id;
            keys.clear();
        } else {
            keys.push(key);
        }
        d = value.as_dict()?;
    }
    let mut indirect = vec![];
    let mut direct = vec![];
    for (key, prop) in d.iter() {
        if names.is_some_and(|names| !names.contains(key)) {
            continue;
        }
        if let Some(id) = doc.dereference(prop)?.0 {
            indirect.push(id);
        } else {
            direct.push(key.clone());
        }
    }
    for id in indirect {
        clear_text(doc.get_dictionary_mut(id)?);
    }
    let mut d = doc.get_dictionary_mut(owner)?;
    for key in keys {
        d = d.get_mut(key)?.as_dict_mut()?;
    }
    for name in direct {
        clear_text(d.get_mut(&name)?.as_dict_mut()?);
    }
    Ok(())
}

/// Elements with an explicit /Pg on an unmarked page retain their alternate
/// text. An unscoped span can describe children on more than one page.
fn clear_structure(doc: &mut Document, pages: &HashSet<ObjectId>) -> Result<()> {
    fn visit(object: &mut Object, pages: &HashSet<ObjectId>, in_tree: bool) {
        match object {
            Object::Array(a) => {
                for item in a {
                    visit(item, pages, in_tree)
                }
            }
            Object::Dictionary(d) => {
                let structure = in_tree
                    || d.has_type(b"StructTreeRoot")
                    || d.get(b"Type")
                        .and_then(Object::as_name)
                        .is_ok_and(|n| n == b"StructElem")
                    || (d.has(b"S") && d.has(b"P") && (d.has(b"K") || d.has(b"Pg")));
                if structure
                    && !d
                        .get(b"Pg")
                        .and_then(Object::as_reference)
                        .is_ok_and(|page| !pages.contains(&page))
                {
                    clear_text(d);
                }
                for (key, value) in d.iter_mut() {
                    visit(value, pages, structure && key == b"K");
                }
            }
            _ => {}
        }
    }
    if !doc.catalog()?.has(b"StructTreeRoot") {
        return Ok(());
    }
    for obj in doc.objects.values_mut() {
        visit(obj, pages, false);
    }
    Ok(())
}
