//! Android's JNI boundary. The shared engine owns PDF coordinates and writes.
// Host builds exercise the bridge through the unit-test harness. Only
// Android exports the JNI entry points for this cdylib.
#![cfg(any(test, target_os = "android"))]

use anyhow::{Context, Result, ensure};
use hayro::{hayro_interpret::InterpreterCache, hayro_syntax::Pdf};
use mypdf_milestone0::{annotations as ann, convert, forms, pages, review, viewer};
use serde_json::{Value, json};
use std::path::Path;

const MAX_FILE: u64 = 128 * 1024 * 1024;
const MAX_HITS: usize = 250;

fn path<'a>(request: &'a Value, key: &str) -> Result<&'a Path> {
    Ok(Path::new(
        request[key]
            .as_str()
            .with_context(|| format!("Missing {key}"))?,
    ))
}

fn index(request: &Value, key: &str) -> Result<usize> {
    usize::try_from(
        request[key]
            .as_u64()
            .with_context(|| format!("Missing {key}"))?,
    )
    .context("Invalid index")
}

fn text<'a>(request: &'a Value, key: &str, limit: usize) -> Result<&'a str> {
    let value = request[key]
        .as_str()
        .with_context(|| format!("Missing {key}"))?;
    ensure!(value.len() <= limit, "Text is too long");
    Ok(value)
}

fn open_text(bytes: Vec<u8>) -> Result<Pdf> {
    Pdf::new(bytes).map_err(|error| anyhow::anyhow!("Could not read this PDF ({error:?})"))
}

fn page_size(geometry: &[(ann::Box2, [f64; 6])], page: usize) -> Result<[f32; 2]> {
    let (rect, _) = geometry.get(page).context("Page not found")?;
    ensure!(rect[2] > 0.0 && rect[3] > 0.0, "Invalid page size");
    Ok([rect[2], rect[3]])
}

fn inspect(bytes: &[u8]) -> Result<Value> {
    let document = lopdf::Document::load_mem(bytes)?;
    let capabilities = ann::inspect(&document);
    let geometry = ann::page_geometry(bytes)?;
    ensure!(!geometry.is_empty(), "This PDF has no readable pages");
    let sizes = (0..geometry.len())
        .map(|page| page_size(&geometry, page))
        .collect::<Result<Vec<_>>>()?;
    let notes: Vec<_> = ann::load(&document).into_iter().filter_map(|note| {
        let ann::Kind::Note { text } = note.kind else { return None };
        Some(json!({"page": note.page, "rect": note.rect, "text": text, "author": note.object.review.author}))
    }).collect();
    Ok(json!({"sizes": sizes, "canEdit": capabilities.rewritable(), "notes": notes}))
}

fn form_fields(bytes: &[u8]) -> Result<Value> {
    use forms::FieldKind;
    let fields: Vec<_> = forms::fields(bytes)?
        .into_iter()
        .filter_map(|field| {
            let button = matches!(field.kind, FieldKind::Button { .. });
            let (input, multiline, choices) = match field.kind {
                FieldKind::Text { multiline, .. } => ("text", multiline, vec![]),
                FieldKind::Date { .. } => ("text", false, vec![]),
                FieldKind::Choice { options, editable } => {
                    (if editable { "text" } else { "choice" }, false, options)
                }
                FieldKind::Button { states, .. } => (
                    "choice",
                    false,
                    states
                        .into_iter()
                        .filter(|v| v != "Off")
                        .map(|v| (v.clone(), v))
                        .collect(),
                ),
                _ => return None,
            };
            let widgets: Vec<_> = field
                .widgets
                .iter()
                .map(|w| json!({"page":w.page,"rect":w.rect}))
                .collect();
            Some(json!({
                "id": field.id, "name": field.name, "value": field.value, "input": input,
                "multiline": multiline, "choices": choices, "reason": field.reason,
                "button": button, "widgets": widgets,
            }))
        })
        .collect();
    Ok(json!({"fields": fields}))
}

fn search(bytes: Vec<u8>, query: &str) -> Result<Value> {
    let pdf = open_text(bytes)?;
    let cache = InterpreterCache::new();
    let mut results = Vec::new();
    for (index, page) in pdf.pages().iter().enumerate() {
        for hit in viewer::extract_page(page, &cache).find(query, index) {
            if results.len() == MAX_HITS {
                return Ok(json!({"hits":results,"limited":true}));
            }
            results.push(
                json!({"page":hit.page,"rects":join_adjacent(hit.rects),"snippet":hit.snippet}),
            );
        }
    }
    Ok(json!({"hits": results,"limited":false}))
}

fn join_adjacent(rects: Vec<ann::Box2>) -> Vec<ann::Box2> {
    let mut lines: Vec<ann::Box2> = Vec::new();
    for rect in rects {
        if let Some(line) = lines.last_mut()
            && (line[1] - rect[1]).abs() <= (line[3] - line[1]).max(rect[3] - rect[1]) * 0.3
            && rect[0] <= line[2] + 5.
            && rect[2] >= line[0] - 5.
        {
            line[0] = line[0].min(rect[0]);
            line[1] = line[1].min(rect[1]);
            line[2] = line[2].max(rect[2]);
            line[3] = line[3].max(rect[3]);
        } else {
            lines.push(rect);
        }
    }
    lines
}

fn clamp_point(point: [f32; 2], size: [f32; 2]) -> [f32; 2] {
    [point[0].clamp(0., size[0]), point[1].clamp(0., size[1])]
}

fn highlight(
    bytes: &[u8],
    page: usize,
    request: &Value,
    size: [f32; 2],
) -> Result<(ann::Box2, ann::Kind, ann::Style)> {
    let pdf = open_text(bytes.to_vec())?;
    let page = pdf.pages().get(page).context("Page not found")?;
    let content = viewer::extract_page(page, &InterpreterCache::new());
    let [start, end]: [[f32; 2]; 2] = serde_json::from_value(request["selection"].clone())?;
    let nearest = |point: [f32; 2]| -> Result<usize> {
        let position = clamp_point(point, size);
        let distance = |glyph: &viewer::GlyphBox| {
            let [left, top, right, bottom] = glyph.rect;
            let dx = (left - position[0]).max(position[0] - right).max(0.);
            let dy = (top - position[1]).max(position[1] - bottom).max(0.);
            dx.hypot(dy)
        };
        let (index, glyph) = content
            .glyphs
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| distance(a).total_cmp(&distance(b)))
            .context("This page has no selectable text")?;
        ensure!(
            distance(glyph) <= 18.,
            "Start and end the highlight on text"
        );
        Ok(index)
    };
    let a = nearest(start)?;
    let b = nearest(end)?;
    ensure!(a.abs_diff(b) <= 3000, "Select a shorter section of text");
    let points: Vec<_> = join_adjacent(
        content.glyphs[a.min(b)..=a.max(b)]
            .iter()
            .map(|glyph| glyph.rect)
            .collect(),
    )
    .into_iter()
    .map(|[x1, y1, x2, y2]| {
        [
            x1.clamp(0., size[0]),
            y1.clamp(0., size[1]),
            x2.clamp(0., size[0]),
            y2.clamp(0., size[1]),
        ]
    })
    .filter(|rect| rect[2] > rect[0] && rect[3] > rect[1])
    .collect();
    ensure!(!points.is_empty(), "Select visible text on the page");
    let rect = ann::bounds(
        &points
            .iter()
            .flat_map(|r| [[r[0], r[1]], [r[2], r[3]]])
            .collect::<Vec<_>>(),
    );
    let quads = points
        .into_iter()
        .map(|q| {
            let w = rect[2] - rect[0];
            let h = rect[3] - rect[1];
            [
                (q[0] - rect[0]) / w,
                (q[1] - rect[1]) / h,
                (q[2] - rect[0]) / w,
                (q[3] - rect[1]) / h,
            ]
        })
        .collect();
    Ok((
        rect,
        ann::Kind::Markup {
            kind: ann::Markup::Highlight,
            quads,
        },
        ann::Style {
            color: [1., 0.83, 0.18],
            opacity: 0.37,
            ..Default::default()
        },
    ))
}

fn ink(
    request: &Value,
    size: [f32; 2],
    signature: bool,
) -> Result<(ann::Box2, ann::Kind, ann::Style)> {
    let strokes: Vec<Vec<[f32; 2]>> = serde_json::from_value(request["strokes"].clone())?;
    ensure!(
        !strokes.is_empty() && strokes.len() <= 500,
        "Add at least one stroke"
    );
    ensure!(
        strokes.iter().map(Vec::len).sum::<usize>() <= 25_000
            && strokes.iter().all(|s| s.len() >= 2),
        "Invalid drawing"
    );
    let strokes: Vec<Vec<_>> = strokes
        .into_iter()
        .map(|stroke| {
            stroke
                .into_iter()
                .map(|point| clamp_point(point, size))
                .collect()
        })
        .collect();
    let mut rect = ann::bounds(&strokes.iter().flatten().copied().collect::<Vec<_>>());
    for axis in 0..2 {
        rect[axis] = rect[axis].min((size[axis] - 1.).max(0.));
        rect[axis + 2] = rect[axis + 2].max(rect[axis] + 1.);
    }
    let strokes = strokes
        .into_iter()
        .map(|stroke| {
            stroke
                .into_iter()
                .map(|p| {
                    [
                        (p[0] - rect[0]) / (rect[2] - rect[0]),
                        (p[1] - rect[1]) / (rect[3] - rect[1]),
                    ]
                })
                .collect()
        })
        .collect();
    let color = if signature {
        [0.07, 0.19, 0.42]
    } else {
        [0.10, 0.36, 0.72]
    };
    Ok((
        rect,
        ann::Kind::Ink { strokes },
        ann::Style {
            color,
            width: 2.,
            ..Default::default()
        },
    ))
}

fn mark(bytes: &[u8], command: &str, v: &Value) -> Result<Vec<u8>> {
    let page = index(v, "page")?;
    let size = page_size(&ann::page_geometry(bytes)?, page)?;
    let (rect, kind, style) = match command {
        "highlight" => highlight(bytes, page, v, size)?,
        "ink" | "signature" => ink(v, size, command == "signature")?,
        "note" => {
            let text = text(v, "text", 16_000)?.trim().to_owned();
            ensure!(!text.is_empty(), "Enter a note");
            let [x, y] = clamp_point(serde_json::from_value(v["point"].clone())?, size);
            let width = 22.0_f32.min(size[0]);
            let height = 22.0_f32.min(size[1]);
            let left = x.min(size[0] - width);
            let top = y.min(size[1] - height);
            (
                [left, top, left + width, top + height],
                ann::Kind::Note { text },
                Default::default(),
            )
        }
        _ => anyhow::bail!("Unknown annotation"),
    };
    let mut annotation = ann::Annotation::new(page, rect, kind, style);
    if command == "note" {
        annotation.object.review.author = text(v, "author", 240)?.trim().to_owned();
        annotation.object.review.created = review::timestamp();
    }
    if command == "signature" {
        annotation.object.name = "Handwritten signature".to_owned();
    }
    ann::append(bytes, &annotation)
}

fn perform(v: Value) -> Result<Value> {
    let command = v["command"].as_str().context("Missing command")?;
    if command == "blank" {
        let [width, height] = pages::A4;
        let bytes = convert::blank(width, height)?;
        let info = inspect(&bytes)?;
        viewer::save_copy(path(&v, "output")?, &bytes)?;
        return Ok(info);
    }
    let bytes = convert::read_bounded(path(&v, "input")?, MAX_FILE)?;
    let output = match command {
        "inspect" => return inspect(&bytes),
        "fields" => return form_fields(&bytes),
        "search" => return search(bytes, text(&v, "query", 1024)?),
        "highlight" | "ink" | "signature" | "note" => mark(&bytes, command, &v)?,
        "fill" => forms::fill(
            &bytes,
            serde_json::from_value(v["id"].clone())?,
            text(&v, "value", 32_768)?,
        )?,
        "rotate" => pages::apply(
            &bytes,
            &pages::Operation::Rotate {
                pages: vec![index(&v, "page")?],
                clockwise: v["clockwise"].as_bool().context("Choose a direction")?,
            },
        )?,
        "reorder" => pages::apply(
            &bytes,
            &pages::Operation::Reorder(serde_json::from_value(v["order"].clone())?),
        )?,
        "merge" => pages::apply(
            &bytes,
            &pages::Operation::InsertPdf {
                at: index(&v, "at")?,
                bytes: convert::read_bounded(path(&v, "addition")?, MAX_FILE)?,
            },
        )?,
        _ => anyhow::bail!("Unknown PDF operation"),
    };
    ensure!(
        output.len() as u64 <= MAX_FILE,
        "The result exceeds the 128 MiB document limit"
    );
    let info = inspect(&output)?;
    viewer::save_copy(path(&v, "output")?, &output)?;
    Ok(info)
}

#[cfg(target_os = "android")]
mod android;
#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "../../../tests/support/mobile_contract.rs"]
mod mobile_contract;

fn call_json(request: &str) -> Result<Value> {
    ensure!(request.len() <= 1_500_000, "The request is too large");
    perform(serde_json::from_str(request)?)
}
#[cfg(test)]
fn contract_request(request: &str) -> bool {
    call_json(request).is_ok()
}
