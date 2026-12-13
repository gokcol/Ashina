//! AcroForm event handling. Run on a private edit of an unsigned PDF.
//! Parsing an action never fires it. A failed edit never returns partial bytes.
use super::{
    Field, FieldKind,
    javascript::{Budget, Fields, MAX_VALUE, Program},
};
use anyhow::{Context, Result, ensure};
use lopdf::{Document, Object, ObjectId};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

const MAX_SCRIPT: usize = 8192;
// A long form can bind the same two number helpers to hundreds of fields.
// Count every binding and decoded byte, but only compile an exact source once.
const MAX_PROGRAMS: usize = 128;
const MAX_BINDINGS: usize = 512;
const MAX_SOURCE: usize = 128 * 1024;

#[derive(Default, Debug)]
pub(super) struct Actions {
    pub key: Option<Arc<Program>>,
    pub validate: Option<Arc<Program>>,
    pub calculate: Option<Arc<Program>>,
    pub format: Option<Arc<Program>>,
}

#[derive(Default)]
pub(super) struct Limits {
    programs: HashMap<String, Arc<Program>>,
    attempts: usize,
    bindings: usize,
    bytes: usize,
}

pub(crate) fn source(doc: &Document, action: &Object) -> Result<String> {
    let action = doc.dereference(action)?.1.as_dict()?;
    ensure!(
        action.get(b"S")?.as_name()? == b"JavaScript" && !action.has(b"Next"),
        "Unsupported or chained form action"
    );
    let js = doc.dereference(action.get(b"JS")?)?.1;
    let object;
    let text = match js {
        Object::Stream(stream) => {
            ensure!(
                stream.content.len() <= 2 * MAX_SCRIPT && !stream.dict.has(b"F"),
                "Invalid script stream"
            );
            if stream.dict.has(b"Filter") {
                ensure!(stream.filters()?.len() <= 3, "Too many stream filters");
            }
            object = Object::string_literal(stream.get_plain_content_with_limit(MAX_SCRIPT)?);
            &object
        }
        Object::String(s, _) if s.len() <= MAX_SCRIPT => js,
        _ => anyhow::bail!("Invalid or oversized field script"),
    };
    // PDFDocEncoding's general text decoder drops ASCII control bytes,
    // including the line break that terminates a JavaScript line comment.
    let bytes = text.as_str()?;
    let value = if bytes.starts_with(&[0xfe, 0xff]) {
        ensure!(
            bytes.len().is_multiple_of(2),
            "Incomplete UTF-16 field script"
        );
        lopdf::decode_text_string(text)?
    } else if let Ok(utf8) = std::str::from_utf8(bytes) {
        utf8.to_owned()
    } else {
        let mut output = String::with_capacity(bytes.len());
        for part in bytes.split_inclusive(|b| matches!(*b, b'\r' | b'\n' | b'\t')) {
            let (line, space) = if let Some((&last, line)) = part.split_last()
                && matches!(last, b'\r' | b'\n' | b'\t')
            {
                (line, Some(char::from(last)))
            } else {
                (part, None)
            };
            let decoded = lopdf::decode_text_string(&Object::string_literal(line))?;
            ensure!(
                decoded.chars().count() == line.len(),
                "Invalid script character"
            );
            output.push_str(&decoded);
            output.extend(space);
        }
        output
    };
    ensure!(!value.contains('\0'), "Unsupported script encoding");
    ensure!(value.len() <= MAX_SCRIPT, "Script exceeds 8 KiB");
    Ok(value.trim_start_matches('\u{feff}').to_owned())
}

impl Limits {
    // A field can be merged with its widget or own separate widget objects.
    // Reject duplicate event handlers instead of silently dropping validation.
    pub(super) fn read(
        &mut self,
        doc: &Document,
        id: ObjectId,
        widgets: &[ObjectId],
        has_calc: &mut bool,
    ) -> Result<Option<Arc<Actions>>> {
        let mut actions = Actions::default();
        let mut found = false;
        let mut owners = vec![id];
        let mut parent = id;
        for _ in 0..128 {
            let d = doc.get_dictionary(parent)?;
            if d.has(b"AA") {
                break;
            }
            let Ok(p) = d.get(b"Parent").and_then(Object::as_reference) else {
                break;
            };
            ensure!(!owners.contains(&p), "Cyclic field parents");
            owners.push(p);
            parent = p;
        }
        owners.extend(widgets.iter().copied().filter(|w| *w != id));
        for owner in owners {
            let Ok(aa) = doc.get_dictionary(owner)?.get(b"AA") else {
                continue;
            };
            let aa = doc.dereference(aa)?.1.as_dict()?;
            *has_calc |= aa.has(b"C");
            for (event, action) in aa.iter() {
                found = true;
                let slot = match event.as_slice() {
                    b"K" => &mut actions.key,
                    b"V" => &mut actions.validate,
                    b"C" => &mut actions.calculate,
                    b"F" => &mut actions.format,
                    _ => anyhow::bail!("Unsupported form event"),
                };
                ensure!(slot.is_none(), "Duplicate field event");
                self.bindings += 1;
                ensure!(
                    self.bindings <= MAX_BINDINGS && self.bytes < MAX_SOURCE,
                    "Form script budget exceeded"
                );
                let code = source(doc, action)?;
                self.bytes += code.len();
                ensure!(self.bytes <= MAX_SOURCE, "Form script budget exceeded");
                let program = if let Some(program) = self.programs.get(&code) {
                    Arc::clone(program)
                } else {
                    // Failed parses must also count against the compilation budget.
                    self.attempts += 1;
                    ensure!(self.attempts <= MAX_PROGRAMS, "Form script budget exceeded");
                    let program = Arc::new(Program::parse(&code)?);
                    self.programs.insert(code, Arc::clone(&program));
                    program
                };
                *slot = Some(program);
            }
        }
        Ok(found.then(|| Arc::new(actions)))
    }
}

fn snapshot(fields: &[Field]) -> Result<Fields<'_>> {
    let mut values = HashMap::new();
    let mut size = 0;
    let mut names = HashSet::new();
    for f in fields {
        if !names.insert(f.name.as_str()) {
            values.remove(f.name.as_str());
            continue;
        }
        if f.script_readable && f.name.len() <= 512 && f.value.len() <= MAX_VALUE {
            size += f.value.len();
            ensure!(
                size <= 2 * 1024 * 1024,
                "Form inputs exceed the calculation budget"
            );
            let raw = if matches!(f.kind, FieldKind::Button { .. }) && f.value.is_empty() {
                "Off".to_owned()
            } else {
                f.value.clone()
            };
            values.insert(f.name.as_str(), raw);
        }
    }
    Ok(values)
}

fn calculation_order(doc: &Document, fields: &[Field]) -> Result<Vec<usize>> {
    let mut order = Vec::new();
    let mut seen = HashSet::new();
    let form = doc
        .dereference(doc.catalog()?.get(b"AcroForm")?)?
        .1
        .as_dict()?;
    if let Ok(co) = form.get(b"CO") {
        let list = doc.dereference(co)?.1.as_array()?;
        ensure!(list.len() <= 4096, "Calculation order exceeds form limit");
        let by_id: HashMap<_, _> = fields.iter().enumerate().map(|(i, f)| (f.id, i)).collect();
        for item in list {
            if let Some(&i) = by_id.get(&item.as_reference()?)
                && fields[i].calculated
                && seen.insert(i)
            {
                order.push(i);
            }
        }
    }
    for (i, f) in fields.iter().enumerate() {
        if f.calculated && seen.insert(i) {
            order.push(i);
        }
    }
    Ok(order)
}

pub(super) fn validate(
    field: &Field,
    value: &str,
    fields: &[Field],
    budget: &mut Budget,
) -> Result<String> {
    let Some(rules) = &field.actions else {
        return Ok(value.into());
    };
    let values = snapshot(fields)?;
    let mut result = value.to_owned();
    for (event, program) in [("Keystroke", &rules.key), ("Validate", &rules.validate)] {
        if let Some(program) = program {
            result = program
                .run(event, &field.name, None, &result, &values, budget)
                .with_context(|| format!("{} · Invalid value", field.name))?;
        }
    }
    Ok(result)
}

fn formatted_value(f: &Field, values: &Fields<'_>, budget: &mut Budget) -> Result<Option<String>> {
    let Some(format) = f.actions.as_ref().and_then(|a| a.format.as_ref()) else {
        return Ok(None);
    };
    let raw = values
        .get(f.name.as_str())
        .context("Formatted field is unavailable")?;
    let display = if let FieldKind::Choice { options, .. } = &f.kind {
        options
            .iter()
            .find(|(key, _)| key == raw)
            .map_or(raw, |(_, label)| label)
    } else {
        raw
    };
    format
        .run("Format", &f.name, None, display, values, budget)
        .map(Some)
        .with_context(|| format!("Could not format {}", f.name))
}

/// A committed design edit can regenerate the appearance of a field that
/// already has a value. Reapply only its formatting, never its calculation.
pub(crate) fn redisplay(doc: &mut Document, bytes: &[u8], id: ObjectId) -> Result<()> {
    use crate::form_design;
    let has_actions = |obj| doc.get_dictionary(obj).is_ok_and(|d| d.has(b"AA"));
    if has_actions(id)
        || form_design::widgets_of(doc, id)
            .into_iter()
            .any(has_actions)
        || doc.get_dictionary(id)?.has(b"Parent")
    {
        let fields = super::fields_in(doc, bytes)?;
        if let Some(f) = fields.iter().find(|f| f.id == id)
            && f.actions.as_ref().is_some_and(|a| a.format.is_some())
        {
            let display = formatted_value(f, &snapshot(&fields)?, &mut Budget::default())?;
            return form_design::refresh_display(doc, id, false, display.as_deref());
        }
    }
    form_design::refresh(doc, id, false)
}

// The edited field and every calculated field share one commit and undo step.
// Evaluate each /CO entry at most once. No recursive field writes are exposed.
pub(super) fn finish(
    doc: &mut Document,
    fields: &[Field],
    edited: Option<usize>,
    budget: &mut Budget,
) -> Result<usize> {
    if !fields.iter().any(|f| f.calculated || f.actions.is_some()) {
        if let Some(i) = edited {
            super::refresh_value(doc, &fields[i], None)?;
        }
        return Ok(0);
    }
    let mut values = snapshot(fields)?;
    let source = edited.map(|i| fields[i].name.as_str());
    let mut changed = 0;
    for i in calculation_order(doc, fields)? {
        let f = &fields[i];
        let rule = f
            .actions
            .as_ref()
            .and_then(|a| a.calculate.as_ref())
            .with_context(|| {
                format!(
                    "{} has an unsupported calculation. No changes were applied.",
                    f.name
                )
            })?;
        ensure!(
            values.contains_key(f.name.as_str()),
            "Ambiguous or unavailable calculated field"
        );
        let raw = rule
            .run("Calculate", &f.name, source, &f.value, &values, budget)
            .with_context(|| format!("Could not calculate {}", f.name))?;
        let raw = super::store_value(doc, f, &raw)?;
        if raw != f.value {
            changed += 1;
        }
        values.insert(&f.name, raw);
    }
    let mut widgets = 0;
    for (i, f) in fields.iter().enumerate() {
        if edited != Some(i)
            && !f.calculated
            && !(edited.is_none() && f.actions.is_some() && f.reason.is_none())
        {
            continue;
        }
        let formatted = formatted_value(f, &values, budget)?;
        widgets += f.widgets.len();
        ensure!(widgets <= 256, "Too many scripted field widgets");
        super::refresh_value(doc, f, formatted.as_deref())?;
    }
    Ok(changed)
}
