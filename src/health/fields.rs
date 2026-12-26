//! Inspect inherited values only. Keep references into the original PDF and
//! reuse the bounded widget index. No page geometry, scripts or appearance data.
use super::*;
use anyhow::{Result, ensure};

const MAX_OBJECTS: usize = 4_096;
const PARTIAL: &str = "Some form fields could not be checked.";

#[derive(Clone, Copy, Default)]
struct Values<'a> {
    kind: Option<&'a [u8]>,
    value: Option<&'a Object>,
    flags: i64,
    max: Option<usize>,
}

impl<'a> Values<'a> {
    fn update(&mut self, doc: &'a Document, d: &'a Dictionary) -> Result<()> {
        let get = |key: &[u8]| {
            d.get(key)
                .ok()
                .map(|o| doc.dereference(o).map(|(_, v)| v))
                .transpose()
        };
        if let Some(o) = get(b"FT")? {
            self.kind = Some(o.as_name()?);
        }
        if let Some(o) = get(b"Ff")? {
            self.flags = o.as_i64()?;
        }
        if let Some(o) = get(b"V")? {
            self.value = (!matches!(o, Object::Null)).then_some(o);
        }
        if let Some(o) = get(b"MaxLen")? {
            self.max = Some(usize::try_from(o.as_i64()?)?);
        }
        Ok(())
    }
}

fn text(o: &Object) -> Result<String> {
    let bytes = o.as_str()?;
    ensure!(bytes.len() <= 65_536, "Large field string");
    Ok(lopdf::decode_text_string(o)?)
}

fn array<'a>(doc: &'a Document, object: &'a Object) -> Result<&'a [Object]> {
    Ok(doc.dereference(object)?.1.as_array()?)
}

impl Report {
    pub(super) fn fields(
        &mut self,
        doc: &Document,
        index: &PageIndex,
        progress: &impl Fn(usize) -> bool,
    ) -> Option<()> {
        let Ok(form) = doc.catalog().and_then(|c| c.get(b"AcroForm")) else {
            return Some(());
        };
        let roots = doc
            .dereference(form)
            .and_then(|(_, form)| form.as_dict())
            .ok()
            .filter(|f| !f.has(b"XFA"))
            .and_then(|f| array(doc, f.get(b"Fields").ok()?).ok());
        let Some(roots) = roots.filter(|a| a.len() <= MAX_OBJECTS) else {
            self.incomplete.insert(PARTIAL);
            return Some(());
        };
        let mut remaining = MAX_OBJECTS - roots.len();
        let mut pending: Vec<_> = roots
            .iter()
            .rev()
            .map(|o| (o, String::new(), Values::default()))
            .collect();
        let mut seen = HashSet::new();
        while let Some((value, prefix, mut attrs)) = pending.pop() {
            if !progress(0) {
                return None;
            }
            // Bound all scheduled objects, including unnamed widget children,
            // before following any references or allocating child entries.
            let inspect = || -> Result<()> {
                let id = value.as_reference()?;
                ensure!(seen.insert(id), "Cyclic or repeated field");
                let d = doc.get_dictionary(id)?;
                let local = d.get(b"T").ok().map(text).transpose()?.unwrap_or_default();
                let name = if prefix.is_empty() {
                    short(&local)
                } else if local.is_empty() {
                    prefix
                } else {
                    short(&format!("{prefix}.{local}"))
                };
                attrs.update(doc, d)?;
                let kids = d
                    .get(b"Kids")
                    .ok()
                    .map(|o| array(doc, o))
                    .transpose()?
                    .unwrap_or_default();
                ensure!(kids.len() <= remaining, "Too many form objects");
                remaining -= kids.len();
                let mut widgets = vec![];
                if d.get(b"Subtype").and_then(Object::as_name).ok() == Some(b"Widget") {
                    widgets.push(id);
                }
                let mut terminal = true;
                for kid in kids.iter().rev() {
                    let child = kid.as_reference()?;
                    let k = doc.get_dictionary(child)?;
                    if k.has(b"T") || k.has(b"Kids") || k.has(b"FT") {
                        terminal = false;
                        pending.push((kid, name.clone(), attrs));
                    } else {
                        widgets.push(child);
                    }
                }
                if !terminal {
                    return Ok(());
                }
                let page = widgets
                    .iter()
                    .filter_map(|w| index.widgets.get(w))
                    .min()
                    .copied();
                if index.partial && !widgets.is_empty() && page.is_none() {
                    self.incomplete.insert(PARTIAL);
                    return Ok(());
                }
                let label = if name.is_empty() {
                    format!("Field {}", id.0)
                } else {
                    name
                };
                self.check_field(doc, d, page, &label, attrs, &widgets)
            };
            if inspect().is_err() {
                self.incomplete.insert(PARTIAL);
            }
        }
        Some(())
    }

    fn check_field(
        &mut self,
        doc: &Document,
        d: &Dictionary,
        page: Option<usize>,
        label: &str,
        attrs: Values<'_>,
        widgets: &[ObjectId],
    ) -> Result<()> {
        if attrs.flags & 2 == 0 && !(attrs.kind == Some(b"Tx") && attrs.max.is_some()) {
            return Ok(());
        }
        let empty = match attrs.kind {
            Some(b"Tx") => {
                let value = attrs.value.map(text).transpose()?.unwrap_or_default();
                if attrs.max.is_some_and(|n| value.chars().count() > n) {
                    self.add(
                        Check::Overflow,
                        page,
                        format!("Field exceeds its character limit · {label}"),
                    );
                }
                value.trim().is_empty()
            }
            Some(b"Ch") => match attrs.value {
                Some(Object::Array(values)) => {
                    ensure!(values.len() <= MAX_OBJECTS, "Large choice list");
                    let mut empty = true;
                    for v in values {
                        if !text(doc.dereference(v)?.1)?.trim().is_empty() {
                            empty = false;
                            break;
                        }
                    }
                    empty
                }
                Some(v) => text(v)?.trim().is_empty(),
                None => true,
            },
            Some(b"Sig") => attrs.value.is_none(),
            // Only image buttons carry user-entered data. A regular
            // push button has no required value to supply.
            Some(b"Btn") if attrs.flags & (1 << 16) != 0 => {
                d.get(b"MyPDFKind").and_then(Object::as_name).ok() == Some(b"Image")
                    && !widgets.iter().any(|w| {
                        doc.get_dictionary(*w)
                            .ok()
                            .and_then(|d| dict(doc, d, b"MK"))
                            .is_some_and(|mk| mk.has(b"I"))
                    })
            }
            Some(b"Btn") => match attrs.value {
                None => true,
                Some(v) => matches!(v.as_name().or_else(|_| v.as_str())?, b"" | b"Off"),
            },
            _ => {
                self.incomplete.insert(PARTIAL);
                return Ok(());
            }
        };
        if attrs.flags & 2 != 0 && empty {
            self.add(
                Check::Required,
                page,
                format!("Required field is empty · {label}"),
            );
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::convert::blank;
    use lopdf::dictionary;
    use std::cell::Cell;

    #[test]
    fn health_field_values_use_only_scanned_widgets_and_inherited_properties() -> Result<()> {
        let mut doc = Document::load_mem(&blank(400., 600.)?)?;
        // No rectangles or appearances. Invalid rules are intentionally ignored.
        let first = doc.add_object(dictionary! {
            "Subtype"=>"Widget", "T"=>Object::string_literal("First"),
            "AA"=>123
        });
        let second = doc.add_object(dictionary! {
            "Subtype"=>"Widget", "T"=>Object::string_literal("Second"),
            "V"=>Object::string_literal("1234")
        });
        let outside = doc.add_object(dictionary! {
            "Subtype"=>"Widget", "T"=>Object::string_literal("NotScanned")
        });
        let parent = doc.add_object(dictionary! {
            "T"=>Object::string_literal("Group"), "FT"=>"Tx", "Ff"=>2, "MaxLen"=>2,
            "Kids"=>vec![first.into(), second.into(), outside.into()]
        });
        let multi = doc.add_object(dictionary! {
            "T"=>Object::string_literal("List"), "FT"=>"Ch", "Ff"=>2,
            "V"=>vec![Object::string_literal("Chosen")]
        });
        let button = doc.add_object(dictionary! {"FT"=>"Btn", "Ff"=>65538});
        doc.catalog_mut()?.set(
            "AcroForm",
            dictionary! {"Fields"=>vec![parent.into(),multi.into(),button.into()]},
        );
        let index = PageIndex {
            widgets: HashMap::from([(first, 1), (second, 2)]),
            partial: true,
            ..Default::default()
        };
        let mut report = Report::default();
        report.fields(&doc, &index, &|_| true).unwrap();
        let findings: Vec<_> = report
            .findings
            .iter()
            .map(|f| (f.page, f.message.as_str()))
            .collect();
        assert_eq!(
            findings,
            [
                (Some(1), "Required field is empty · Group.First"),
                (Some(2), "Field exceeds its character limit · Group.Second"),
            ]
        );
        assert!(report.incomplete.contains(PARTIAL));
        Ok(())
    }

    #[test]
    fn health_field_walk_stops_on_cancellation_cycles_and_oversized_children() -> Result<()> {
        let mut doc = Document::load_mem(&blank(400., 600.)?)?;
        let root = doc.add_object(dictionary! {});
        doc.catalog_mut()?
            .set("AcroForm", dictionary! {"Fields"=>vec![root.into()]});
        doc.get_dictionary_mut(root)?.set("Kids", vec![root.into()]);
        let index = PageIndex::default();
        let mut report = Report::default();
        let calls = Cell::new(0);
        assert!(
            report
                .fields(&doc, &index, &|_| {
                    calls.set(calls.get() + 1);
                    calls.get() < 2
                })
                .is_none()
        );
        assert_eq!(calls.get(), 2);
        report.fields(&doc, &index, &|_| true).unwrap();
        assert!(report.incomplete.contains(PARTIAL));
        doc.get_dictionary_mut(root)?
            .set("Kids", vec![Object::Reference(root); MAX_OBJECTS]);
        report.incomplete.clear();
        report.fields(&doc, &index, &|_| true).unwrap();
        assert!(report.incomplete.contains(PARTIAL));
        Ok(())
    }
}
