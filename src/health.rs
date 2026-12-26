//! Read-only, local checks of the current revision. No rendering to bitmaps,
//! execution of field rules, export of a copy, or verification of signatures.
mod fields;
use crate::{
    annotations::{self, Annotation, Kind},
    viewer::PageSize,
};
use hayro::{
    hayro_interpret::{
        self as interpret, BlendMode, ClipPath, Device, DrawMode, DrawProps, Image, ImageDrawProps,
        SoftMask, TransformExt,
        font::{Glyph, GlyphRun},
    },
    hayro_syntax::Pdf,
    kurbo::{BezPath, Point, Rect, Shape},
};
use lopdf::{Dictionary, Document, Object, ObjectId};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    sync::Arc,
};

const MAX_PAGES: usize = 2000;
const MAX_FINDINGS: usize = 5000;
const MAX_GLYPHS: usize = 100_000;
const MAX_ANNOTATIONS: usize = 50_000;

#[derive(Default)]
struct PageIndex {
    fonts: HashSet<String>,
    widgets: HashMap<ObjectId, usize>,
    annotations: usize,
    managed: usize,
    partial: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Check {
    Signature,
    Required,
    Overflow,
    Review,
    Font,
    Attachment,
    Hidden,
}

#[derive(PartialOrd, Ord, Eq, PartialEq, Debug)]
pub struct Finding {
    pub check: Check,
    /// Zero-based, absent for document-wide findings.
    pub page: Option<usize>,
    pub message: String,
}

#[derive(Default)]
pub struct Report {
    pub findings: BTreeSet<Finding>,
    pub incomplete: BTreeSet<&'static str>,
}

fn short(label: &str) -> String {
    label.chars().filter(|c| !c.is_control()).take(80).collect()
}

impl Report {
    fn add(&mut self, check: Check, page: Option<usize>, message: impl Into<String>) {
        if self.findings.len() < MAX_FINDINGS {
            self.findings.insert(Finding {
                check,
                page,
                message: message.into(),
            });
        } else {
            self.incomplete
                .insert("Only the first 5,000 findings are included.");
        }
    }

    /// Summarize live annotations without copying images, recordings or revision history.
    /// The PDF still contains old appearances until Save, so those are skipped below.
    pub fn current(marks: &[Annotation], pages: &[PageSize], signed: bool) -> Self {
        let mut report = Self::default();
        if signed {
            report.add(
                Check::Signature,
                None,
                "Editing or flattening can affect existing signatures. Validate before sharing.",
            );
        }
        for a in marks {
            let Some(size) = pages.get(a.page) else {
                report
                    .incomplete
                    .insert("Some annotations have no matching page.");
                continue;
            };
            let page = Some(a.page);
            if !a.object.review.resolved && crate::review_tools::is_comment(a) {
                report.add(Check::Review, page, "Open comments or markup");
            }
            if a.voice.is_some() {
                report.add(Check::Attachment, page, "Voice recording");
            }
            if a.object.hidden || a.style.opacity == 0. {
                report.add(Check::Hidden, page, "Hidden or transparent annotation");
            }
            if matches!(a.kind, Kind::Text { .. } | Kind::Callout { .. }) {
                let [x, y, r, b] = a.bounds();
                if x < -0.5 || y < -0.5 || r > size.width + 0.5 || b > size.height + 0.5 {
                    report.add(Check::Overflow, page, "Text box extends beyond the page");
                }
            }
        }
        report
    }

    /// Run off the UI thread. Dropping the caller's progress handle stops the
    /// scan between pages. Drop the object model before opening the renderer.
    pub fn inspect(mut self, bytes: Arc<[u8]>, progress: impl Fn(usize) -> bool) -> Option<Self> {
        if !progress(0) {
            return None;
        }
        match Document::load_mem(&bytes) {
            Ok(doc) if !doc.is_encrypted() => {
                self.catalog(&doc);
                let mut index = PageIndex::default();
                for (page, id) in doc.page_iter().enumerate() {
                    if page == MAX_PAGES {
                        index.partial = true;
                        self.incomplete
                            .insert("Page checks cover the first 2,000 pages.");
                        break;
                    }
                    if !progress(0) {
                        return None;
                    }
                    self.page_objects(&doc, id, page, &mut index, &progress)?;
                }
                self.fields(&doc, &index, &progress)?;
            }
            _ => {
                self.incomplete
                    .insert("Document structure and form fields could not be inspected.");
            }
        }
        if !progress(0) {
            return None;
        }
        let Ok(pdf) = Pdf::new(Arc::new(bytes)) else {
            self.incomplete.insert("Page text could not be inspected.");
            return Some(self);
        };
        let mut cache = interpret::InterpreterCache::new();
        let mut settings = crate::render_fonts::settings();
        settings.render_annotations = false;
        for (page, p) in pdf.pages().iter().enumerate() {
            if page == MAX_PAGES {
                self.incomplete
                    .insert("Page checks cover the first 2,000 pages.");
                break;
            }
            if !progress(page) {
                return None;
            }
            // Avoid retaining all font and resource data in large mixed PDFs.
            if page > 0 && page % 32 == 0 {
                cache = interpret::InterpreterCache::new();
            }
            let media = p.media_box();
            let crop = p.intersected_crop_box();
            if crop.width() < media.width() - 0.5 || crop.height() < media.height() - 0.5 {
                self.add(
                    Check::Hidden,
                    Some(page),
                    "Cropped content may still be present",
                );
            }
            let (w, h) = p.render_dimensions();
            let bounds = Rect::new(0., 0., w as f64, h as f64);
            let mut ctx = interpret::Context::new(
                p.initial_transform(true).to_kurbo(),
                bounds,
                &cache,
                p.xref(),
                settings.clone(),
            );
            let mut device = TextCheck {
                bounds,
                ..Default::default()
            };
            interpret::interpret_page(p, &mut ctx, &mut device);
            if device.invisible {
                self.add(
                    Check::Hidden,
                    Some(page),
                    "Invisible text, possibly an OCR layer",
                );
            }
            if device.overflow {
                self.add(
                    Check::Overflow,
                    Some(page),
                    "Text may extend beyond the page",
                );
            }
            if device.count > MAX_GLYPHS || device.unsupported {
                self.incomplete
                    .insert("Some text could not be checked for overflow.");
            }
        }
        Some(self)
    }

    fn catalog(&mut self, doc: &Document) {
        let Ok(root) = doc.catalog() else {
            self.incomplete.insert("Document properties unavailable.");
            return;
        };
        if root.has(b"Metadata") || doc.trailer.has(b"Info") {
            self.add(
                Check::Hidden,
                None,
                "Document metadata may include author details",
            );
        }
        if root.has(b"OCProperties") {
            self.add(Check::Hidden, None, "Layers may contain hidden content");
        }
        if doc.trailer.has(b"Prev") {
            self.add(
                Check::Hidden,
                None,
                "Earlier revisions may remain in the file",
            );
        }
        if root.has(b"AF") || dict(doc, root, b"Names").is_some_and(|n| n.has(b"EmbeddedFiles")) {
            self.add(Check::Attachment, None, "Embedded or associated files");
        }
    }

    fn page_objects(
        &mut self,
        doc: &Document,
        id: ObjectId,
        page: usize,
        index: &mut PageIndex,
        progress: &impl Fn(usize) -> bool,
    ) -> Option<()> {
        if let Ok(d) = doc.get_dictionary(id) {
            if d.has(b"AF") {
                self.add(
                    Check::Attachment,
                    Some(page),
                    "Files associated with this page",
                );
            }
            if let Ok(array) = d.get(b"Annots") {
                match doc.dereference(array).and_then(|(_, o)| o.as_array()) {
                    Ok(values) if values.len() <= MAX_ANNOTATIONS - index.annotations => {
                        index.annotations += values.len();
                        self.annotations(doc, values, page, index, progress)?;
                    }
                    _ => {
                        index.partial = true;
                        self.incomplete
                            .insert("Some page annotations could not be checked.");
                    }
                }
            }
        }
        if let Ok(resources) = doc.get_page_fonts(id) {
            for font in resources.values() {
                if let Some(name) = unembedded(doc, font)
                    && index.fonts.len() < MAX_FINDINGS
                    && index.fonts.insert(name.clone())
                {
                    self.add(
                        Check::Font,
                        Some(page),
                        format!("Unembedded font resource · {name}"),
                    );
                }
            }
        } else {
            self.incomplete
                .insert("Some font resources could not be checked.");
        }
        Some(())
    }

    fn annotations(
        &mut self,
        doc: &Document,
        values: &[Object],
        page: usize,
        index: &mut PageIndex,
        progress: &impl Fn(usize) -> bool,
    ) -> Option<()> {
        let threads = crate::review_pdf::Threads::new(doc, values);
        let mut managed = HashSet::new();
        let mut children = HashSet::new();
        let mut statuses = HashSet::new();
        // A reply or status can precede its parent in /Annots. Decide ownership
        // for whole threads first, including the loader's managed annotation cap.
        for (n, value) in values.iter().enumerate() {
            if !progress(0) {
                return None;
            }
            if index.managed < 5_000
                && let Some((_, replies)) = annotations::managed(doc, value, &threads)
            {
                managed.insert(n);
                index.managed += 1;
                children.extend(replies);
            } else if let Ok(id) = value.as_reference()
                && let Ok(parent) = doc.get_dictionary(id)
                && !parent.has(b"IRT")
                && let Some(replies) = threads.read(id, &mut Default::default())
            {
                // A valid status on a foreign thread is also intentionally
                // hidden. Preserve checks on its parent and ordinary replies.
                statuses.extend(replies.into_iter().filter(|child| {
                    doc.get_dictionary(*child)
                        .is_ok_and(|d| d.has(b"StateModel"))
                }));
            }
        }
        for (n, value) in values.iter().enumerate() {
            if n % 64 == 0 && !progress(0) {
                return None;
            }
            let id = value.as_reference().ok();
            if managed.contains(&n) || id.is_some_and(|i| children.contains(&i)) {
                continue;
            }
            let Ok(a) = doc.dereference(value).and_then(|(_, o)| o.as_dict()) else {
                self.incomplete
                    .insert("Some page annotations could not be checked.");
                continue;
            };
            let subtype = a.get(b"Subtype").and_then(Object::as_name).ok();
            if subtype == Some(b"Widget")
                && let Some(id) = id
            {
                index.widgets.entry(id).or_insert(page);
            }
            if a.has(b"AF")
                || matches!(
                    subtype,
                    Some(b"FileAttachment" | b"Sound" | b"Movie" | b"RichMedia")
                )
            {
                self.add(Check::Attachment, Some(page), "File or media attachment");
            }
            if a.get(b"F").and_then(Object::as_i64).unwrap_or_default() & (1 | 2 | 32) != 0
                && !id.is_some_and(|i| statuses.contains(&i))
            {
                self.add(
                    Check::Hidden,
                    Some(page),
                    "Hidden or non-viewing annotation",
                );
            }
            if subtype == Some(b"Text") && !a.has(b"IRT") && !a.has(b"State") {
                self.add(Check::Review, Some(page), "Check imported note status");
            }
        }
        Some(())
    }
}

fn dict<'a>(doc: &'a Document, d: &'a Dictionary, key: &[u8]) -> Option<&'a Dictionary> {
    doc.dereference(d.get(key).ok()?).ok()?.1.as_dict().ok()
}

// Type 3 fonts define their own outlines. Readers provide the PDF base 14.
// Composite fonts place their descriptor on the descendant rather than Type 0.
fn unembedded(doc: &Document, font: &Dictionary) -> Option<String> {
    let name = font
        .get(b"BaseFont")
        .and_then(Object::as_name)
        .unwrap_or(b"Unknown font");
    if matches!(font.get(b"Subtype").and_then(Object::as_name), Ok(b"Type3"))
        || matches!(
            name,
            b"Helvetica"
                | b"Helvetica-Bold"
                | b"Helvetica-Oblique"
                | b"Helvetica-BoldOblique"
                | b"Times-Roman"
                | b"Times-Bold"
                | b"Times-Italic"
                | b"Times-BoldItalic"
                | b"Courier"
                | b"Courier-Bold"
                | b"Courier-Oblique"
                | b"Courier-BoldOblique"
                | b"Symbol"
                | b"ZapfDingbats"
        )
    {
        return None;
    }
    let descriptor = dict(doc, font, b"FontDescriptor").or_else(|| {
        let descendants = doc
            .dereference(font.get(b"DescendantFonts").ok()?)
            .ok()?
            .1
            .as_array()
            .ok()?;
        dict(
            doc,
            doc.dereference(descendants.first()?)
                .ok()?
                .1
                .as_dict()
                .ok()?,
            b"FontDescriptor",
        )
    });
    if descriptor.is_some_and(|d| {
        [b"FontFile".as_slice(), b"FontFile2", b"FontFile3"]
            .iter()
            .any(|key| {
                d.get(key)
                    .ok()
                    .and_then(|f| doc.dereference(f).ok())
                    .and_then(|(_, o)| o.as_stream().ok())
                    .is_some_and(|s| !s.content.is_empty())
            })
    }) {
        return None;
    }
    Some(short(&String::from_utf8_lossy(name)))
}

#[derive(Default)]
struct TextCheck {
    bounds: Rect,
    invisible: bool,
    overflow: bool,
    count: usize,
    unsupported: bool,
}
impl<'a> Device<'a> for TextCheck {
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn pop_clip(&mut self) {}
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode) {}
    fn pop_transparency_group(&mut self) {}
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, mode: &DrawMode) {
        if matches!(mode, DrawMode::Invisible) {
            self.invisible = true;
            return;
        }
        if self.overflow || self.count > MAX_GLYPHS {
            return;
        }
        for glyph in run.glyphs() {
            self.count += 1;
            if self.count > MAX_GLYPHS {
                return;
            }
            let transform = props.transform * glyph.transform();
            // Only decode outlines close to an edge. Ignore sub-point rounding.
            let origin = transform * Point::ZERO;
            let margin = ((transform * Point::new(0., 2000.)) - origin)
                .hypot()
                .max(((transform * Point::new(2000., 0.)) - origin).hypot());
            if origin.x > margin
                && origin.y > margin
                && origin.x < self.bounds.x1 - margin
                && origin.y < self.bounds.y1 - margin
            {
                continue;
            }
            let Glyph::Outline(g) = &**glyph else {
                self.unsupported = true;
                continue;
            };
            let path = g.outline();
            if path.is_empty() {
                continue;
            }
            let r = (transform * path).bounding_box();
            if r.x0 < -0.5
                || r.y0 < -0.5
                || r.x1 > self.bounds.x1 + 0.5
                || r.y1 > self.bounds.y1 + 0.5
            {
                self.overflow = true;
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        convert::blank,
        form_design::{self, FieldType, Properties},
        forms::{self, FieldKind},
    };
    use lopdf::{Stream, dictionary};

    fn inspect(bytes: Vec<u8>) -> Report {
        Report::default().inspect(bytes.into(), |_| true).unwrap()
    }

    #[test]
    fn health_checks_only_the_threads_accepted_by_the_annotation_loader() -> anyhow::Result<()> {
        let mut note = Annotation::new(
            0,
            [10., 10., 35., 35.],
            Kind::Note {
                text: "Reviewed".into(),
            },
            Default::default(),
        );
        note.object.review.resolved = true;
        let bytes = annotations::export(&blank(320., 400.)?, &[note])?;
        let mut doc = Document::load_mem(&bytes)?;
        let page = doc.get_pages()[&1];
        let list = doc
            .get_dictionary_mut(page)?
            .get_mut(b"Annots")?
            .as_array_mut()?;
        let parent = list[0].as_reference()?;
        let status = list[1].as_reference()?;
        list.reverse();
        let report = |doc: &mut Document| -> anyhow::Result<Report> {
            let live = annotations::load(doc);
            let current = Report::current(
                &live,
                &[PageSize {
                    width: 320.,
                    height: 400.,
                }],
                false,
            );
            Ok(current
                .inspect(crate::content::serialize(doc)?.into(), |_| true)
                .unwrap())
        };
        // The status is intentionally hidden. A completed thread has no open
        // comment and no hidden markup, regardless of /Annots ordering.
        let clean = report(&mut doc)?;
        assert!(
            !clean
                .findings
                .iter()
                .any(|f| matches!(f.check, Check::Hidden | Check::Review)),
            "{:?}",
            clean.findings
        );
        let mut foreign = doc.clone();
        foreign.get_dictionary_mut(parent)?.remove(b"MyPDFApDigest");
        let imported = report(&mut foreign)?;
        assert!(imported.findings.iter().any(|f| f.check == Check::Review));
        assert!(!imported.findings.iter().any(|f| f.check == Check::Hidden));
        let mut foreign = doc.clone();
        // Other readers may change flags without refreshing our private tags.
        foreign.get_dictionary_mut(parent)?.set("F", 2);
        assert!(annotations::load(&foreign).is_empty());
        let changed = report(&mut foreign)?;
        assert!(changed.findings.iter().any(|f| f.check == Check::Review));
        assert!(changed.findings.iter().any(|f| f.check == Check::Hidden));
        // An unsupported reply also makes its parent a foreign annotation.
        doc.get_dictionary_mut(status)?
            .set("State", Object::string_literal("Unsupported"));
        assert!(annotations::load(&doc).is_empty());
        let malformed = report(&mut doc)?;
        assert!(malformed.findings.iter().any(|f| f.check == Check::Review));
        assert!(malformed.findings.iter().any(|f| f.check == Check::Hidden));
        Ok(())
    }

    #[test]
    fn health_checks_required_fields_with_controls_and_existing_values() -> anyhow::Result<()> {
        let mut bytes = blank(480., 640.)?;
        let kinds = [
            FieldType::Text,
            FieldType::Checkbox,
            FieldType::Signature,
            FieldType::Image,
        ];
        let mut ids = vec![];
        for (i, kind) in kinds.into_iter().enumerate() {
            let mut props = Properties::new(kind, &format!("Field {i}"));
            props.required = true;
            let y = 10. + i as f32 * 70.;
            let id;
            (bytes, id) = form_design::add(&bytes, 0, [20., y, 180., y + 48.], kind, &props)?;
            ids.push(id);
        }
        let required = |bytes: Vec<u8>| {
            inspect(bytes)
                .findings
                .into_iter()
                .filter(|f| f.check == Check::Required && f.page == Some(0))
                .count()
        };
        assert_eq!(required(bytes.clone()), kinds.len());
        bytes = forms::fill(&bytes, ids[0], "Filled")?;
        let fields = forms::fields(&bytes)?;
        let FieldKind::Button { states, .. } =
            &fields.iter().find(|f| f.id == ids[1]).unwrap().kind
        else {
            panic!("No checkbox")
        };
        bytes = forms::fill(&bytes, ids[1], &states[0])?;
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(4, 3).write_to(&mut png, image::ImageFormat::Png)?;
        bytes = form_design::set_image(&bytes, ids[3], png.get_ref())?;
        assert_eq!(required(bytes), 1);
        Ok(())
    }

    #[test]
    fn health_checks_actual_page_ink_private_layers_and_font_resources() -> anyhow::Result<()> {
        let mut doc = Document::load_mem(&blank(210., 320.)?)?;
        let page = doc.get_pages()[&1];
        let stream = doc.add_object(Stream::new(
            dictionary! {},
            b"BT /F1 24 Tf 186 180 Td (Over edge) Tj 3 Tr 0 32 Td (OCR) Tj ET".to_vec(),
        ));
        let missing = doc.add_object(
            dictionary! {"Type"=>"Font","Subtype"=>"TrueType","BaseFont"=>"CustomFont"},
        );
        let descriptor = doc.add_object(dictionary! {});
        let program = doc.add_object(Stream::new(dictionary! {}, vec![1, 2, 3]));
        doc.get_dictionary_mut(descriptor)?
            .set("FontFile2", program);
        let cid = doc.add_object(dictionary! {"FontDescriptor"=>descriptor});
        let embedded = doc.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type0", "BaseFont" => "ABCDEF+Embedded",
            "DescendantFonts" => vec![cid.into()]
        });
        let page = doc.get_dictionary_mut(page)?;
        page.set("Contents", stream);
        let fonts = dictionary! {
            "F1" => dictionary!{"Type" => "Font","Subtype" => "Type1","BaseFont" => "Helvetica"},
            "F2" => missing, "F3" => embedded
        };
        page.set("Resources", dictionary! {"Font" => fonts});
        let names = vec![
            Object::string_literal("Notes"),
            Object::Dictionary(dictionary! {"Type"=>"Filespec"}),
        ];
        doc.catalog_mut()?.set(
            "Names",
            dictionary! {"EmbeddedFiles"=>dictionary!{"Names"=>names}},
        );
        let report = inspect(crate::content::serialize(&mut doc)?);
        for check in [
            Check::Overflow,
            Check::Hidden,
            Check::Attachment,
            Check::Font,
        ] {
            assert!(
                report.findings.iter().any(|f| f.check == check),
                "{check:?} missing in {:?}",
                report.findings
            );
        }
        let fonts: Vec<_> = report
            .findings
            .iter()
            .filter(|f| f.check == Check::Font)
            .collect();
        assert_eq!(fonts.len(), 1);
        assert_eq!(fonts[0].message, "Unembedded font resource · CustomFont");
        Ok(())
    }

    #[test]
    fn health_avoids_healthy_page_false_alarms_and_reports_crop() -> anyhow::Result<()> {
        let normal = blank(240., 400.)?;
        let report = inspect(normal.clone());
        assert!(report.findings.is_empty(), "{:?}", report.findings);
        assert!(report.incomplete.is_empty());
        let cropped = crate::pages::apply(
            &normal,
            &crate::pages::Operation::Crop {
                pages: vec![0],
                margins: [12.; 4],
            },
        )?;
        let report = inspect(cropped);
        assert!(report.findings.iter().any(|f| f.check == Check::Hidden
            && f.page == Some(0)
            && f.message.contains("Cropped")));
        Ok(())
    }

    #[test]
    fn health_uses_current_comments_preserves_signed_revision_and_handles_incomplete_files()
    -> anyhow::Result<()> {
        let bytes: Arc<[u8]> = blank(240., 400.)?.into();
        let mut note = Annotation::new(
            0,
            [30., 20., 52., 42.],
            Kind::Note {
                text: "Needs a reply".into(),
            },
            Default::default(),
        );
        let pages = [PageSize {
            width: 240.,
            height: 400.,
        }];
        let original = crate::annotations::export(&bytes, &[note.clone()])?;
        let report = Report::current(&[note.clone()], &pages, true);
        assert!(report.findings.iter().any(|f| f.check == Check::Review));
        assert!(report.findings.iter().any(|f| f.check == Check::Signature));
        note.object.review.resolved = true;
        let report = Report::current(&[note], &pages, false)
            .inspect(original.into(), |_| true)
            .unwrap();
        assert!(!report.findings.iter().any(|f| f.check == Check::Review));
        assert!(Report::default().inspect(bytes, |_| false).is_none());
        assert!(!inspect(vec![0, 1, 2]).incomplete.is_empty());
        Ok(())
    }
}
