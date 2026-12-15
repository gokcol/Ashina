//! Making a PDF smaller: photos and scans are scaled down to what the chosen
//! quality needs and stored as JPEG, uncompressed data is compressed, and
//! unused objects are dropped. Text and drawings stay as they are.
use anyhow::{Context, Result};
use lopdf::{Dictionary, Document, Object, ObjectId};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// About 200 dpi on a full page: fine for printing.
    High,
    /// About 150 dpi: good on screen and for email.
    Medium,
    /// About 100 dpi for compact copies.
    Small,
    /// About 80 dpi for smaller attachments.
    Smaller,
    /// About 60 dpi for previews where fine detail is less important.
    Minimum,
}
impl Level {
    // Quick Batch stores the index. Keep the original three slots stable.
    pub const ALL: [Level; 5] = [
        Self::High,
        Self::Medium,
        Self::Small,
        Self::Smaller,
        Self::Minimum,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Level::High => "High quality",
            Level::Medium => "Balanced",
            Level::Small => "Compact",
            Level::Smaller => "Extra compact",
            Level::Minimum => "Smallest file",
        }
    }
    pub fn detail(self) -> &'static str {
        match self {
            Level::High => "Printing · about 200 dpi",
            Level::Medium => "Screens and email · about 150 dpi",
            Level::Small => "Quick sharing · about 100 dpi",
            Level::Smaller => "Small attachments · about 80 dpi",
            Level::Minimum => "Fine scan detail may blur · about 60 dpi",
        }
    }
    /// The longest side, in pixels, a picture filling an A4 page keeps.
    fn longest(self) -> u32 {
        match self {
            Level::High => 2340,
            Level::Medium => 1755,
            Level::Small => 1170,
            Level::Smaller => 936,
            Level::Minimum => 702,
        }
    }
    fn quality(self) -> u8 {
        match self {
            Level::High => 85,
            Level::Medium => 72,
            Level::Small => 55,
            Level::Smaller => 42,
            Level::Minimum => 30,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub before: usize,
    pub after: usize,
    /// Pictures stored again, smaller.
    pub images: usize,
}

fn resolve<'a>(doc: &'a Document, o: &'a Object) -> &'a Object {
    doc.dereference(o).map(|(_, o)| o).unwrap_or(o)
}
/// The number of colour components a picture's colour space has, for the
/// spaces that can be stored as JPEG: gray and RGB.
fn components(doc: &Document, d: &Dictionary) -> Option<u8> {
    match resolve(doc, d.get(b"ColorSpace").ok()?) {
        Object::Name(n) if n == b"DeviceRGB" => Some(3),
        Object::Name(n) if n == b"DeviceGray" => Some(1),
        Object::Array(a) if a.len() == 2 && a[0].as_name().ok() == Some(b"ICCBased".as_slice()) => {
            let profile = resolve(doc, &a[1]).as_stream().ok()?;
            match profile.dict.get(b"N").and_then(Object::as_i64).ok()? {
                3 => Some(3),
                1 => Some(1),
                _ => None,
            }
        }
        _ => None,
    }
}
/// A picture, smaller, as JPEG data with its new width and height.
fn smaller(doc: &Document, id: ObjectId, level: Level) -> Option<(Vec<u8>, u32, u32)> {
    let stream = doc.get_object(id).ok()?.as_stream().ok()?;
    let d = &stream.dict;
    if d.get(b"Subtype").and_then(Object::as_name).ok() != Some(b"Image".as_slice())
        || d.get(b"ImageMask")
            .and_then(Object::as_bool)
            .unwrap_or(false)
        || d.has(b"Decode")
        || d.get(b"BitsPerComponent").and_then(Object::as_i64).ok() != Some(8)
    {
        return None;
    }
    let n = components(doc, d)?;
    // Some scanners write the JPEG dimensions as indirect PDF objects.
    let w = u32::try_from(d.get_deref(b"Width", doc).ok()?.as_i64().ok()?).ok()?;
    let h = u32::try_from(d.get_deref(b"Height", doc).ok()?.as_i64().ok()?).ok()?;
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 100_000_000 {
        return None;
    }
    // Use the same filter list as the decoder. Dropping an indirect name
    // could turn encoded bytes into "raw pixels" during JPEG conversion.
    let filters = if d.has(b"Filter") {
        stream.filters().ok()?
    } else {
        vec![]
    };
    let image: image::DynamicImage = match filters.as_slice() {
        [b"DCTDecode"] => {
            let decoded =
                image::load_from_memory_with_format(&stream.content, image::ImageFormat::Jpeg)
                    .ok()?;
            // A JPEG whose colours do not match its colour space is left alone.
            match (n, decoded.color().channel_count()) {
                (3, 3) | (1, 1) => decoded,
                _ => return None,
            }
        }
        [] | [b"FlateDecode"] => {
            if d.has(b"DecodeParms") {
                return None;
            }
            let expected = w as usize * h as usize * n as usize;
            let raw = stream.get_plain_content_with_limit(expected).ok()?;
            if raw.len() != expected {
                return None;
            }
            if n == 3 {
                image::DynamicImage::ImageRgb8(image::RgbImage::from_raw(w, h, raw)?)
            } else {
                image::DynamicImage::ImageLuma8(image::GrayImage::from_raw(w, h, raw)?)
            }
        }
        _ => return None,
    };
    let longest = level.longest();
    let image = if w.max(h) > longest {
        let scale = longest as f32 / w.max(h) as f32;
        let (nw, nh) = (
            ((w as f32 * scale).round() as u32).max(1),
            ((h as f32 * scale).round() as u32).max(1),
        );
        image.resize_exact(nw, nh, image::imageops::FilterType::Triangle)
    } else {
        image
    };
    let mut jpeg = vec![];
    let mut encoder =
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, level.quality());
    match &image {
        image::DynamicImage::ImageLuma8(gray) => encoder.encode_image(gray).ok()?,
        other => encoder.encode_image(&other.to_rgb8()).ok()?,
    }
    // Only worth it when clearly smaller.
    (jpeg.len() * 10 < stream.content.len() * 9).then_some((jpeg, image.width(), image.height()))
}

/// A smaller copy of the PDF at `level`, and what changed.
pub fn reduce(bytes: &[u8], level: Level) -> Result<(Vec<u8>, Report)> {
    reduce_if_smaller(bytes, level)?
        .context("This PDF is already about as small as it can be at this quality")
}

pub(crate) fn reduce_if_smaller(bytes: &[u8], level: Level) -> Result<Option<(Vec<u8>, Report)>> {
    reduce_with_cancel(bytes, level, || false)
}

/// Check for cancellation between images. A cancelled preview never returns
/// partially rewritten bytes. A completed run without savings returns None.
pub fn reduce_with_cancel(
    bytes: &[u8],
    level: Level,
    cancelled: impl Fn() -> bool,
) -> Result<Option<(Vec<u8>, Report)>> {
    anyhow::ensure!(!cancelled(), "Compression cancelled");
    let mut doc = crate::content::editable(bytes)?;
    // Transparency masks keep their own sharpness.
    let masks: HashSet<ObjectId> = doc
        .objects
        .values()
        .filter_map(|o| o.as_stream().ok())
        .flat_map(|s| [s.dict.get(b"SMask"), s.dict.get(b"Mask")])
        .filter_map(|m| m.ok()?.as_reference().ok())
        .collect();
    let ids: Vec<ObjectId> = doc
        .objects
        .iter()
        .filter(|(id, o)| !masks.contains(id) && o.as_stream().is_ok())
        .map(|(id, _)| *id)
        .collect();
    let mut images = 0;
    for id in ids {
        anyhow::ensure!(!cancelled(), "Compression cancelled");
        if let Some((jpeg, w, h)) = smaller(&doc, id, level) {
            let stream = doc.get_object_mut(id)?.as_stream_mut()?;
            stream.dict.set("Filter", "DCTDecode");
            stream.dict.remove(b"DecodeParms");
            stream.dict.set("Width", w as i64);
            stream.dict.set("Height", h as i64);
            stream.set_content(jpeg);
            images += 1;
        } else {
            let stream = doc.get_object_mut(id)?.as_stream_mut()?;
            if !stream.dict.has(b"Filter") && stream.content.len() > 64 {
                let _ = stream.compress();
            }
        }
    }
    // Page thumbnails are redrawn by every reader anyway.
    for page in doc.get_pages().into_values().collect::<Vec<_>>() {
        doc.get_dictionary_mut(page)?.remove(b"Thumb");
    }
    anyhow::ensure!(!cancelled(), "Compression cancelled");
    let out = crate::content::serialize(&mut doc)?;
    let after = out.len();
    Ok((after < bytes.len()).then_some((
        out,
        Report {
            before: bytes.len(),
            after,
            images,
        },
    )))
}
