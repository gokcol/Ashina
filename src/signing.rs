use anyhow::{Context, Result, ensure};
use serde::Serialize;
use underskrift::{
    CryptoSigner, PdfSigner, SigningOptions,
    trust::TrustStoreSet,
    verify::{CryptoValidity, SignatureVerifier},
    visual::{
        Border, SignatureLayout, SignatureRect, TextConfig, TextLine, VisibleSignatureConfig,
    },
};

mod templates;

/// Freeze the local offset at signing, including any daylight-saving adjustment.
pub type SigningTime = chrono::DateTime<chrono::FixedOffset>;

pub fn signing_time_now() -> SigningTime {
    chrono::Local::now().fixed_offset()
}

/// Only interpret full dates with a recorded zone. Never assume the reader's zone.
pub fn parse_signing_time(raw: &str) -> Option<SigningTime> {
    let date = raw.strip_prefix("D:")?;
    let (digits, zone) = date.split_at_checked(14)?;
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // Some writers also place an apostrophe after the offset minutes.
    let zone = zone.trim_end_matches('\'').replace('\'', ":");
    SigningTime::parse_from_str(&format!("{digits}{zone}"), "%Y%m%d%H%M%S%#z").ok()
}

pub use templates::{SignatureDesign, SignatureLanguage, SignatureTemplate};

#[derive(Clone, Debug, Serialize)]
pub struct SignatureEvidence {
    /// The object ID, rather than the (possibly repeated) display name.
    pub field_id: lopdf::ObjectId,
    pub revision_end: Option<usize>,
    pub field: String,
    pub signer: Option<crate::identity::IdentityInfo>,
    pub status: String,
    /// Unknown algorithms and missing information do not prove tampering.
    pub verification_incomplete: bool,
    pub issues: Vec<String>,
    pub crypto_valid: bool,
    pub digest_matches: bool,
    pub byte_range_valid: bool,
    pub covers_current_file: bool,
    pub trusted: bool,
    /// Who vouches for the signer: "your trusted certificates", "macOS" or
    /// "Windows". None when the signer is not trusted.
    pub trusted_by: Option<String>,
    pub certificate_validity: String,
    pub claimed_signing_time: Option<String>,
    pub revocation: String,
    pub timestamp: Option<String>,
    pub certificate_binding_valid: bool,
    pub binding_required: bool,
    /// The signer's certificate, for display, export and session trust.
    #[serde(skip)]
    pub signer_der: Option<Vec<u8>>,
}

pub fn verify(bytes: &[u8], trusted_cert: Option<&[u8]>) -> Result<Vec<SignatureEvidence>> {
    verify_trusting(bytes, &trusted_cert.into_iter().collect::<Vec<_>>())
}
/// Verify against several explicitly trusted certificates.
pub fn verify_trusting(bytes: &[u8], trusted: &[&[u8]]) -> Result<Vec<SignatureEvidence>> {
    use underskrift::{PdfSignError, error::VerifyError};
    // The personal list contains leaf certificates, never CA anchors. The
    // platform evaluates its own chains only after the leaf passes policy.
    let stores = TrustStoreSet::new();
    let report = match SignatureVerifier::new(&stores)
        .allow_online(false)
        .verify_pdf(bytes)
    {
        Ok(report) => report,
        Err(PdfSignError::Verify(VerifyError::NoSignatures)) => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    Ok(report
        .signatures
        .into_iter()
        .map(|s| evidence(s, trusted, bytes.len()))
        .collect())
}

fn evidence(
    s: underskrift::verify::SignatureVerificationResult,
    trusted: &[&[u8]],
    file_len: usize,
) -> SignatureEvidence {
    let mut issues = s.issues;
    // Ashina resolves trust below, outside the generic CMS library.
    issues.retain(|issue| issue != "no signature trust store configured");
    let leaf = s.signer_cert_der.as_deref();
    let crypto_valid = s.cryptographic_validity == CryptoValidity::Valid;
    let verification_incomplete = matches!(
        s.cryptographic_validity,
        CryptoValidity::UnknownAlgorithm(_) | CryptoValidity::NotChecked(_)
    );
    let certificate = leaf.map(crate::trust::check_document_signer);
    let certificate_validity = match &certificate {
        Some(Ok(())) => "Valid".to_owned(),
        Some(Err(error)) => {
            issues.push(error.to_string());
            error.to_string()
        }
        None => "Certificate unavailable".to_owned(),
    };
    let trusted_by = if let (Some(der), Some(Ok(()))) = (leaf, certificate) {
        if trusted.contains(&der) {
            Some("your trusted certificates".to_owned())
        } else {
            crate::trust::system_name()
                .filter(|_| {
                    let chain: Vec<_> = std::iter::once(der.to_vec())
                        .chain(s.chain_certs_der)
                        .collect();
                    crate::trust::system_trusts(&chain)
                })
                .map(str::to_owned)
        }
    } else {
        None
    };
    let status = if !s.integrity_ok {
        "Invalid"
    } else if verification_incomplete {
        "Indeterminate"
    } else if !crypto_valid || !s.digest_matches {
        "Invalid"
    } else if trusted_by.is_some() {
        "Valid"
    } else {
        "ValidButUntrusted"
    };
    SignatureEvidence {
        field_id: s.field_id,
        revision_end: s.byte_range[2]
            .checked_add(s.byte_range[3])
            .filter(|&end| s.integrity_ok && end <= file_len),
        field: s.field_name,
        signer: leaf.and_then(|der| crate::identity::info(der).ok()),
        status: status.into(),
        verification_incomplete,
        issues,
        crypto_valid,
        digest_matches: s.digest_matches,
        byte_range_valid: s.integrity_ok,
        covers_current_file: s.integrity_ok && s.covers_whole_document,
        trusted: trusted_by.is_some(),
        trusted_by,
        certificate_validity,
        claimed_signing_time: s.signing_time,
        revocation: "not checked (offline validation)".into(),
        timestamp: s.timestamp_time,
        certificate_binding_valid: s.ess_cert_id_match == Some(true),
        binding_required: s.signature_type == underskrift::verify::SignatureType::Pades,
        signer_der: s.signer_cert_der,
    }
}

pub async fn sign(
    bytes: &[u8],
    signer: &dyn CryptoSigner,
    field: &str,
    visible: bool,
) -> Result<Vec<u8>> {
    let (before, existing) = checked_input(bytes, signer, field)?;
    let now = signing_time_now();
    let page = existing.as_ref().map_or(0, |target| target.page);
    let [llx, lly, urx, ury] = existing
        .as_ref()
        .map_or([72., 140., 420., 210.], |target| target.rect);
    let config = visible.then(|| VisibleSignatureConfig {
        page,
        rect: SignatureRect::Absolute { llx, lly, urx, ury },
        layout: SignatureLayout::TextOnly(TextConfig {
            lines: vec![
                TextLine::new("Ashina certificate signature"),
                TextLine::new(SignatureLanguage::English.date(now)),
                TextLine::new(format!("Field: {field}")),
                TextLine::new("Identity and integrity: see signature details"),
            ],
            ..Default::default()
        }),
        background_color: None,
        border: Some(Border::default()),
    });
    let output = PdfSigner::new()
        .options(SigningOptions {
            pdf_signing_time: Some(now),
            existing_field: existing.map(|target| target.id),
            page,
            field_name: field.into(),
            digest_algorithm: signer.digest_algorithm(),
            visible_signature: config,
            reason: Some("MyPDF milestone 0 interoperability proof".into()),
            ..Default::default()
        })
        .sign(bytes, signer)
        .await
        .context("PDF signing failed")?;
    ensure!(
        output.starts_with(bytes),
        "signing rewrote previous document bytes"
    );
    let after = verify(&output, None)?;
    ensure!(
        after.len() == before + 1
            && after.iter().all(|s| s.crypto_valid
                && s.digest_matches
                && s.byte_range_valid
                && s.certificate_binding_valid),
        "signed output failed verification: {after:?}"
    );
    Ok(output)
}

/// The form's empty signature field with this name, if there is one to sign into.
pub fn empty_signature_field(bytes: &[u8], name: &str) -> Option<lopdf::ObjectId> {
    let fields = crate::forms::fields(bytes).ok()?;
    signature_widget(&fields, name)
        .ok()?
        .map(|widget| widget.id)
}

fn signature_widget<'a>(
    fields: &'a [crate::forms::Field],
    name: &str,
) -> Result<Option<&'a crate::forms::Widget>> {
    let mut matches = fields.iter().filter(|f| f.name == name);
    let Some(field) = matches.next() else {
        return Ok(None);
    };
    ensure!(
        matches.next().is_none(),
        "Several form fields share that name"
    );
    let widget = field
        .signable_widget()
        .context("This field cannot accept a signature")?;
    Ok(Some(widget))
}

struct SignatureTarget {
    id: lopdf::ObjectId,
    page: u32,
    // The signing writer expects PDF coordinates, not displayed coordinates.
    rect: [f32; 4],
}

fn checked_input(
    bytes: &[u8],
    signer: &dyn CryptoSigner,
    field: &str,
) -> Result<(usize, Option<SignatureTarget>)> {
    let doc = lopdf::Document::load_mem(bytes)?;
    if let Ok(fields) = crate::forms::fields_in(&doc, bytes)
        && let Some(widget) = signature_widget(&fields, field)?
    {
        crate::identity::check_certificate(signer.certificate_der())?;
        let target = SignatureTarget {
            id: widget.id,
            page: widget.page as u32,
            rect: crate::form_design::rect_of(&doc, doc.get_dictionary(widget.id)?)?,
        };
        return Ok((checked_document(bytes, field, &doc)?, Some(target)));
    }
    ensure!(
        !field.is_empty()
            && field.len() <= 100
            && field
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b)),
        "use a signature field name of 1–100 ASCII letters, digits, underscores or hyphens"
    );
    crate::identity::check_certificate(signer.certificate_der())?;
    for value in doc.objects.values() {
        if let Ok(dict) = value.as_dict()
            && let Ok(name) = dict.get_deref(b"T", &doc).and_then(lopdf::Object::as_str)
        {
            let decoded = if name.starts_with(&[0xfe, 0xff]) {
                String::from_utf16_lossy(
                    &name[2..]
                        .chunks_exact(2)
                        .map(|v| u16::from_be_bytes([v[0], v[1]]))
                        .collect::<Vec<_>>(),
                )
            } else {
                String::from_utf8_lossy(name).into_owned()
            };
            ensure!(
                decoded != field,
                "A form field already uses this name. Choose a new signature field name."
            );
        }
    }
    Ok((checked_document(bytes, field, &doc)?, None))
}
/// Whether the document can take another signature.
fn checked_document(bytes: &[u8], field: &str, doc: &lopdf::Document) -> Result<usize> {
    ensure!(
        !crate::forms::xfa::present(doc),
        crate::forms::xfa::READ_ONLY
    );
    ensure!(
        matches!(
            doc.reference_table.cross_reference_type,
            lopdf::xref::XrefType::CrossReferenceTable
        ),
        "cross-reference-stream inputs fail the current writer's Adobe interoperability gate; use prepare-signing on an unsigned copy first. Existing signed streams must not be rewritten"
    );
    ensure!(
        !doc.is_encrypted(),
        "encrypted-PDF signing needs a later interoperability gate"
    );
    ensure!(doc.get_pages().contains_key(&1), "PDF has no pages");
    // Reject certification constraints until DocMDP policy handling is proved.
    ensure!(
        doc.catalog()?.get(b"Perms").is_err(),
        "Certified PDF signing is not supported yet"
    );
    let prior = underskrift::verify::extractor::extract_signatures(bytes)?;
    ensure!(
        !prior.iter().any(|s| s.field_name == field),
        "signature field name is already used"
    );
    let before = verify(bytes, None)?;
    ensure!(
        before
            .iter()
            .all(|s| s.crypto_valid && s.digest_matches && s.byte_range_valid),
        "existing signature failed integrity checks"
    );
    Ok(before.len())
}

/// How a visible signature box is composed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, serde::Deserialize)]
pub enum AppearanceLayout {
    /// Artwork beside "Digitally signed by", the date and any reason or location.
    #[default]
    ImageAndDetails,
    /// Only the artwork, such as a handwritten signature, on a transparent background.
    ImageOnly,
    /// Only the signing details, in a bordered box.
    DetailsOnly,
}
impl AppearanceLayout {
    /// The smallest signature box, in points, that keeps the appearance legible.
    pub fn minimum_size(self) -> (f32, f32) {
        match self {
            Self::ImageOnly => (24.0, 12.0),
            _ => (120.0, 48.0),
        }
    }

    pub fn minimum_size_for(self, template: SignatureTemplate) -> (f32, f32) {
        if self != Self::ImageOnly && template == SignatureTemplate::Compact {
            (72.0, 26.0)
        } else {
            self.minimum_size()
        }
    }
}

/// What sits behind a visible signature.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, serde::Deserialize)]
pub enum Background {
    /// Use the template's background.
    #[default]
    Auto,
    /// Nothing: the page shows through.
    Clear,
    White,
    /// A soft blue-gray card.
    Tinted,
    /// White with a thin frame.
    Framed,
    /// A user-selected fill and optional frame, stored as exact sRGB bytes.
    Custom {
        fill: [u8; 3],
        frame: Option<[u8; 3]>,
    },
}
impl Background {
    pub const CHOICES: [Background; 4] = [
        Background::Clear,
        Background::White,
        Background::Tinted,
        Background::Framed,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Background::Auto => "Automatic",
            Background::Clear => "None",
            Background::White => "White",
            Background::Tinted => "Soft tint",
            Background::Framed => "Framed",
            Background::Custom { .. } => "Custom color",
        }
    }
    pub fn resolved(self, layout: AppearanceLayout, template: SignatureTemplate) -> Self {
        match self {
            Self::Auto
                if layout == AppearanceLayout::ImageOnly
                    || template != SignatureTemplate::Classic =>
            {
                Self::Clear
            }
            Self::Auto => Self::Framed,
            chosen => chosen,
        }
    }
    /// Fill and frame colors, if any.
    pub fn colors(self) -> Option<([f32; 3], Option<[f32; 3]>)> {
        match self {
            Background::Auto | Background::Clear => None,
            Background::White => Some(([1.0; 3], None)),
            Background::Tinted => Some(([0.925, 0.945, 0.99], None)),
            Background::Framed => Some(([1.0; 3], Some([0.11, 0.43, 0.35]))),
            Background::Custom { fill, frame } => Some((
                fill.map(|c| c as f32 / 255.),
                frame.map(|rgb| rgb.map(|c| c as f32 / 255.)),
            )),
        }
    }
}

/// Composition controls shared by saved signatures and their rendered appearance.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AppearanceTransform {
    /// Clockwise artwork rotation. Details and background remain upright.
    pub rotation: f32,
    /// Draw the artwork over the details instead of beside them.
    pub image_overlay: bool,
    pub image_opacity: f32,
    /// Insets as percentages of the image area: left, top, right, bottom.
    pub image_insets: [f32; 4],
    /// None preserves the padding used by earlier saved designs; otherwise PDF points.
    pub outer_padding: Option<f32>,
    /// Space between the image and details in PDF points; None keeps the legacy split.
    pub image_text_gap: Option<f32>,
    /// Trim the visible signature rectangle around its rendered content and padding.
    pub fit_to_content: bool,
}
impl Default for AppearanceTransform {
    fn default() -> Self {
        Self {
            rotation: 0.,
            image_overlay: false,
            image_opacity: 1.,
            image_insets: [0.; 4],
            outer_padding: None,
            image_text_gap: None,
            fit_to_content: false,
        }
    }
}

/// Text controls are saved with the signature, using family names portable between computers.
#[derive(Clone, Debug, PartialEq, Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SignatureTextStyle {
    pub offset: [f32; 2],
    /// Insets as percentages of the details area: left, top, right, bottom.
    pub insets: [f32; 4],
    pub family: String,
    pub bold: bool,
    pub italic: bool,
    pub size: f32,
    pub color: [f32; 3],
    pub alignment: u8,
}
impl Default for SignatureTextStyle {
    fn default() -> Self {
        Self {
            offset: [0., 0.],
            insets: [0.; 4],
            family: String::new(),
            bold: false,
            italic: false,
            size: 11.,
            color: [0.12, 0.19, 0.18],
            alignment: 0,
        }
    }
}
impl SignatureTextStyle {
    pub fn font(&self) -> Result<std::path::PathBuf> {
        crate::text_style::fonts()
            .iter()
            .find(|f| {
                (self.family.is_empty() || f.family == self.family)
                    && f.bold == self.bold
                    && f.italic == self.italic
            })
            .or_else(|| {
                crate::text_style::fonts()
                    .iter()
                    .find(|f| f.family == self.family)
            })
            .map(|f| f.path.clone())
            .map(Ok)
            .unwrap_or_else(crate::document::default_font)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DesktopSigningRequest {
    pub field: String,
    pub page: usize,
    pub rect: Option<crate::annotations::Box2>,
    pub name: String,
    pub reason: String,
    pub location: String,
    pub artwork: Option<crate::assets::Asset>,
    pub layout: AppearanceLayout,
    pub design: SignatureDesign,
    pub transform: AppearanceTransform,
    pub text_style: SignatureTextStyle,
    /// The signer's name and any labels supplied by the template.
    pub show_name: bool,
    /// The signing date and time.
    pub show_date: bool,
    pub background: Background,
}
impl Default for DesktopSigningRequest {
    fn default() -> Self {
        Self {
            field: format!("MyPDF_{:08x}", rand::random::<u32>()),
            page: 0,
            rect: Some([72.0, 580.0, 390.0, 676.0]),
            name: String::new(),
            reason: String::new(),
            location: String::new(),
            artwork: None,
            layout: AppearanceLayout::default(),
            design: SignatureDesign::default(),
            transform: AppearanceTransform::default(),
            text_style: SignatureTextStyle::default(),
            show_name: true,
            show_date: true,
            background: Background::Auto,
        }
    }
}

impl DesktopSigningRequest {
    pub fn minimum_size(&self) -> (f32, f32) {
        self.layout.minimum_size_for(self.design.template)
    }
}

fn inset([x, y, r, b]: crate::annotations::Box2, edges: [f32; 4]) -> crate::annotations::Box2 {
    let (width, height) = (r - x, b - y);
    [
        x + width * edges[0] / 100.,
        y + height * edges[1] / 100.,
        r - width * edges[2] / 100.,
        b - height * edges[3] / 100.,
    ]
}

/// Preview pixels and their bounds relative to the originally drawn box.
#[derive(Clone, Debug)]
pub struct SignatureAppearance {
    pub png: Vec<u8>,
    pub bounds: [f32; 4],
    // Keep the same composition as PDF objects for the signed appearance. The
    // preview bitmap must never become the final signature's resolution limit.
    pdf: Vec<u8>,
}
impl SignatureAppearance {
    pub fn page_rect(&self, rect: [f32; 4]) -> [f32; 4] {
        appearance_page_rect(self.bounds, rect)
    }
}
pub fn appearance_page_rect(bounds: [f32; 4], rect: [f32; 4]) -> [f32; 4] {
    let (w, h) = (rect[2] - rect[0], rect[3] - rect[1]);
    [
        rect[0] + bounds[0] * w,
        rect[1] + bounds[1] * h,
        rect[0] + bounds[2] * w,
        rect[1] + bounds[3] * h,
    ]
}
pub fn signature_artwork(request: &DesktopSigningRequest) -> Result<Vec<u8>> {
    Ok(signature_appearance(request)?.png)
}

pub fn signature_appearance(request: &DesktopSigningRequest) -> Result<SignatureAppearance> {
    signature_appearance_at(request, signing_time_now())
}

pub fn signature_appearance_at(
    request: &DesktopSigningRequest,
    now: SigningTime,
) -> Result<SignatureAppearance> {
    use crate::annotations::{Annotation, Kind, Style};
    use lopdf::{Document, Object, Stream, dictionary};
    let rect = request
        .rect
        .context("An invisible signature has no appearance")?;
    let (w, h) = (rect[2] - rect[0], rect[3] - rect[1]);
    let (min_w, min_h) = request.minimum_size();
    ensure!(
        w.is_finite()
            && h.is_finite()
            && (min_w..=1500.0).contains(&w)
            && (min_h..=600.0).contains(&h),
        "Draw a signature rectangle at least {min_w} × {min_h} points, up to 1500 × 600"
    );
    ensure!(
        request.name.len() <= 200
            && request.reason.len() <= 1000
            && request.location.len() <= 300
            && request.design.given_name.chars().count() <= 200
            && request.design.family_name.chars().count() <= 200,
        "Signature appearance details are too long"
    );
    ensure!(
        request.transform.rotation.is_finite()
            && request.transform.rotation.abs() <= 360.
            && request.transform.image_opacity.is_finite()
            && (0.0..=1.0).contains(&request.transform.image_opacity),
        "Invalid signature rotation or image opacity"
    );
    ensure!(
        request
            .text_style
            .offset
            .iter()
            .all(|v| v.is_finite() && v.abs() <= 100.)
            && request.text_style.size.is_finite()
            && (1. ..=72.).contains(&request.text_style.size)
            && request
                .text_style
                .color
                .iter()
                .all(|v| v.is_finite() && (0. ..=1.).contains(v))
            && request.text_style.alignment <= 2,
        "Invalid signature text settings"
    );
    for insets in [request.transform.image_insets, request.text_style.insets] {
        ensure!(
            insets
                .iter()
                .all(|v| v.is_finite() && (0. ..=45.).contains(v)),
            "Signature edge spacing must be between 0 and 45 percent"
        );
    }
    ensure!(
        request
            .transform
            .outer_padding
            .is_none_or(|v| v.is_finite() && (0. ..=32.).contains(&v) && 2. * v < w && 2. * v < h),
        "Outer padding must leave room inside the signature box (0–32 pt)"
    );
    ensure!(
        request
            .transform
            .image_text_gap
            .is_none_or(|v| v.is_finite() && (0. ..=48.).contains(&v)),
        "Image–text gap must be between 0 and 48 pt"
    );
    // A small box is laid out larger and scaled down as a whole, like an image,
    // so its details always fit and keep their proportions.
    let k = (160.0 / w).max(64.0 / h).max(1.0);
    let (w, h) = (w * k, h * k);
    let mut doc = Document::with_version("1.7");
    let pages = doc.new_object_id();
    let content = doc.add_object(Stream::new(dictionary! {}, vec![]));
    let page = doc.add_object(dictionary! { "Type" => "Page", "Parent" => pages, "MediaBox" => Object::Array(vec![0.into(), 0.into(), w.into(), h.into()]), "Resources" => dictionary! {}, "Contents" => content });
    doc.objects.insert(
        pages,
        dictionary! { "Type" => "Pages", "Kids" => vec![Object::Reference(page)], "Count" => 1 }
            .into(),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    doc.trailer.set("Root", catalog);
    doc.reference_table.cross_reference_type = lopdf::xref::XrefType::CrossReferenceTable;
    let mut base = vec![];
    doc.save_to(&mut base)?;
    let render_pdf = |bytes: Vec<u8>, transparent: bool| -> Result<Vec<u8>> {
        let pdf = hayro::hayro_syntax::Pdf::new(bytes)
            .map_err(|e| anyhow::anyhow!("Signature appearance: {e:?}"))?;
        let raster = hayro::render(
            &pdf.pages()[0],
            &hayro::RenderCache::new(),
            &crate::render_fonts::settings(),
            &hayro::RenderSettings::default(),
            &hayro::PixmapSettings {
                x_scale: 2.0,
                y_scale: 2.0,
                bg_color: if transparent {
                    hayro::vello_cpu::color::palette::css::TRANSPARENT
                } else {
                    hayro::vello_cpu::color::palette::css::WHITE
                },
            },
        );
        Ok(raster.into_png()?)
    };
    // Fit the rotated artwork in its allotted area without rotating the details
    // or the background. Ink coordinates remain normalized inside this rectangle.
    let rotate_image =
        |mut mark: Annotation, available_w: f32, available_h: f32| -> Result<Annotation> {
            let (sin, cos) = request.transform.rotation.to_radians().sin_cos();
            let [x, y, right, bottom] = mark.rect;
            let (aw, ah) = (right - x, bottom - y);
            let fit = (available_w / (aw * cos.abs() + ah * sin.abs()))
                .min(available_h / (aw * sin.abs() + ah * cos.abs()))
                .min(1.);
            let (cx, cy) = ((x + right) / 2., (y + bottom) / 2.);
            mark.rect = [
                cx - aw * fit / 2.,
                cy - ah * fit / 2.,
                cx + aw * fit / 2.,
                cy + ah * fit / 2.,
            ];
            mark.rotation = request.transform.rotation;
            if matches!(mark.kind, Kind::Text { .. } | Kind::Stamp { .. }) {
                mark.style.font_size = (mark.style.font_size * fit).max(1.);
            }
            fit_text(&base, mark)
        };
    let background = request
        .background
        .resolved(request.layout, request.design.template);
    let transparent = background == Background::Clear;
    let backdrop: Vec<Annotation> = background
        .colors()
        .map(|(fill, frame)| {
            Annotation::new(
                0,
                if frame.is_some() {
                    [1.0, 1.0, w - 1.0, h - 1.0]
                } else {
                    [0.0, 0.0, w, h]
                },
                Kind::Rectangle,
                Style {
                    fill: Some(fill),
                    color: frame.unwrap_or(fill),
                    width: if frame.is_some() { 0.6 } else { 0.1 },
                    ..Default::default()
                },
            )
        })
        .into_iter()
        .collect();
    let render = |marks: Vec<Annotation>, transparent: bool| -> Result<SignatureAppearance> {
        if !request.transform.fit_to_content {
            let mut all = backdrop.clone();
            all.extend(marks);
            let pdf = crate::annotations::export(&base, &all)?;
            return Ok(SignatureAppearance {
                png: render_pdf(pdf.clone(), transparent)?,
                bounds: [0., 0., 1., 1.],
                pdf,
            });
        }
        // Measure only the artwork, never the fill/frame. Keep its page position and
        // scale unchanged when trimming, and use the same bounds in preview and signing.
        let ink_pdf = crate::annotations::export(&base, &marks)?;
        let ink = crate::assets::decode_png(&render_pdf(ink_pdf.clone(), true)?)?.into_rgba8();
        let (pw, ph) = ink.dimensions();
        let mut bounds = [pw, ph, 0, 0];
        for (x, y, pixel) in ink.enumerate_pixels() {
            if pixel[3] > 0 {
                bounds = [
                    bounds[0].min(x),
                    bounds[1].min(y),
                    bounds[2].max(x + 1),
                    bounds[3].max(y + 1),
                ];
            }
        }
        let pad = request.transform.outer_padding.unwrap_or(2.) * k;
        let (px, py) = (
            (pad * pw as f32 / w).ceil() as u32,
            (pad * ph as f32 / h).ceil() as u32,
        );
        if bounds[2] > bounds[0] && bounds[3] > bounds[1] {
            bounds = [
                bounds[0].saturating_sub(px),
                bounds[1].saturating_sub(py),
                bounds[2].saturating_add(px).min(pw),
                bounds[3].saturating_add(py).min(ph),
            ];
        } else {
            bounds = [0, 0, pw, ph];
        }
        let normalized = [
            bounds[0] as f32 / pw as f32,
            bounds[1] as f32 / ph as f32,
            bounds[2] as f32 / pw as f32,
            bounds[3] as f32 / ph as f32,
        ];
        let (image, pdf) = if backdrop.is_empty() {
            (ink, ink_pdf)
        } else {
            let mut all = backdrop.clone();
            for mark in &mut all {
                let edge = if background
                    .colors()
                    .is_some_and(|(_, frame)| frame.is_some())
                {
                    0.5
                } else {
                    0.
                };
                mark.rect = [
                    normalized[0] * w + edge,
                    normalized[1] * h + edge,
                    normalized[2] * w - edge,
                    normalized[3] * h - edge,
                ];
            }
            all.extend(marks);
            let pdf = crate::annotations::export(&base, &all)?;
            let image =
                crate::assets::decode_png(&render_pdf(pdf.clone(), transparent)?)?.into_rgba8();
            (image, pdf)
        };
        let cropped = image::imageops::crop_imm(
            &image,
            bounds[0],
            bounds[1],
            bounds[2] - bounds[0],
            bounds[3] - bounds[1],
        )
        .to_image();
        let mut png = std::io::Cursor::new(vec![]);
        image::DynamicImage::ImageRgba8(cropped).write_to(&mut png, image::ImageFormat::Png)?;
        Ok(SignatureAppearance {
            png: png.into_inner(),
            bounds: normalized,
            pdf,
        })
    };
    let padding = request.transform.outer_padding.map(|p| p * k);
    let artwork = request.artwork.as_ref().filter(|_| {
        request.layout != AppearanceLayout::DetailsOnly
            && (request.layout == AppearanceLayout::ImageOnly
                || request.design.template.uses_artwork())
    });
    let place_artwork = |artwork: &crate::assets::Asset, area, font_padding| {
        artwork.validate()?;
        let [left, top, right, bottom] = inset(area, request.transform.image_insets);
        let (available_w, available_h) = (right - left, bottom - top);
        let aw = available_w.min(available_h * artwork.aspect);
        let ah = aw / artwork.aspect;
        let (x, y) = (
            left + (available_w - aw) / 2.,
            top + (available_h - ah) / 2.,
        );
        let mut style = artwork.style.clone();
        style.opacity *= request.transform.image_opacity;
        if !matches!(artwork.kind, Kind::Image { .. }) {
            style.opacity = style.opacity.max(0.01);
        }
        if matches!(artwork.kind, Kind::Text { .. } | Kind::Stamp { .. }) {
            style.font_size = style.font_size.min((ah - font_padding) / 1.25).max(1.);
        }
        rotate_image(
            Annotation::new(0, [x, y, x + aw, y + ah], artwork.kind.clone(), style),
            available_w,
            available_h,
        )
    };
    let has_details = request.show_name
        || request.show_date
        || !request.reason.trim().is_empty()
        || !request.location.trim().is_empty();
    // With no details to show, the image fills the box on its own.
    if request.layout == AppearanceLayout::ImageOnly || !has_details {
        let artwork = artwork
            .context("Choose what the signature shows: your name, the date, a note or an image")?;
        if request.transform.image_opacity == 0. {
            artwork.validate()?;
            return render(vec![], transparent);
        }
        let p = padding.unwrap_or(2.);
        return render(
            vec![place_artwork(artwork, [p, p, w - p, h - p], 4.)?],
            transparent,
        );
    }
    let artwork = artwork.filter(|_| request.transform.image_opacity > 0.);
    if request.design.template != SignatureTemplate::Classic {
        let marks = templates::compose(request, [w, h], k, artwork, place_artwork, now)?;
        return render(marks, transparent);
    }

    let language = request.design.language;
    let mut lines = vec![];
    if request.show_name {
        let name = request.name.trim();
        lines.push(language.classic_heading(if name.is_empty() {
            language.certificate_holder()
        } else {
            name
        }));
    }
    if request.show_date {
        lines.push(if language == SignatureLanguage::English {
            format!(
                "{} {}",
                now.format("%Y-%m-%d"),
                templates::clock(now, false)
            )
        } else {
            language.date(now)
        });
    }
    lines.extend(
        [&request.reason, &request.location]
            .into_iter()
            .map(|extra| extra.trim())
            .filter(|extra| !extra.is_empty())
            .map(str::to_owned),
    );
    let mut annotations = vec![];
    let mut overlay = None;
    let left = if let Some(artwork) = artwork {
        let p = padding.unwrap_or(8.);
        let custom_spacing = padding.is_some() || request.transform.image_text_gap.is_some();
        let gap = request
            .transform
            .image_text_gap
            .map_or(w * 0.02, |g| g * k)
            .min((w - 2. * p) * 0.5);
        let image_right = if request.transform.image_overlay {
            w - p
        } else if custom_spacing {
            p + (w - 2. * p - gap) * 0.34
        } else {
            w * 0.34
        };
        let image = place_artwork(artwork, [p, p, image_right, h - p], 8.)?;
        if request.transform.image_overlay {
            overlay = Some(image);
            p
        } else {
            annotations.push(image);
            if custom_spacing {
                image_right + gap
            } else {
                w * 0.36
            }
        }
    } else {
        padding.unwrap_or(8.)
    };
    // Move details independently from the image; shrink text only when needed to fit.
    let text_style = &request.text_style;
    let x = (left + w * text_style.offset[0] / 100.).clamp(0., w - 16.);
    let y = (padding.unwrap_or(4.) + h * text_style.offset[1] / 100.).clamp(0., h - 8.);
    let [x, y, right, bottom] = inset(
        [x, y, w - padding.unwrap_or(5.), h - padding.unwrap_or(2.)],
        text_style.insets,
    );
    let width = (right - x).max(1.);
    let height = (bottom - y).max(1.);
    let font = text_style.font()?;
    let mut size = text_style.size;
    let (source, text_height) = loop {
        match crate::signature_art::lettering(
            &lines.join("\n"),
            &font,
            size,
            text_style.color,
            width,
            text_style.alignment,
        ) {
            Ok((source, text_height)) if text_height <= height => break (source, text_height),
            result if size <= 1. => {
                result?;
                anyhow::bail!("Move the text farther inside the signature box");
            }
            _ => size = (size * 0.9).max(1.),
        }
    };
    annotations.push(Annotation::new(
        0,
        [x, y, x + width, y + text_height],
        Kind::Svg {
            source,
            tint: false,
        },
        Style::default(),
    ));
    if let Some(image) = overlay {
        annotations.push(image);
    }
    render(annotations, transparent)
}

/// Paint the composition's annotation appearances into a PDF page, retaining
/// vector lettering/ink and original image samples. Normalize fitted bounds
/// and compensate for the destination page's rotation in vector coordinates.
fn signature_pdf_page(
    appearance: &SignatureAppearance,
    rotation: hayro::hayro_syntax::page::Rotation,
) -> Result<Vec<u8>> {
    use hayro::{hayro_syntax::page::Rotation, kurbo::Affine};
    use lopdf::{Document, Object, Stream, dictionary};
    let mut doc = Document::load_mem(&appearance.pdf)?;
    let page = doc.get_pages()[&1];
    let media = doc.get_dictionary(page)?.get(b"MediaBox")?.as_array()?;
    let (w, h) = (media[2].as_float()?, media[3].as_float()?);
    let [left, top, right, bottom] = appearance.bounds;
    let (cw, ch) = ((right - left) * w, (bottom - top) * h);
    let crop = Affine::translate((-(left * w) as f64, -((1. - bottom) * h) as f64));
    let (turn, width, height) = match rotation {
        Rotation::None => (Affine::IDENTITY, cw, ch),
        Rotation::Horizontal => (Affine::new([0., 1., -1., 0., ch as f64, 0.]), ch, cw),
        Rotation::Flipped => (
            Affine::new([-1., 0., 0., -1., cw as f64, ch as f64]),
            cw,
            ch,
        ),
        Rotation::FlippedHorizontal => (Affine::new([0., -1., 1., 0., 0., cw as f64]), ch, cw),
    };
    crate::nup::flatten_appearances(&mut doc, page)?;
    // Let PDF viewers smoothly resample photographs/scans when scaled or
    // rotated, while retaining the source RGB and alpha samples exactly.
    for object in doc.objects.values_mut() {
        if let Ok(stream) = object.as_stream_mut()
            && stream
                .dict
                .get(b"Subtype")
                .and_then(Object::as_name)
                .is_ok_and(|n| n == b"Image")
        {
            stream.dict.set("Interpolate", true);
        }
    }
    let [a, b, c, d, e, f] = (turn * crop).as_coeffs();
    let mut content = format!("q {a} {b} {c} {d} {e} {f} cm\n").into_bytes();
    content.extend(doc.get_page_content_with_limit(page, crate::viewer::MAX_FILE_BYTES as usize)?);
    content.extend(b"\nQ\n");
    let contents = doc.add_object(Stream::new(dictionary! {}, content));
    let page = doc.get_dictionary_mut(page)?;
    page.set("Contents", contents);
    page.set(
        "MediaBox",
        vec![
            0.into(),
            0.into(),
            Object::Real(width),
            Object::Real(height),
        ],
    );
    doc.prune_objects();
    let mut bytes = vec![];
    doc.save_to(&mut bytes)?;
    Ok(bytes)
}

/// Shrink a text or stamp mark until it fits its box; other marks are kept as they are.
fn fit_text(
    base: &[u8],
    mut mark: crate::annotations::Annotation,
) -> Result<crate::annotations::Annotation> {
    use crate::annotations::Kind;
    if !matches!(mark.kind, Kind::Text { .. } | Kind::Stamp { .. }) {
        return Ok(mark);
    }
    let mut size = mark.style.font_size.max(1.0);
    loop {
        mark.style.font_size = size;
        match crate::annotations::export(base, std::slice::from_ref(&mark)) {
            Ok(_) => return Ok(mark),
            // At one point there is nothing legible left to shrink.
            Err(e) if size <= 1.0 => return Err(e),
            Err(_) => size = (size * 0.9).max(1.0),
        }
    }
}

pub async fn sign_custom(
    bytes: &[u8],
    signer: &dyn CryptoSigner,
    request: &DesktopSigningRequest,
) -> Result<Vec<u8>> {
    use hayro::hayro_interpret::TransformExt;
    let (before, existing) = checked_input(bytes, signer, &request.field)?;
    let now = signing_time_now();
    ensure!(
        request.name.len() <= 200 && request.reason.len() <= 1000 && request.location.len() <= 300,
        "Signature details are too long"
    );
    let pdf = hayro::hayro_syntax::Pdf::new(bytes.to_vec())
        .map_err(|e| anyhow::anyhow!("PDF geometry: {e:?}"))?;
    let page = pdf
        .pages()
        .get(request.page)
        .context("Signature page is missing")?;
    let visible_signature = if let Some(rect) = request.rect {
        let (w, h) = page.render_dimensions();
        ensure!(
            rect.iter().all(|v| v.is_finite())
                && rect[0] >= 0.0
                && rect[1] >= 0.0
                && rect[2] <= w
                && rect[3] <= h,
            "Signature rectangle must fit within the displayed page"
        );
        let appearance = signature_appearance_at(request, now)?;
        let rect = appearance.page_rect(rect);
        let data = signature_pdf_page(&appearance, page.rotation())?;
        let rect = page
            .initial_transform(true)
            .to_kurbo()
            .inverse()
            .transform_rect_bbox(hayro::kurbo::Rect::new(
                rect[0] as f64,
                rect[1] as f64,
                rect[2] as f64,
                rect[3] as f64,
            ));
        Some(VisibleSignatureConfig {
            page: request.page as u32,
            rect: SignatureRect::Absolute {
                llx: rect.x0 as f32,
                lly: rect.y0 as f32,
                urx: rect.x1 as f32,
                ury: rect.y1 as f32,
            },
            layout: SignatureLayout::PdfPage(data),
            background_color: None,
            border: None,
        })
    } else {
        None
    };
    let output = PdfSigner::new()
        .options(SigningOptions {
            pdf_signing_time: Some(now),
            existing_field: existing.map(|target| target.id),
            field_name: request.field.clone(),
            page: request.page as u32,
            digest_algorithm: signer.digest_algorithm(),
            visible_signature,
            reason: (!request.reason.trim().is_empty()).then(|| request.reason.clone()),
            location: (!request.location.trim().is_empty()).then(|| request.location.clone()),
            ..Default::default()
        })
        .sign(bytes, signer)
        .await
        .context("PDF signing failed")?;
    ensure!(
        output.starts_with(bytes),
        "Signing rewrote earlier document bytes"
    );
    let after = verify(&output, None)?;
    ensure!(
        after.len() == before + 1
            && after.iter().all(|s| s.crypto_valid
                && s.digest_matches
                && s.byte_range_valid
                && s.certificate_binding_valid),
        "Signed output failed verification"
    );
    Ok(output)
}

/// Extract exact detached CMS and signed byte ranges for an independent OpenSSL
/// verifier. This does not use the signing library's cryptographic verifier.
pub struct DetachedSignature {
    pub label: String,
    pub cms: Vec<u8>,
    pub signed_bytes: Vec<u8>,
}

pub fn detached_parts(bytes: &[u8]) -> Result<Vec<DetachedSignature>> {
    let doc = lopdf::Document::load_mem(bytes)?;
    let mut parts = Vec::new();
    for o in doc.objects.values() {
        let Ok(d) = o.as_dict() else { continue };
        if !d
            .get(b"Type")
            .and_then(lopdf::Object::as_name)
            .is_ok_and(|s| s == b"Sig")
        {
            continue;
        }
        let range = d.get(b"ByteRange")?.as_array()?;
        ensure!(range.len() == 4, "unsupported ByteRange");
        let offsets: Vec<_> = range
            .iter()
            .map(|v| usize::try_from(v.as_i64()?).context("invalid byte range"))
            .collect::<Result<_>>()?;
        let mut signed = Vec::new();
        for pair in offsets.chunks_exact(2) {
            let end = pair[0]
                .checked_add(pair[1])
                .context("byte range overflow")?;
            signed.extend_from_slice(bytes.get(pair[0]..end).context("byte range exceeds file")?);
        }
        let cms = d.get(b"Contents")?.as_str()?.to_vec();
        parts.push(DetachedSignature {
            label: format!("signature-{}", parts.len() + 1),
            cms,
            signed_bytes: signed,
        });
    }
    Ok(parts)
}
