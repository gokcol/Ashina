//! Bounded edits to page content. Shared streams/resources are copied before editing.
use anyhow::{Context, Result, ensure};
use hayro::kurbo::{Affine, Point, Rect};
use lopdf::{
    Dictionary, Document, Object, ObjectId, Stream,
    content::{Content, Operation},
    dictionary,
};
use std::collections::HashSet;

pub fn editable(bytes: &[u8]) -> Result<Document> {
    ensure!(
        bytes.len() as u64 <= crate::viewer::MAX_FILE_BYTES,
        "PDF exceeds 256 MB"
    );
    let doc = Document::load_mem(bytes)?;
    let capabilities = crate::annotations::inspect(&doc);
    ensure!(!capabilities.xfa, crate::forms::xfa::READ_ONLY);
    ensure!(
        capabilities.rewritable(),
        "Editing requires an unsigned, unencrypted PDF. The original is preserved."
    );
    Ok(doc)
}
/// Keep exactly the objects reachable from the trailer. The default pruning
/// pass scans the growing list of visited IDs for every reference. A long book
/// can have tens of thousands of objects, including shared fonts and cycles.
pub(crate) fn prune_unreferenced(doc: &mut Document) {
    let mut live = HashSet::with_capacity(doc.objects.len());
    let mut pending: Vec<_> = doc.trailer.iter().map(|(_, value)| value).collect();
    while let Some(object) = pending.pop() {
        match object {
            Object::Reference(id) => {
                if live.insert(*id)
                    && let Some(target) = doc.objects.get(id)
                {
                    pending.push(target);
                }
            }
            Object::Array(items) => pending.extend(items),
            Object::Dictionary(dict) => pending.extend(dict.iter().map(|(_, value)| value)),
            Object::Stream(stream) => pending.extend(stream.dict.iter().map(|(_, value)| value)),
            _ => {}
        }
    }
    doc.objects.retain(|id, _| live.contains(id));
}

pub fn serialize(doc: &mut Document) -> Result<Vec<u8>> {
    prune_unreferenced(doc);
    doc.reference_table.cross_reference_type = lopdf::xref::XrefType::CrossReferenceTable;
    doc.trailer.remove(b"Prev");
    doc.trailer.remove(b"XRefStm");
    let mut bytes = vec![];
    doc.save_to(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= crate::viewer::MAX_FILE_BYTES,
        "Result exceeds 256 MB"
    );
    Ok(bytes)
}
pub fn inherited(doc: &Document, mut id: ObjectId, key: &[u8]) -> Result<Option<Object>> {
    let mut seen = HashSet::new();
    while seen.insert(id) && seen.len() < 128 {
        let d = doc.get_dictionary(id)?;
        if let Ok(o) = d.get(key) {
            return Ok(Some(doc.dereference(o)?.1.clone()));
        }
        match d.get(b"Parent").and_then(Object::as_reference) {
            Ok(p) => id = p,
            Err(_) => return Ok(None),
        }
    }
    anyhow::bail!("Invalid PDF inheritance tree")
}
pub fn resources(doc: &Document, page: ObjectId) -> Result<Dictionary> {
    Ok(inherited(doc, page, b"Resources")?
        .unwrap_or(Object::Dictionary(Dictionary::new()))
        .as_dict()?
        .clone())
}

/// A reader may recover just a prefix of a damaged page. A writer must never
/// replace the entire page with that prefix, or omit an unresolved stream.
pub(crate) fn for_rewrite(doc: &Document, page: ObjectId) -> Result<Content> {
    let page = doc.get_dictionary(page)?;
    let empty = || Content { operations: vec![] };
    let Ok(contents) = page.get(b"Contents") else {
        return Ok(empty());
    };
    let contents = doc.dereference(contents)?.1;
    let parts = match contents {
        Object::Null => return Ok(empty()),
        Object::Array(parts) => parts.as_slice(),
        single => std::slice::from_ref(single),
    };
    let mut bytes = Vec::new();
    for part in parts {
        let stream = doc.dereference(part)?.1.as_stream()?;
        let remaining = (crate::viewer::MAX_FILE_BYTES as usize)
            .checked_sub(bytes.len() + 1)
            .context("Page is too large to edit safely.")?;
        if stream.dict.has(b"Filter") {
            ensure!(!stream.filters()?.is_empty(), "Missing page filter");
            bytes.extend(
                stream
                    .decompressed_content_with_limit(remaining)
                    .context("Could not read the entire page. The original is unchanged.")?,
            );
        } else {
            ensure!(
                stream.content.len() <= remaining,
                "Page is too large to edit safely."
            );
            bytes.extend_from_slice(&stream.content);
        }
        bytes.push(b'\n');
    }
    let content = Content::decode_strict(&bytes)
        .context("Part of this page could not be read. The original is unchanged.")?;
    ensure!(
        content
            .operations
            .iter()
            .all(|op| op.operator != "BI" || !op.operands.is_empty()),
        "This page contains an image that cannot be preserved during editing. The original is unchanged."
    );
    Ok(content)
}
#[derive(Clone, Debug)]
pub struct ImageObject {
    pub index: usize,
    pub name: String,
    pub pixels: [i64; 2],
    pub rect: [f32; 4],
    pub matrix: [f64; 6],
}
#[derive(Clone, Debug)]
pub enum ImageEdit {
    Replace(Vec<u8>),
    /// The first adjustment isolates one occurrence. None restores the original
    /// resource (including its compression, color space, and transparency mask).
    Appearance {
        original: String,
        replacement: String,
        png: Option<Vec<u8>>,
    },
    Place([f32; 4]),
    Rotate(f32),
    ResetRotation,
    Delete,
}

/// Add selectable PDF text in displayed-page coordinates, including blank,
/// cropped and rotated pages. Existing streams/resources remain isolated.
pub fn add_text(
    bytes: &[u8],
    page: u32,
    text: &str,
    rect: [f32; 4],
    size: f32,
    color: [f32; 3],
) -> Result<Vec<u8>> {
    add_text_styled(bytes, page, text, rect, size, color, &Default::default())
}
pub fn add_text_styled(
    bytes: &[u8],
    page: u32,
    text: &str,
    rect: [f32; 4],
    size: f32,
    color: [f32; 3],
    format: &crate::text_style::TextFormat,
) -> Result<Vec<u8>> {
    ensure!(
        !text.trim().is_empty() && text.len() <= 32_768,
        "Enter 1–32,768 bytes of text"
    );
    ensure!(
        size.is_finite() && (4.0..=144.0).contains(&size),
        "Font size must be 4–144 pt"
    );
    ensure!(
        rect.iter().all(|v| v.is_finite())
            && color
                .iter()
                .all(|v| v.is_finite() && (0.0..=1.0).contains(v)),
        "Invalid text position or color"
    );
    let mut doc = editable(bytes)?;
    let id = *doc.get_pages().get(&page).context("Page not found")?;
    let geometry = crate::annotations::page_geometry(bytes)?;
    let (page_size, transform) = geometry
        .get(page.saturating_sub(1) as usize)
        .context("Page geometry missing")?;
    let [x, y, w, h] = rect;
    ensure!(
        x >= 0.
            && y >= 0.
            && w >= 10.
            && h >= size
            && x + w <= page_size[2] + 0.1
            && y + h <= page_size[3] + 0.1,
        "Text block must fit inside the page"
    );
    let normalized = text.replace("\r\n", "\n").replace('\t', "    ");
    let text = normalized.as_str();
    // Any script: the chosen face first, installed fonts for the rest, shaped.
    let preferred = match &format.font {
        Some(path) => crate::unicode_text::Preferred::File(path.clone()),
        None => crate::unicode_text::Preferred::File(crate::document::default_font()?),
    };
    let mut writer = crate::unicode_text::Writer::new(&preferred)?;
    let wrapped = writer.wrap(text, size, w)?;
    ensure!(
        wrapped.len() as f32 * size * 1.3 <= h,
        "Text does not fit. Enlarge the block or use a smaller font."
    );
    let lines = wrapped
        .iter()
        .map(|(line, end)| {
            Ok((
                writer.shape(line)?,
                line.chars().filter(|c| *c == ' ').count(),
                *end,
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    ensure!(
        lines
            .iter()
            .all(|(line, _, _)| line.width(size) <= w + 0.01),
        "A character is too wide. Enlarge the block."
    );
    let ids = writer.embed(&mut doc)?;
    let mut resources = resources(&doc, id)?;
    let mut fonts = resources
        .get(b"Font")
        .ok()
        .map(|o| doc.dereference(o))
        .transpose()?
        .map(|(_, o)| o.as_dict().cloned())
        .transpose()?
        .unwrap_or_default();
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
    // Isolate even an unbalanced original CTM/text state by requiring balanced
    // q/Q and text objects, then wrapping original content in a fresh q/Q pair.
    let old = for_rewrite(&doc, id)?;
    let mut depth = 0usize;
    let mut in_text = false;
    for op in &old.operations {
        match op.operator.as_str() {
            "q" => depth += 1,
            "Q" => {
                ensure!(depth > 0, "Page has unbalanced graphics state");
                depth -= 1;
            }
            "BT" => {
                ensure!(!in_text, "Page has nested text objects");
                in_text = true;
            }
            "ET" => {
                ensure!(in_text, "Page has unbalanced text objects");
                in_text = false;
            }
            _ => {}
        }
    }
    ensure!(depth == 0 && !in_text, "Page content is unbalanced");
    let mut operations = vec![Operation::new("q", vec![])];
    operations.extend(old.operations);
    operations.push(Operation::new("Q", vec![]));
    operations.push(Operation::new("q", vec![]));
    operations.push(Operation::new(
        "cm",
        transform.iter().map(|v| Object::Real(*v as f32)).collect(),
    ));
    operations.push(Operation::new("BT", vec![]));
    operations.push(Operation::new(
        "rg",
        color.iter().map(|v| Object::Real(*v)).collect(),
    ));
    // Display coordinates have y down; flip glyphs back to an upright baseline.
    for (index, (line, spaces, ends_paragraph)) in lines.iter().enumerate() {
        let width = line.width(size);
        operations.push(Operation::new(
            "Tm",
            vec![
                1.into(),
                0.into(),
                0.into(),
                (-1).into(),
                (x + match format.alignment {
                    crate::text_style::Alignment::Center => (w - width) / 2.,
                    crate::text_style::Alignment::Right => w - width,
                    _ => 0.,
                })
                .into(),
                (y + size + index as f32 * size * 1.3).into(),
            ],
        ));
        let gap = if format.alignment == crate::text_style::Alignment::Justified
            && !ends_paragraph
            && *spaces > 0
        {
            (w - width) / *spaces as f32
        } else {
            0.
        };
        operations.extend(writer.operations(line, &names, size, gap, 0.)?);
    }
    operations.push(Operation::new("ET", vec![]));
    operations.push(Operation::new("Q", vec![]));
    let stream = doc.add_object(Stream::new(
        dictionary! {},
        Content { operations }.encode()?,
    ));
    let page = doc.get_object_mut(id)?.as_dict_mut()?;
    page.set("Resources", resources);
    page.set("Contents", stream);
    serialize(&mut doc)
}

pub fn images(bytes: &[u8], page: u32) -> Result<Vec<ImageObject>> {
    let doc = Document::load_mem(bytes)?;
    let id = *doc.get_pages().get(&page).context("Page not found")?;
    let source = doc.get_and_decode_page_content(id)?;
    images_in(&doc, id, page, &source, &PageGeometry::new(bytes))
}

/// One transient inspection per edit target. A bad image, font or form must
/// not make the other tools unavailable.
pub struct PageInspection {
    pub text: Result<Vec<crate::document::TextRun>>,
    pub images: Result<Vec<ImageObject>>,
    pub fields: Result<Vec<crate::forms::Field>>,
    pub designed: Result<Vec<crate::form_design::Designed>>,
}

pub fn inspect_page(
    bytes: &[u8],
    page: u32,
    borders: Option<&mut Vec<[f32; 4]>>,
) -> Result<PageInspection> {
    let doc = Document::load_mem(bytes)?;
    let geometry = PageGeometry::new(bytes);
    let fields = crate::forms::fields_with_geometry(&doc, &geometry);
    let designed = crate::form_design::describe_in(&doc, &geometry);
    let decoded = doc
        .get_pages()
        .get(&page)
        .copied()
        .context("Page not found")
        .and_then(|id| Ok((id, doc.get_and_decode_page_content(id)?)));
    let (images, text) = match decoded {
        Ok((id, source)) => {
            let images = images_in(&doc, id, page, &source, &geometry);
            // The text probe rewrites operators in an analysis-only copy.
            // It must consume the parsed document last, after all readers.
            let text = crate::text_geometry::inspect_decoded(doc, id, source, bytes, page, borders);
            (images, text)
        }
        Err(error) => (Err(anyhow::anyhow!("{error:#}")), Err(error)),
    };
    Ok(PageInspection {
        text,
        images,
        fields,
        designed,
    })
}

// The geometry reader parses a second representation of the PDF. Share the
// result (including any failure) without forcing it on text-only readers.
type Transforms = Vec<(crate::annotations::Box2, [f64; 6])>;
pub(crate) struct PageGeometry<'a> {
    bytes: &'a [u8],
    transforms: std::cell::OnceCell<Result<Transforms>>,
}

impl<'a> PageGeometry<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            transforms: Default::default(),
        }
    }

    pub(crate) fn resolve(&self) -> Result<&Transforms> {
        self.transforms
            .get_or_init(|| crate::annotations::page_geometry(self.bytes))
            .as_ref()
            .map_err(|e| anyhow::anyhow!("{e:#}"))
    }
}

fn images_in(
    doc: &Document,
    id: ObjectId,
    page: u32,
    content: &Content,
    geometry: &PageGeometry<'_>,
) -> Result<Vec<ImageObject>> {
    let resources = resources(doc, id)?;
    let xo = resources
        .get(b"XObject")
        .ok()
        .map(|o| doc.dereference(o))
        .transpose()?
        .map(|(_, o)| o.as_dict())
        .transpose()?;
    let display = Affine::new(
        geometry
            .resolve()?
            .get(page.saturating_sub(1) as usize)
            .context("Page geometry missing")?
            .1,
    )
    .inverse();
    let mut ctm = Affine::IDENTITY;
    let mut stack = vec![];
    let mut result = vec![];
    ensure!(
        content.operations.len() < 1_000_000,
        "Page content is too complex"
    );
    for (index, op) in content.operations.iter().enumerate() {
        match op.operator.as_str() {
            "q" => {
                ensure!(stack.len() < 256, "Graphics state is too deep");
                stack.push(ctm);
            }
            "Q" => ctm = stack.pop().context("Unbalanced graphics state")?,
            "cm" => {
                ensure!(op.operands.len() == 6, "Invalid image transform");
                let mut v = [0.0; 6];
                for (v, o) in v.iter_mut().zip(&op.operands) {
                    *v = o.as_float()? as f64;
                }
                ensure!(v.iter().all(|v| v.is_finite()), "Invalid image transform");
                ctm *= Affine::new(v);
            }
            "Do" => {
                let name = op
                    .operands
                    .first()
                    .context("Missing image name")?
                    .as_name()?;
                if let Some(xo) = xo
                    && let Ok(o) = xo.get(name)
                {
                    let stream = doc.dereference(o)?.1.as_stream()?;
                    if stream
                        .dict
                        .get(b"Subtype")
                        .and_then(Object::as_name)
                        .is_ok_and(|v| v == b"Image")
                    {
                        ensure!(result.len() < 4096, "Too many images on this page");
                        let r = (display * ctm).transform_rect_bbox(Rect::new(0., 0., 1., 1.));
                        ensure!(
                            ctm.determinant().abs() > 1e-10,
                            "Image transform cannot be edited"
                        );
                        result.push(ImageObject {
                            index,
                            name: String::from_utf8_lossy(name).into(),
                            pixels: [
                                stream.dict.get(b"Width")?.as_i64()?,
                                stream.dict.get(b"Height")?.as_i64()?,
                            ],
                            rect: [r.x0 as f32, r.y0 as f32, r.x1 as f32, r.y1 as f32],
                            matrix: ctm.as_coeffs(),
                        });
                    }
                }
            }
            _ => {}
        }
    }
    Ok(result)
}

pub struct ImageDragLayers {
    pub background_rect: [f32; 4],
    pub background: epaint::ColorImage,
    pub foreground: epaint::ColorImage,
}

/// Two transient crops for a live transform: the artwork underneath the selected
/// occurrence, and just that occurrence over transparency. A resource can be
/// painted many times, so isolate the Do operation rather than the resource.
pub fn image_drag_layers(
    bytes: &[u8],
    page: u32,
    image: &ImageObject,
    scale: f32,
) -> Result<ImageDragLayers> {
    let mut doc = editable(bytes)?;
    let id = *doc.get_pages().get(&page).context("Page missing")?;
    let mut background = for_rewrite(&doc, id)?;
    ensure!(
        background
            .operations
            .get(image.index)
            .is_some_and(|op| op.operator == "Do"),
        "Image no longer exists"
    );
    let draw = background.operations.remove(image.index);
    let foreground = Content {
        operations: vec![
            Operation::new(
                "cm",
                image
                    .matrix
                    .into_iter()
                    .map(|x| Object::Real(x as f32))
                    .collect(),
            ),
            draw,
        ],
    };

    // The foreground needs the entire image, even outside the current page.
    // Retain the page orientation for rotated and mirrored artwork.
    let bounds = Affine::new(image.matrix).transform_rect_bbox(Rect::new(0., 0., 1., 1.));
    let mut layer = dictionary! {
        "Type" => "Page",
        "MediaBox" => vec![bounds.x0.into(), bounds.y0.into(), bounds.x1.into(), bounds.y1.into()],
        "Resources" => resources(&doc, id)?,
    };
    for key in [b"Rotate".as_slice(), b"UserUnit"] {
        if let Some(value) = inherited(&doc, id, key)? {
            layer.set(key, value);
        }
    }
    let pages = doc.new_object_id();
    layer.set("Parent", pages);
    layer.set(
        "Contents",
        doc.add_object(Stream::new(dictionary! {}, foreground.encode()?)),
    );
    let front = doc.add_object(layer.clone());
    layer.set(
        "MediaBox",
        inherited(&doc, id, b"MediaBox")?.context("Page size missing")?,
    );
    if let Some(crop) = inherited(&doc, id, b"CropBox")? {
        layer.set("CropBox", crop);
    }
    layer.set(
        "Contents",
        doc.add_object(Stream::new(dictionary! {}, background.encode()?)),
    );
    if let Ok(annots) = doc.get_dictionary(id)?.get(b"Annots") {
        layer.set("Annots", annots.clone());
    }
    doc.objects.insert(id, layer.into());
    doc.objects.insert(
        pages,
        dictionary! {
            "Type" => "Pages", "Kids" => vec![id.into(), front.into()], "Count" => 2,
        }
        .into(),
    );
    let root = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    doc.trailer.set("Root", root);
    crate::annotations::remove_managed(&mut doc)?;
    let pdf = hayro::hayro_syntax::Pdf::new(serialize(&mut doc)?)
        .map_err(|e| anyhow::anyhow!("Could not render image preview: {e:?}"))?;
    drop(doc);
    let [back, front] = &pdf.pages()[..] else {
        anyhow::bail!("Missing preview layer")
    };
    let (width, height) = back.render_dimensions();
    let (w, h) = front.render_dimensions();
    // Match the page raster's pixel grid, bounding the two preview textures
    // together to 8 MiB even on high-resolution scans.
    let size = crate::viewer::PageSize { width, height };
    let scale = crate::viewer::raster_key(0, size, scale, false)
        .factor()
        .min((1_000_000. / (w * h)).sqrt())
        .min(4090. / w.max(h));
    ensure!(w * scale >= 1. && h * scale >= 1., "Empty image preview");
    // Cover the source's antialiased edges too. Translating the original page
    // by whole pixels keeps intersecting text and lines aligned at fractional zoom.
    let x = (image.rect[0] * scale).floor() - 2.;
    let y = (image.rect[1] * scale).floor() - 2.;
    let rw = (w * scale).ceil() + 5.;
    let rh = (h * scale).ceil() + 5.;
    let dx = width / (width * scale).floor().max(1.);
    let dy = height / (height * scale).floor().max(1.);
    let cache = hayro::RenderCache::new();
    Ok(ImageDragLayers {
        background_rect: [x * dx, y * dy, (x + rw) * dx, (y + rh) * dy],
        background: crate::viewer::render_display_layer(
            back,
            &cache,
            scale,
            Some([x, y, rw, rh]),
            false,
        ),
        foreground: crate::viewer::render_display_layer(front, &cache, scale, None, true),
    })
}

/// Extract only the selected image, preserving its transparency. PDF-specific
/// color spaces, Decode arrays and masks are handled by the PDF renderer.
pub fn image_png(bytes: &[u8], page: u32, index: usize) -> Result<Vec<u8>> {
    let selected = images(bytes, page)?
        .into_iter()
        .find(|i| i.index == index)
        .context("Image no longer exists")?;
    image_resource_png(bytes, page, &selected)
}

/// Read a page image by its inspected resource name. The appearance inspector
/// can also address the original resource while editing its replacement.
pub fn image_resource_png(bytes: &[u8], page: u32, selected: &ImageObject) -> Result<Vec<u8>> {
    image_png_direct(bytes, page, selected).or_else(|_| render_image_png(bytes, page, selected))
}

fn image_png_direct(bytes: &[u8], page: u32, selected: &ImageObject) -> Result<Vec<u8>> {
    let doc = Document::load_mem(bytes)?;
    let id = *doc.get_pages().get(&page).context("Page not found")?;
    let resources = resources(&doc, id)?;
    let objects = doc.dereference(resources.get(b"XObject")?)?.1.as_dict()?;
    let stream = doc
        .dereference(objects.get(selected.name.as_bytes())?)?
        .1
        .as_stream()?;
    let decode = |stream: &Stream| -> Result<image::RgbaImage> {
        let w = stream.dict.get(b"Width")?.as_i64()?;
        let h = stream.dict.get(b"Height")?.as_i64()?;
        ensure!(
            w > 0 && h > 0 && w <= 4096 && h <= 4096,
            "Background removal supports images up to 4096 × 4096 pixels"
        );
        ensure!(
            !stream.dict.has(b"Decode"),
            "Image requires PDF color decoding"
        );
        if stream
            .filters()
            .is_ok_and(|f| f == vec![b"DCTDecode".as_slice()])
        {
            return decode_image(&stream.content);
        }
        ensure!(
            stream.dict.get(b"BitsPerComponent")?.as_i64()? == 8,
            "This image format cannot be processed directly"
        );
        let color = stream.dict.get(b"ColorSpace")?.as_name()?;
        let channels = match color {
            b"DeviceRGB" => 3,
            b"DeviceGray" => 1,
            _ => anyhow::bail!(
                "This image uses a special color space; export and reimport it as PNG first"
            ),
        };
        let count = (w * h) as usize;
        let raw = stream.get_plain_content_with_limit(count * channels)?;
        ensure!(raw.len() == count * channels, "Invalid image data");
        let rgba = raw
            .chunks_exact(channels)
            .flat_map(|p| {
                if channels == 3 {
                    [p[0], p[1], p[2], 255]
                } else {
                    [p[0], p[0], p[0], 255]
                }
            })
            .collect();
        image::RgbaImage::from_raw(w as u32, h as u32, rgba).context("Invalid image dimensions")
    };
    ensure!(
        !stream.dict.has(b"Mask"),
        "This image uses a color mask; export and reimport it as PNG first"
    );
    let mut image = decode(stream)?;
    if let Ok(mask) = stream.dict.get(b"SMask") {
        let mask = decode(doc.dereference(mask)?.1.as_stream()?)?;
        ensure!(
            mask.dimensions() == image.dimensions(),
            "Image mask dimensions differ"
        );
        for (p, m) in image.pixels_mut().zip(mask.pixels()) {
            p[3] = m[0];
        }
    }
    let mut output = std::io::Cursor::new(Vec::new());
    image.write_to(&mut output, image::ImageFormat::Png)?;
    Ok(output.into_inner())
}

/// Build a temporary one-image PDF. Never rasterize the original page: text,
/// neighbouring artwork and annotations must not become part of the copy.
fn render_image_png(bytes: &[u8], page: u32, selected: &ImageObject) -> Result<Vec<u8>> {
    let [width, height] = selected.pixels;
    ensure!(
        width > 0 && height > 0 && width <= 4096 && height <= 4096,
        "Image extraction supports images up to 4096 × 4096 pixels"
    );
    let mut doc = Document::load_mem(bytes)?;
    let source_page = *doc.get_pages().get(&page).context("Page not found")?;
    let resources = resources(&doc, source_page)?;
    let operations = vec![
        Operation::new("q", vec![]),
        Operation::new(
            "cm",
            vec![
                width.into(),
                0.into(),
                0.into(),
                height.into(),
                0.into(),
                0.into(),
            ],
        ),
        Operation::new("Do", vec![Object::Name(selected.name.as_bytes().to_vec())]),
        Operation::new("Q", vec![]),
    ];
    let contents = doc.add_object(Stream::new(
        dictionary! {},
        Content { operations }.encode()?,
    ));
    let pages = doc.new_object_id();
    let image_page = doc.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages,
        "MediaBox" => vec![0.into(), 0.into(), width.into(), height.into()],
        "Resources" => resources, "Contents" => contents,
    });
    doc.objects.insert(
        pages,
        dictionary! {
            "Type" => "Pages", "Kids" => vec![image_page.into()], "Count" => 1,
        }
        .into(),
    );
    let root = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    doc.trailer.set("Root", root);
    let pdf = hayro::hayro_syntax::Pdf::new(serialize(&mut doc)?)
        .map_err(|e| anyhow::anyhow!("Could not decode selected PDF image: {e:?}"))?;
    let raster = hayro::render(
        &pdf.pages()[0],
        &hayro::RenderCache::new(),
        &crate::render_fonts::settings(),
        &hayro::RenderSettings::default(),
        &hayro::PixmapSettings {
            x_scale: 1.,
            y_scale: 1.,
            bg_color: hayro::vello_cpu::color::palette::css::TRANSPARENT,
        },
    );
    Ok(raster.into_png()?)
}

/// Decode bounded raster artwork without external resources.
pub fn decode_image(bytes: &[u8]) -> Result<image::RgbaImage> {
    ensure!(bytes.len() <= 32 * 1024 * 1024, "Image exceeds 32 MB");
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    use image::ImageDecoder;
    let mut decoder = reader.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut decoded = image::DynamicImage::from_decoder(decoder)?;
    decoded.apply_orientation(orientation);
    let image = decoded.to_rgba8();
    ensure!(
        image.width() as u64 * image.height() as u64 <= 24_000_000,
        "Image exceeds 24 million pixels"
    );
    Ok(image)
}
pub fn embed_image(doc: &mut Document, image: &image::RgbaImage) -> Result<ObjectId> {
    let mut rgb = Vec::with_capacity(image.len() / 4 * 3);
    let mut alpha = Vec::with_capacity(image.len() / 4);
    for p in image.pixels() {
        rgb.extend_from_slice(&p.0[..3]);
        alpha.push(p[3]);
    }
    let mut d = dictionary! {"Type"=>"XObject","Subtype"=>"Image","Width"=>image.width() as i64,"Height"=>image.height() as i64,"ColorSpace"=>"DeviceRGB","BitsPerComponent"=>8};
    if alpha.iter().any(|a| *a != 255) {
        let mut mask = Stream::new(
            dictionary! {"Type"=>"XObject","Subtype"=>"Image","Width"=>image.width() as i64,"Height"=>image.height() as i64,"ColorSpace"=>"DeviceGray","BitsPerComponent"=>8},
            alpha,
        );
        mask.compress()?;
        d.set("SMask", doc.add_object(mask));
    }
    let mut s = Stream::new(d, rgb);
    s.compress()?;
    Ok(doc.add_object(s))
}
pub fn edit_image(bytes: &[u8], page: u32, index: usize, edit: &ImageEdit) -> Result<Vec<u8>> {
    let mut doc = editable(bytes)?;
    let selected = images(bytes, page)?
        .into_iter()
        .find(|i| i.index == index)
        .context("Image no longer exists")?;
    let id = *doc.get_pages().get(&page).context("Page missing")?;
    let mut content = for_rewrite(&doc, id)?;
    match edit {
        ImageEdit::Delete => {
            content.operations.remove(index);
        }
        ImageEdit::Replace(_) | ImageEdit::Appearance { .. } => {
            let mut res = resources(&doc, id)?;
            let mut xo = doc.dereference(res.get(b"XObject")?)?.1.as_dict()?.clone();
            let (bytes, original, replacement) = match edit {
                ImageEdit::Replace(bytes) => (Some(bytes), None, None),
                ImageEdit::Appearance {
                    original,
                    replacement,
                    png,
                } => (png.as_ref(), Some(original), Some(replacement)),
                _ => unreachable!(),
            };
            // A private entry is safe to overwrite only for the same adjustment
            // session and a single Do. Other occurrences keep the original.
            let private = original.is_some_and(|name| *name != selected.name)
                && selected.name.starts_with("AshinaIm")
                && content
                    .operations
                    .iter()
                    .filter(|op| {
                        op.operator == "Do"
                            && op.operands.first().and_then(|o| o.as_name().ok())
                                == Some(selected.name.as_bytes())
                    })
                    .count()
                    == 1;
            let name = if let Some(bytes) = bytes {
                let image = decode_image(bytes)?;
                let image_id = embed_image(&mut doc, &image)?;
                let name = if let Some(replacement) = replacement {
                    ensure!(
                        !xo.has(replacement.as_bytes()),
                        "Image resource already exists"
                    );
                    if private {
                        xo.remove(selected.name.as_bytes());
                    }
                    replacement.clone()
                } else {
                    let mut n = 0;
                    loop {
                        let name = format!("MyPDFImage{n}");
                        if !xo.has(name.as_bytes()) {
                            break name;
                        }
                        n += 1;
                    }
                };
                xo.set(name.as_str(), image_id);
                name
            } else {
                let original = original.context("Missing original image")?;
                ensure!(
                    xo.has(original.as_bytes()),
                    "The original image is unavailable"
                );
                if private {
                    xo.remove(selected.name.as_bytes());
                }
                original.clone()
            };
            res.set("XObject", xo);
            doc.get_dictionary_mut(id)?.set("Resources", res);
            content.operations[index].operands = vec![Object::Name(name.into_bytes())];
        }
        ImageEdit::Place(_) | ImageEdit::Rotate(_) | ImageEdit::ResetRotation => {
            let r = if let ImageEdit::Place(r) = edit {
                *r
            } else {
                selected.rect
            };
            ensure!(
                r.iter().all(|v| v.is_finite() && v.abs() < 100_000.)
                    && r[2] - r[0] >= 1.
                    && r[3] - r[1] >= 1.,
                "Image must be at least 1 point wide and tall"
            );
            let old = selected.rect;
            let w = old[2] - old[0];
            let h = old[3] - old[1];
            ensure!(w > 0.001 && h > 0.001, "Image has no editable extent");
            let inverse =
                Affine::new(crate::annotations::page_geometry(bytes)?[(page - 1) as usize].1);
            let degrees = match edit {
                ImageEdit::Rotate(degrees) => Some(*degrees),
                ImageEdit::ResetRotation => {
                    let displayed = (inverse.inverse() * Affine::new(selected.matrix)).as_coeffs();
                    Some((-displayed[1].atan2(displayed[0]).to_degrees()) as f32)
                }
                _ => None,
            };
            let change = if let Some(degrees) = degrees {
                ensure!(
                    degrees.is_finite() && degrees.abs() <= 360.,
                    "Invalid image rotation"
                );
                let center = (
                    ((old[0] + old[2]) / 2.) as f64,
                    ((old[1] + old[3]) / 2.) as f64,
                );
                Affine::translate(center)
                    * Affine::rotate(f64::from(degrees).to_radians())
                    * Affine::translate((-center.0, -center.1))
            } else {
                Affine::translate((r[0] as f64, r[1] as f64))
                    * Affine::scale_non_uniform(
                        ((r[2] - r[0]) / w) as f64,
                        ((r[3] - r[1]) / h) as f64,
                    )
                    * Affine::translate((-old[0] as f64, -old[1] as f64))
            };
            let original = Affine::new(selected.matrix);
            let delta = original.inverse() * inverse * change * inverse.inverse() * original;
            let ops = vec![
                Operation::new("q", vec![]),
                Operation::new(
                    "cm",
                    delta
                        .as_coeffs()
                        .into_iter()
                        .map(|v| Object::Real(v as f32))
                        .collect(),
                ),
                content.operations[index].clone(),
                Operation::new("Q", vec![]),
            ];
            content.operations.splice(index..=index, ops);
        }
    }
    let stream = doc.add_object(Stream::new(
        Dictionary::new(),
        Content {
            operations: content.operations,
        }
        .encode()?,
    ));
    doc.get_dictionary_mut(id)?.set("Contents", stream);
    serialize(&mut doc)
}
/// Place a PNG or JPEG as page content in a displayed-page rectangle
/// (left, top, right, bottom), upright on rotated and cropped pages.
pub fn add_image(bytes: &[u8], page: u32, rect: [f32; 4], image: &[u8]) -> Result<Vec<u8>> {
    ensure!(
        rect.iter().all(|v| v.is_finite() && v.abs() < 100_000.)
            && rect[2] - rect[0] >= 1.
            && rect[3] - rect[1] >= 1.,
        "Image must be at least 1 point wide and tall"
    );
    let mut doc = editable(bytes)?;
    let id = *doc.get_pages().get(&page).context("Page not found")?;
    let geometry = crate::annotations::page_geometry(bytes)?;
    let (_, transform) = geometry
        .get(page.saturating_sub(1) as usize)
        .context("Page geometry missing")?;
    let decoded = decode_image(image)?;
    let image_id = embed_image(&mut doc, &decoded)?;
    let mut res = resources(&doc, id)?;
    let mut xo = res
        .get(b"XObject")
        .ok()
        .map(|o| doc.dereference(o))
        .transpose()?
        .map(|(_, o)| o.as_dict().cloned())
        .transpose()?
        .unwrap_or_default();
    let mut n = 0;
    let name = loop {
        let name = format!("MyPDFImage{n}");
        if !xo.has(name.as_bytes()) {
            break name;
        }
        n += 1;
    };
    xo.set(name.as_str(), image_id);
    res.set("XObject", xo);
    let old = for_rewrite(&doc, id)?;
    let mut depth = 0usize;
    for op in &old.operations {
        match op.operator.as_str() {
            "q" => depth += 1,
            "Q" => {
                ensure!(depth > 0, "Page has unbalanced graphics state");
                depth -= 1;
            }
            _ => {}
        }
    }
    ensure!(depth == 0, "Page content is unbalanced");
    let [x, _, right, bottom] = rect;
    let (w, h) = (right - x, rect[3] - rect[1]);
    let mut operations = vec![Operation::new("q", vec![])];
    operations.extend(old.operations);
    operations.extend([
        Operation::new("Q", vec![]),
        Operation::new("q", vec![]),
        Operation::new(
            "cm",
            transform.iter().map(|v| Object::Real(*v as f32)).collect(),
        ),
        // Display coordinates have y down; the image's top row goes at the top.
        Operation::new(
            "cm",
            vec![
                w.into(),
                0.into(),
                0.into(),
                (-h).into(),
                x.into(),
                bottom.into(),
            ],
        ),
        Operation::new("Do", vec![Object::Name(name.into_bytes())]),
        Operation::new("Q", vec![]),
    ]);
    let stream = doc.add_object(Stream::new(
        Dictionary::new(),
        Content { operations }.encode()?,
    ));
    let dict = doc.get_dictionary_mut(id)?;
    dict.set("Resources", res);
    dict.set("Contents", stream);
    serialize(&mut doc)
}
/// Transform a PDF widget rectangle into displayed page coordinates.
pub fn displayed_rect(rect: [f32; 4], inverse: [f64; 6]) -> [f32; 4] {
    let m = Affine::new(inverse).inverse();
    let a = m * Point::new(rect[0] as f64, rect[1] as f64);
    let b = m * Point::new(rect[2] as f64, rect[3] as f64);
    [
        a.x.min(b.x) as f32,
        a.y.min(b.y) as f32,
        a.x.max(b.x) as f32,
        a.y.max(b.y) as f32,
    ]
}
