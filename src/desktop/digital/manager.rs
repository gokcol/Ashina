//! The Signatures window for everyday use: saved signatures (which digital ID
//! signs and how it looks), the digital IDs on this computer, and trusted
//! certificates. Written for people who have never handled a certificate.
use super::*;
use mypdf_milestone0::assets::Asset;
use mypdf_milestone0::signing::{
    Background, SignatureDesign, SignatureLanguage, SignatureTemplate,
};
use std::hash::{Hash, Hasher};

/// A saved signature: the digital ID that signs and how it looks on the page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct SavedSignature {
    pub id: String,
    pub name: String,
    pub identity: Option<DefaultIdentity>,
    /// The name shown on the page; empty uses the name in the certificate.
    pub display_name: String,
    pub show_name: bool,
    pub show_date: bool,
    /// An optional line such as "Approved".
    pub note: String,
    /// A drawn, typed or imported image from the library.
    pub asset_id: Option<String>,
    pub background: Background,
    #[serde(default = "SignatureDesign::classic")]
    pub design: SignatureDesign,
    pub transform: signing::AppearanceTransform,
    pub text_style: signing::SignatureTextStyle,
}
impl Default for SavedSignature {
    fn default() -> Self {
        Self {
            id: format!("{:032x}", rand::random::<u128>()),
            name: "My signature".into(),
            identity: None,
            display_name: String::new(),
            show_name: true,
            show_date: true,
            note: String::new(),
            asset_id: None,
            background: Background::Clear,
            design: SignatureDesign::default(),
            transform: Default::default(),
            text_style: Default::default(),
        }
    }
}
impl SavedSignature {
    /// How the box is composed, or None when it would show nothing.
    pub fn layout(&self) -> Option<AppearanceLayout> {
        layout_for(
            self.design.template,
            self.asset_id.is_some(),
            self.show_name || self.show_date || !self.note.trim().is_empty(),
        )
    }
}

fn layout_for(
    template: SignatureTemplate,
    has_artwork: bool,
    details: bool,
) -> Option<AppearanceLayout> {
    match (template.uses_artwork() && has_artwork, details) {
        (true, true) => Some(AppearanceLayout::ImageAndDetails),
        (true, false) => Some(AppearanceLayout::ImageOnly),
        (false, true) => Some(AppearanceLayout::DetailsOnly),
        (false, false) => None,
    }
}

/// The look of the signature in use, applied to every signing request.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Look {
    pub display_name: String,
    pub show_name: bool,
    pub show_date: bool,
    pub note: String,
    pub background: Background,
    pub design: SignatureDesign,
    pub transform: signing::AppearanceTransform,
    pub text_style: signing::SignatureTextStyle,
}
impl Look {
    pub fn of(signature: &SavedSignature) -> Self {
        Self {
            display_name: signature.display_name.clone(),
            show_name: signature.show_name,
            show_date: signature.show_date,
            note: signature.note.clone(),
            background: signature.background,
            design: signature.design.clone(),
            transform: signature.transform,
            text_style: signature.text_style.clone(),
        }
    }
    /// Apply to a request whose name is the certificate holder's.
    pub fn apply(&self, request: &mut DesktopSigningRequest) {
        if !self.display_name.trim().is_empty() {
            request.name = self.display_name.trim().to_owned();
        }
        request.show_name = self.show_name;
        request.show_date = self.show_date;
        request.background = self.background;
        request.design = self.design.clone();
        request.transform = self.transform;
        request.text_style = self.text_style.clone();
        if request.reason.trim().is_empty() {
            request.reason = self.note.trim().to_owned();
        }
        request.layout = layout_for(
            self.design.template,
            request.artwork.is_some(),
            self.show_name
                || self.show_date
                || !request.reason.trim().is_empty()
                || !request.location.trim().is_empty(),
        )
        .unwrap_or(AppearanceLayout::DetailsOnly);
    }
}

#[derive(Clone)]
pub(super) struct SignaturePreview {
    pub texture: TextureHandle,
    pub bounds: [f32; 4],
}
impl std::ops::Deref for SignaturePreview {
    type Target = TextureHandle;
    fn deref(&self) -> &Self::Target {
        &self.texture
    }
}
pub(super) type PreviewResult = Result<SignaturePreview, String>;

pub(super) struct ManagerState {
    /// Sign > Manage signatures omits unrelated workspace settings.
    pub standalone: bool,
    /// Keep the saved designs separate from the controls for a single design.
    pub editing: bool,
    pub selected: Option<String>,
    ink_selected: Option<String>,
    ink_name: String,
    renaming_ink: bool,
    ink_delete: bool,
    /// Rendered previews by what they show, shared by cards and editors.
    previews: HashMap<u64, PreviewResult>,
    pending: HashSet<u64>,
    queued: std::collections::VecDeque<(
        u64,
        DesktopSigningRequest,
        egui::Context,
        signing::SigningTime,
    )>,
    active: usize,
    last_previews: HashMap<String, SignaturePreview>,
    slot_keys: HashMap<String, u64>,
    tx: mpsc::Sender<(u64, Result<signing::SignatureAppearance, String>)>,
    rx: mpsc::Receiver<(u64, Result<signing::SignatureAppearance, String>)>,
    /// The signature that receives the next image added to the library.
    pub adopt_into: Option<String>,
    /// The "Create my digital ID" form.
    pub new_id: Option<NewId>,
    pub confirm_delete: Option<String>,
    /// Edits to save once no field is being typed in.
    pub dirty: bool,
    /// The signature chosen in the Sign tab.
    pub sign_with: Option<String>,
}
pub(super) struct NewId {
    /// The signature that will sign with the new ID.
    pub signature: Option<String>,
    pub name: String,
    pub email: String,
    pub trust: bool,
}
impl ManagerState {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            standalone: false,
            editing: false,
            selected: None,
            ink_selected: None,
            ink_name: String::new(),
            renaming_ink: false,
            ink_delete: false,
            previews: HashMap::new(),
            pending: HashSet::new(),
            queued: Default::default(),
            active: 0,
            last_previews: HashMap::new(),
            slot_keys: HashMap::new(),
            tx,
            rx,
            adopt_into: None,
            new_id: None,
            confirm_delete: None,
            dirty: false,
            sign_with: None,
        }
    }
    /// Turn finished previews into textures.
    pub fn receive(&mut self, ctx: &egui::Context) {
        for (key, result) in self.rx.try_iter().collect::<Vec<_>>() {
            self.pending.remove(&key);
            self.active = self.active.saturating_sub(1);
            if self.previews.len() > 96 {
                self.previews.clear();
            }
            let texture = result.and_then(|appearance| {
                let image = mypdf_milestone0::assets::decode_png(&appearance.png)
                    .map_err(|e| format!("{e:#}"))?
                    .into_rgba8();
                Ok(SignaturePreview {
                    bounds: appearance.bounds,
                    texture: ctx.load_texture(
                        format!("signature_preview_{key:016x}"),
                        egui::ColorImage::from_rgba_unmultiplied(
                            [image.width() as usize, image.height() as usize],
                            &image,
                        ),
                        egui::TextureOptions::LINEAR,
                    ),
                })
            });
            self.previews.insert(key, texture);
        }
        self.start_previews();
    }
    /// Whether every requested preview has been drawn.
    #[cfg(test)]
    pub fn idle(&self) -> bool {
        self.pending.is_empty()
    }
    #[cfg(test)]
    pub fn drawn(&self) -> usize {
        self.previews.len()
    }
    #[cfg(test)]
    pub fn failures(&self) -> Vec<String> {
        self.previews
            .values()
            .filter_map(|p| p.as_ref().err().cloned())
            .collect()
    }
    /// The preview of `request`, drawn in the background the first time.
    pub fn preview(
        &mut self,
        ctx: &egui::Context,
        request: &DesktopSigningRequest,
    ) -> Option<PreviewResult> {
        let now = signing::signing_time_now();
        self.preview_at(ctx, request, now, request_key(request, now))
    }

    fn preview_at(
        &mut self,
        ctx: &egui::Context,
        request: &DesktopSigningRequest,
        now: signing::SigningTime,
        key: u64,
    ) -> Option<PreviewResult> {
        if request.show_date && request.layout != AppearanceLayout::ImageOnly {
            let until_next_minute = 60_000 - now.timestamp_millis().rem_euclid(60_000);
            ctx.request_repaint_after(std::time::Duration::from_millis(until_next_minute as u64));
        }
        if let Some(found) = self.previews.get(&key) {
            return Some(found.clone());
        }
        if self.pending.insert(key) {
            if self.queued.len() >= 96
                && let Some((old, ..)) = self.queued.pop_front()
            {
                self.pending.remove(&old);
            }
            self.queued
                .push_back((key, request.clone(), ctx.clone(), now));
            self.start_previews();
        }
        None
    }
    fn start_previews(&mut self) {
        while self.active < 2 {
            let Some((key, request, wake, now)) = self.queued.pop_front() else {
                break;
            };
            self.active += 1;
            let tx = self.tx.clone();
            std::thread::spawn(move || {
                let result =
                    std::panic::catch_unwind(|| signing::signature_appearance_at(&request, now))
                        .map_err(|_| "The preview could not be drawn.".to_string())
                        .and_then(|r| r.map_err(|e| format!("{e:#}")));
                let _ = tx.send((key, result));
                wake.request_repaint();
            });
        }
    }
    pub fn preview_for(
        &mut self,
        ctx: &egui::Context,
        slot: &str,
        request: &DesktopSigningRequest,
    ) -> Option<PreviewResult> {
        let now = signing::signing_time_now();
        let key = request_key(request, now);
        if let Some(old) = self.slot_keys.insert(slot.into(), key)
            && old != key
            && let Some(i) = self.queued.iter().position(|(k, ..)| *k == old)
        {
            self.queued.remove(i);
            self.pending.remove(&old);
        }
        if self.slot_keys.len() > 128 {
            self.slot_keys.retain(|k, _| k == slot);
            self.last_previews.retain(|k, _| k == slot);
        }
        match self.preview_at(ctx, request, now, key) {
            Some(Ok(texture)) => {
                self.last_previews.insert(slot.into(), texture.clone());
                Some(Ok(texture))
            }
            Some(Err(error)) => Some(Err(error)),
            None => self.last_previews.get(slot).cloned().map(Ok),
        }
    }
}

/// What a preview depends on.
fn request_key(request: &DesktopSigningRequest, now: signing::SigningTime) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    request.name.hash(&mut h);
    request.reason.hash(&mut h);
    request.location.hash(&mut h);
    request.show_name.hash(&mut h);
    request.show_date.hash(&mut h);
    request.design.hash(&mut h);
    if request.show_date && request.layout != AppearanceLayout::ImageOnly {
        (
            now.timestamp().div_euclid(60),
            now.offset().local_minus_utc(),
        )
            .hash(&mut h);
    }
    serde_json::to_string(&request.text_style)
        .unwrap_or_default()
        .hash(&mut h);
    serde_json::to_string(&request.transform)
        .unwrap_or_default()
        .hash(&mut h);
    format!("{:?}{:?}", request.background, request.layout).hash(&mut h);
    request
        .artwork
        .as_ref()
        .map(|a| (&a.id, a.aspect.to_bits()))
        .hash(&mut h);
    request
        .rect
        // Ignore fractional rounding noise when moving a box without resizing it.
        .map(|r| [(r[2] - r[0]), (r[3] - r[1])].map(|n| (n * 1000.).round() as i64))
        .hash(&mut h);
    h.finish()
}

/// A box of a sensible size for showing a signature on its own.
fn sample_rect(
    layout: AppearanceLayout,
    artwork: Option<&Asset>,
    template: SignatureTemplate,
) -> [f32; 4] {
    match layout {
        AppearanceLayout::ImageOnly => {
            let aspect = artwork.map_or(3., |a| a.aspect);
            [0., 0., 220., (220. / aspect).clamp(24., 110.)]
        }
        _ => match template {
            SignatureTemplate::Compact => [0., 0., 150., 42.],
            SignatureTemplate::Ink => [0., 0., 210., 92.],
            _ => [0., 0., 300., 90.],
        },
    }
}

/// Where a digital ID lives, in plain words.
pub(super) fn place(entry: &Entry) -> String {
    match &entry.source {
        Source::Keychain { .. } if entry.token => "Smart card or USB token".into(),
        Source::Keychain { path: None, .. } => "Keychain on this Mac".into(),
        Source::Keychain { .. } => "Other keychain".into(),
        Source::WindowsStore { .. } if entry.token => "Smart card or USB token".into(),
        Source::WindowsStore { .. } => "Windows certificate store".into(),
        Source::File { alias, .. } => format!("File {alias}"),
        Source::Certificate => "Certificate only".into(),
    }
}

struct IdentityChoice {
    reference: DefaultIdentity,
    title: String,
    detail: String,
    tooltip: String,
}
impl IdentityChoice {
    fn new(entry: &Entry) -> Self {
        let validity = expiry(&entry.der).map_or_else(
            || format!("Valid until {}", entry.info.not_after),
            |(days, date)| {
                format!(
                    "{} {date}",
                    if days < 0 { "Expired" } else { "Valid until" }
                )
            },
        );
        let purpose = if entry.purpose().other_purpose() {
            format!(" · {}", entry.purpose().label())
        } else {
            String::new()
        };
        let source_detail = match &entry.source {
            Source::File { path, .. } => format!("\nFile: {}", path.display()),
            Source::Keychain {
                path: Some(path), ..
            } => format!("\nKeychain: {}", path.display()),
            _ => String::new(),
        };
        Self {
            reference: entry.reference(),
            title: entry.selection_name(),
            detail: format!("{} · {validity}{purpose}", place(entry)),
            tooltip: format!("{}{source_detail}", entry.label()),
        }
    }
}

/// Days until the certificate expires, and the date it does.
fn expiry(der: &[u8]) -> Option<(i64, String)> {
    let (_, certificate) = x509_parser::parse_x509_certificate(der).ok()?;
    let at = certificate.validity().not_after.timestamp();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs() as i64;
    let date = time::OffsetDateTime::from_unix_timestamp(at).ok()?;
    let month = date.month().to_string();
    Some((
        (at - now).div_euclid(86_400),
        format!(
            "{} {} {}",
            date.day(),
            &month[..3.min(month.len())],
            date.year()
        ),
    ))
}

/// A digital ID's state, as a short phrase and its tone.
pub(super) fn status(entry: &Entry) -> (String, ui::Tone) {
    if matches!(entry.source, Source::Certificate) {
        return ("Can check signatures, cannot sign".into(), ui::Tone::Info);
    }
    match expiry(&entry.der) {
        Some((days, date)) if days < 0 => (format!("Expired on {date}"), ui::Tone::Danger),
        _ if !entry.eligible => ("Not available right now".into(), ui::Tone::Warning),
        _ if entry.purpose().other_purpose() => (
            format!(
                "{} · choose a document ID for PDFs",
                entry.purpose().label()
            ),
            ui::Tone::Warning,
        ),
        Some((days, date)) if days <= 30 => {
            (format!("Ready · expires soon ({date})"), ui::Tone::Warning)
        }
        Some((_, date)) => (format!("Ready · valid until {date}"), ui::Tone::Success),
        None => ("Ready".into(), ui::Tone::Success),
    }
}

/// Explicit spacing overrides the legacy layout only when the user changes it.
fn spacing_control(ui: &mut egui::Ui, label: &str, value: &mut Option<f32>, max: f32) {
    ui.push_id(label, |ui| {
        ui.horizontal(|ui| {
            ui.add_sized(vec2(110., 24.), egui::Label::new(label));
            ui.spacing_mut().slider_width = (ui.available_width() - 90.).clamp(30., 100.);
            let mut points = value.unwrap_or(8.);
            if ui::numeric_slider(
                ui,
                egui::Slider::new(&mut points, 0. ..=max).show_value(false),
            )
            .on_hover_text(format!("{label} in PDF points; 0 removes this spacing"))
            .changed()
            {
                *value = Some(points);
            }
            egui::ComboBox::from_id_salt("presets")
                .width(76.)
                .selected_text(value.map_or_else(|| "Automatic".into(), |v| format!("{v:.1} pt")))
                .show_ui(ui, |ui| {
                    ui.selectable_value(value, None, "Automatic (original layout)");
                    for v in [0., 2., 4., 6., 8., 12., 16., 24., 32., 48.] {
                        if v <= max {
                            ui.selectable_value(value, Some(v), format!("{v} pt"));
                        }
                    }
                    ui.separator();
                    if ui::numeric_value(
                        ui,
                        egui::DragValue::new(&mut points)
                            .range(0. ..=max)
                            .speed(0.25)
                            .suffix(" pt"),
                    )
                    .changed()
                    {
                        *value = Some(points);
                    }
                });
        });
    });
}

/// Four independent inside edges, stored as percentages so resizing keeps the composition.
fn edge_spacing(ui: &mut egui::Ui, id: &str, edges: &mut [f32; 4]) {
    ui.push_id(id, |ui| {
        let slider_width = ((ui.available_width() - 12.) / 2. - 120.).clamp(24., 64.);
        egui::Grid::new("edges")
            .num_columns(2)
            .spacing(vec2(12., 4.))
            .show(ui, |ui| {
                for (index, label) in [(0, "Left"), (2, "Right"), (1, "Top"), (3, "Bottom")] {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.;
                        ui.spacing_mut().slider_width = slider_width;
                        ui.add_sized(vec2(42., 24.), egui::Label::new(label));
                        ui::numeric_slider(
                            ui,
                            egui::Slider::new(&mut edges[index], 0. ..=45.).show_value(false),
                        )
                        .on_hover_text(format!("{label} edge spacing"));
                        egui::ComboBox::from_id_salt(index)
                            .width(56.)
                            .selected_text(format!("{:.1}%", edges[index]))
                            .show_ui(ui, |ui| {
                                for value in [0., 2., 5., 10., 15., 20., 25., 30., 40., 45.] {
                                    ui.selectable_value(
                                        &mut edges[index],
                                        value,
                                        format!("{value}%"),
                                    );
                                }
                                ui.separator();
                                ui.horizontal(|ui| {
                                    ui.label("Exact");
                                    ui::numeric_value(
                                        ui,
                                        egui::DragValue::new(&mut edges[index])
                                            .range(0. ..=45.)
                                            .speed(0.25)
                                            .suffix("%"),
                                    );
                                });
                            });
                    });
                    if index == 2 || index == 3 {
                        ui.end_row();
                    }
                }
            });
    });
}

/// Paint a preview texture inside `rect`, keeping its proportions.
pub(super) fn paint_preview(
    ui: &egui::Ui,
    rect: Rect,
    preview: Option<&PreviewResult>,
    clear: bool,
) {
    let painter = ui.painter();
    if clear {
        checkerboard(painter, rect);
    } else {
        // Signatures sit on white paper in both themes.
        painter.rect_filled(rect, 5, Color32::WHITE);
    }
    match preview {
        Some(Ok(texture)) => {
            let size = texture.size_vec2();
            let scale = (rect.width() / size.x).min(rect.height() / size.y);
            let image = Rect::from_center_size(rect.center(), size * scale);
            painter.image(
                texture.id(),
                image,
                Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                Color32::WHITE,
            );
        }
        Some(Err(_)) => {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Nothing to show yet",
                FontId::proportional(11.),
                Color32::from_gray(120),
            );
        }
        None => {
            let spinner = Rect::from_center_size(rect.center(), vec2(16., 16.));
            egui::Spinner::new()
                .color(Color32::from_gray(150))
                .paint_at(ui, spinner);
        }
    }
}

/// A saved signature as a card: its preview, its name and the Quick Sign star.
pub(super) fn signature_card(
    ui: &mut egui::Ui,
    signature: &SavedSignature,
    preview: Option<&PreviewResult>,
    default: bool,
    selected: bool,
    ready: bool,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(148., 104.), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::Button,
            true,
            selected,
            signature.name.as_str(),
        )
    });
    let painter = ui.painter();
    painter.rect(
        rect,
        11,
        if selected {
            theme::accent_soft()
        } else {
            theme::surface()
        },
        Stroke::new(
            if selected { 2. } else { 1. },
            if selected {
                theme::accent()
            } else if response.hovered() {
                theme::accent_line()
            } else {
                theme::line()
            },
        ),
        egui::StrokeKind::Inside,
    );
    let art = Rect::from_min_max(
        rect.min + vec2(10., 10.),
        pos2(rect.max.x - 10., rect.min.y + 70.),
    );
    paint_preview(ui, art, preview, signature.background == Background::Clear);
    let mut left = rect.left() + 12.;
    let baseline = rect.bottom() - 18.;
    if default {
        let star = Rect::from_center_size(pos2(left + 7., baseline), vec2(14., 14.));
        ui::draw_icon(ui.painter(), star, Icon::Star, theme::warning());
        left += 18.;
    }
    let right = if ready {
        rect.right() - 10.
    } else {
        let warn = Rect::from_center_size(pos2(rect.right() - 17., baseline), vec2(14., 14.));
        ui::draw_icon(ui.painter(), warn, Icon::Warning, theme::warning());
        rect.right() - 28.
    };
    let mut job = egui::text::LayoutJob::single_section(
        signature.name.clone(),
        egui::TextFormat::simple(ui::strong(ui, 12.5), theme::ink()),
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width((right - left).max(20.));
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(
        pos2(left, baseline - galley.size().y / 2.),
        galley,
        theme::ink(),
    );
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            11,
            Stroke::new(2.5, theme::accent()),
            egui::StrokeKind::Inside,
        );
    }
    let hint = match (default, ready) {
        (true, true) => "Quick Sign uses this signature",
        (_, false) => "Choose a digital ID for this signature",
        _ => "Edit this signature",
    };
    response
        .on_hover_text(hint)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn first_signature_card(
    ui: &mut egui::Ui,
    icon: Icon,
    title: &str,
    description: &str,
    hint: &str,
    button: &str,
) -> bool {
    egui::Frame::new()
        .fill(theme::home_card())
        .stroke(Stroke::new(1., theme::line()))
        .corner_radius(14)
        .inner_margin(18)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical_centered(|ui| {
                if ui.ctx().content_rect().height() >= 600. {
                    let (rect, _) = ui.allocate_exact_size(vec2(46., 46.), egui::Sense::hover());
                    ui.painter()
                        .circle_filled(rect.center(), 23., theme::accent_soft());
                    ui::draw_icon(ui.painter(), rect.shrink(11.), icon, theme::accent());
                    ui.add_space(4.);
                }
                ui::title(ui, title, 17.);
                ui.label(RichText::new(description).size(13.));
                ui.add_space(6.);
                let clicked = ui
                    .add(ActionButton::new(Icon::Plus, button).primary())
                    .clicked();
                ui.add_space(4.);
                ui.label(RichText::new(hint).color(theme::muted()).size(12.));
                clicked
            })
            .inner
        })
        .inner
}

fn default_badge(ui: &mut egui::Ui, label: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(16., 16.), egui::Sense::hover());
    ui::draw_icon(ui.painter(), rect, Icon::Star, theme::warning());
    ui.label(RichText::new(label).font(ui::strong(ui, 12.5)));
}

/// The dashed card that adds a signature.
fn new_card(ui: &mut egui::Ui, size: egui::Vec2, label: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    let color = if response.hovered() {
        theme::accent()
    } else {
        theme::muted()
    };
    if response.hovered() {
        ui.painter().rect_filled(rect, 11, theme::accent_soft());
    }
    ui::dashed_rect(ui.painter(), rect.shrink(1.), color);
    let icon = Rect::from_center_size(rect.center() - vec2(0., 12.), vec2(22., 22.));
    ui::draw_icon(ui.painter(), icon, Icon::Plus, color);
    ui.painter().text(
        rect.center() + vec2(0., 16.),
        egui::Align2::CENTER_CENTER,
        label,
        ui::strong(ui, 12.),
        color,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A background choice drawn as a small swatch.
fn background_tile(ui: &mut egui::Ui, background: Background, selected: bool) -> egui::Response {
    let custom = matches!(background, Background::Tinted | Background::Custom { .. });
    let label = if custom {
        "Custom color"
    } else {
        background.label()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(92., 70.), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, ui.is_enabled(), selected, label)
    });
    ui.painter().rect(
        rect,
        10,
        if selected {
            theme::accent_soft()
        } else {
            theme::surface()
        },
        Stroke::new(
            if selected { 2. } else { 1. },
            if selected {
                theme::accent()
            } else if response.hovered() {
                theme::accent_line()
            } else {
                theme::line()
            },
        ),
        egui::StrokeKind::Inside,
    );
    let swatch = Rect::from_min_max(
        rect.min + vec2(14., 10.),
        pos2(rect.max.x - 14., rect.min.y + 44.),
    );
    let rgb = |c: [f32; 3]| {
        Color32::from_rgb(
            (c[0] * 255.) as u8,
            (c[1] * 255.) as u8,
            (c[2] * 255.) as u8,
        )
    };
    match background.colors() {
        None => checkerboard(ui.painter(), swatch),
        Some((fill, frame)) => {
            ui.painter().rect_filled(swatch, 4, rgb(fill));
            match frame {
                Some(frame) => ui.painter().rect_stroke(
                    swatch.shrink(3.),
                    2,
                    Stroke::new(1.2, rgb(frame)),
                    egui::StrokeKind::Inside,
                ),
                None => ui.painter().rect_stroke(
                    swatch,
                    4,
                    Stroke::new(1., theme::line()),
                    egui::StrokeKind::Inside,
                ),
            };
        }
    }
    // A hint of handwriting on the swatch.
    let ink = Color32::from_rgb(28, 46, 120);
    let points: Vec<egui::Pos2> = (0..=16)
        .map(|i| {
            let t = i as f32 / 16.;
            pos2(
                swatch.left() + 12. + t * (swatch.width() - 24.),
                swatch.center().y + (t * 14.).sin() * 5. * (1. - t * 0.4),
            )
        })
        .collect();
    ui.painter()
        .add(egui::Shape::line(points, Stroke::new(1.4, ink)));
    if custom {
        ui::paint_color_picker(
            ui,
            Rect::from_center_size(pos2(rect.right() - 13., rect.top() + 13.), vec2(22., 22.)),
            rgb(background.colors().unwrap().0),
        );
    }
    ui.painter().text(
        pos2(rect.center().x, rect.bottom() - 13.),
        egui::Align2::CENTER_CENTER,
        label,
        FontId::proportional(11.5),
        if selected {
            theme::accent()
        } else {
            theme::ink()
        },
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn background_choices(ui: &mut egui::Ui, current: &mut Background) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8., 8.);
        for preset in Background::CHOICES {
            let background =
                if preset == Background::Tinted && matches!(current, Background::Custom { .. }) {
                    *current
                } else {
                    preset
                };
            let response = background_tile(ui, background, *current == background);
            if response.clicked() {
                *current = background;
                ui::reset_color_picker(ui, response.id.with("fill_hex"));
                ui::reset_color_picker(ui, response.id.with("frame_hex"));
            }
            if preset == Background::Tinted {
                egui::Popup::from_toggle_button_response(&response)
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                    .show(|ui| {
                        let (fill, frame) = current.colors().unwrap_or(([1.; 3], None));
                        let bytes = |rgb: [f32; 3]| rgb.map(|c| (c * 255.).round() as u8);
                        let channel = response.id.with("frame_channel");
                        let mut edit_frame =
                            ui.data(|d| d.get_temp::<bool>(channel)).unwrap_or(false);
                        let mut framed = frame.is_some();
                        let mut changed = false;
                        ui.horizontal(|ui| {
                            ui.selectable_value(&mut edit_frame, false, "Fill");
                            if ui
                                .selectable_value(&mut edit_frame, true, "Frame")
                                .clicked()
                                && !framed
                            {
                                framed = true;
                                changed = true;
                            }
                        });
                        let mut fill = bytes(fill);
                        let mut frame_color = bytes(frame.unwrap_or([0.11, 0.43, 0.35]));
                        let [r, g, b] = if edit_frame { frame_color } else { fill };
                        let mut color = Color32::from_rgb(r, g, b);
                        if ui::color_picker_contents(
                            ui,
                            &mut color,
                            if edit_frame {
                                "Frame color"
                            } else {
                                "Background color"
                            },
                            response
                                .id
                                .with(if edit_frame { "frame_hex" } else { "fill_hex" }),
                        ) {
                            let bytes = [color.r(), color.g(), color.b()];
                            if edit_frame {
                                frame_color = bytes;
                            } else {
                                fill = bytes;
                            }
                            changed = true;
                        }
                        if ui.checkbox(&mut framed, "Show frame").changed() {
                            changed = true;
                        }
                        ui.data_mut(|d| d.insert_temp(channel, edit_frame));
                        if changed {
                            *current = Background::Custom {
                                fill,
                                frame: framed.then_some(frame_color),
                            };
                        }
                    });
            }
        }
    });
}

/// The "no image" choice beside the library images.
fn no_image_card(ui: &mut egui::Ui, selected: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(112., 78.), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, "No image")
    });
    ui.painter().rect(
        rect,
        10,
        if selected {
            theme::accent_soft()
        } else {
            theme::surface()
        },
        Stroke::new(
            if selected { 2. } else { 1. },
            if selected {
                theme::accent()
            } else if response.hovered() {
                theme::accent_line()
            } else {
                theme::line()
            },
        ),
        egui::StrokeKind::Inside,
    );
    let icon = Rect::from_center_size(rect.center() - vec2(0., 8.), vec2(20., 20.));
    ui::draw_icon(ui.painter(), icon, Icon::Close, theme::muted());
    ui.painter().text(
        pos2(rect.center().x, rect.bottom() - 16.),
        egui::Align2::CENTER_CENTER,
        "No image",
        FontId::proportional(11.),
        theme::muted(),
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

/// A text field that reports whether it has focus.
fn text_field(ui: &mut egui::Ui, value: &mut String, hint: &str, limit: usize) -> egui::Response {
    ui.add(
        egui::TextEdit::singleline(value)
            .margin(ui::FIELD_MARGIN)
            .desired_width(f32::INFINITY)
            .hint_text(hint)
            .char_limit(limit),
    )
}

/// Returns true when a different template was selected.
pub(super) fn design_choices(
    ui: &mut egui::Ui,
    design: &mut SignatureDesign,
    background: &mut Background,
    transform: &mut signing::AppearanceTransform,
    text_style: &mut signing::SignatureTextStyle,
) -> bool {
    let previous = design.template;
    ui.horizontal_wrapped(|ui| {
        ui::field(ui, "Template", |ui| {
            egui::ComboBox::from_id_salt("signature_template")
                .width(126.)
                .selected_text(design.template.label())
                .show_ui(ui, |ui| {
                    for template in SignatureTemplate::CHOICES {
                        ui.selectable_value(&mut design.template, template, template.label());
                    }
                    ui.separator();
                    ui.selectable_value(
                        &mut design.template,
                        SignatureTemplate::Classic,
                        "Classic",
                    );
                });
        });
        ui::field(ui, "Language", |ui| {
            egui::ComboBox::from_id_salt("signature_language")
                .width(105.)
                .selected_text(design.language.label())
                .show_ui(ui, |ui| {
                    for language in SignatureLanguage::CHOICES {
                        ui.selectable_value(&mut design.language, language, language.label());
                    }
                });
        });
    });
    let changed = design.template != previous;
    if changed && design.template != SignatureTemplate::Classic {
        *background = Background::Clear;
        transform.image_overlay = false;
        text_style.alignment = u8::from(design.template == SignatureTemplate::Ink);
    }
    changed
}

pub(super) fn name_field_controls(
    ui: &mut egui::Ui,
    design: &mut SignatureDesign,
    name: &str,
) -> bool {
    if design.template != SignatureTemplate::NameFields {
        return false;
    }
    let automatic = SignatureDesign::default();
    let (given, family) = automatic.name_fields(name);
    let first = ui::field(ui, "Given name", |ui| {
        text_field(ui, &mut design.given_name, given, 200)
    });
    let last = ui::field(ui, "Family name", |ui| {
        text_field(ui, &mut design.family_name, family, 200)
    });
    first.has_focus() || last.has_focus()
}

impl DigitalState {
    pub(in crate::desktop) fn open_settings(&mut self, standalone: bool) {
        self.save_if_dirty();
        self.open = true;
        self.panel = Panel::Ink;
        self.manager.standalone = standalone;
        self.manager.editing = false;
        self.manager.renaming_ink = false;
        // The last PDF placement can still have a rectangle. It must never
        // turn a new settings visit into an on-page signing session.
        self.document = None;
        self.request.rect = None;
        self.target_field = None;
        self.exact = false;
        self.message.clear();
    }

    pub(super) fn editing_signature(&self) -> bool {
        self.panel == Panel::Signatures && self.manager.editing && !self.signatures.is_empty()
    }

    pub(super) fn signature_navigation(&mut self, ui: &mut egui::Ui) {
        if matches!(self.panel, Panel::Identities | Panel::Trusted) {
            ui.horizontal(|ui| {
                if ui
                    .add(ActionButton::new(Icon::Left, "Back to signatures"))
                    .clicked()
                {
                    self.panel = Panel::Signatures;
                }
                ui.label(
                    RichText::new(if self.panel == Panel::Trusted {
                        "Trusted certificates"
                    } else {
                        "Digital IDs"
                    })
                    .font(ui::bold(ui, 16.)),
                );
            });
            return;
        }
        let choices = [
            (
                Panel::Ink,
                Icon::Pen,
                "Ink signatures",
                "Draw, type or use an image",
            ),
            (
                Panel::Signatures,
                Icon::Shield,
                "Digital signatures",
                "Sign with a certificate",
            ),
        ];
        let selected = usize::from(self.panel == Panel::Signatures);
        if ui.available_width() < 580. || ui.ctx().content_rect().height() < 560. {
            if let Some(i) = ui::settings_tabs(
                ui,
                &choices.map(|(_, icon, label, _)| (icon, label)),
                selected,
                false,
            ) {
                self.panel = choices[i].0;
            }
            return;
        }
        ui.horizontal(|ui| {
            let width = (ui.available_width() - ui.spacing().item_spacing.x) * 0.5;
            for (i, (panel, icon, title, hint)) in choices.into_iter().enumerate() {
                let active = i == selected;
                let (rect, response) =
                    ui.allocate_exact_size(vec2(width, 68.), egui::Sense::click());
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::Button,
                        ui.is_enabled(),
                        active,
                        title,
                    )
                });
                let hover = response.hovered() || response.has_focus();
                let p = ui.painter();
                p.rect(
                    rect,
                    12,
                    if active {
                        theme::accent_soft()
                    } else if hover {
                        theme::hover()
                    } else {
                        theme::home_card()
                    },
                    Stroke::new(
                        if active || hover { 1.5 } else { 1. },
                        if active || hover {
                            theme::accent()
                        } else {
                            theme::line()
                        },
                    ),
                    egui::StrokeKind::Inside,
                );
                let badge = Rect::from_center_size(
                    pos2(rect.left() + 32., rect.center().y),
                    vec2(36., 36.),
                );
                p.rect_filled(
                    badge,
                    10,
                    if active {
                        theme::accent()
                    } else {
                        theme::raised()
                    },
                );
                ui::draw_icon(
                    p,
                    badge.shrink(8.),
                    icon,
                    if active {
                        theme::on_accent()
                    } else {
                        theme::muted()
                    },
                );
                let start = pos2(rect.left() + 62., rect.center().y);
                p.text(
                    start - vec2(0., 10.),
                    egui::Align2::LEFT_CENTER,
                    title,
                    ui::bold(ui, 14.),
                    if active {
                        theme::accent()
                    } else {
                        theme::ink()
                    },
                );
                p.text(
                    start + vec2(0., 10.),
                    egui::Align2::LEFT_CENTER,
                    hint,
                    FontId::proportional(12.),
                    theme::muted(),
                );
                if response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    self.panel = panel;
                }
            }
        });
        ui.add_space(6.);
    }

    pub(super) fn back_to_library(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui
                .add(ActionButton::new(Icon::Left, "Back to signatures"))
                .clicked()
            {
                self.save_if_dirty();
                self.manager.editing = false;
            }
            if let Some(signature) = self
                .manager
                .selected
                .as_deref()
                .and_then(|id| self.signature(id))
            {
                ui.separator();
                ui.add(
                    egui::Label::new(RichText::new(&signature.name).font(ui::bold(ui, 14.)))
                        .truncate(),
                );
            }
        });
    }

    /// The digital ID a signature signs with, if it is available now.
    pub(super) fn signer_of(&self, signature: &SavedSignature) -> Option<&Entry> {
        let reference = signature.identity.as_ref()?;
        self.entries
            .iter()
            .find(|e| e.eligible && e.reference() == *reference)
    }
    /// Digital IDs that can sign.
    pub(super) fn signing_entries(&self) -> impl Iterator<Item = &Entry> {
        // Keep unrelated certificate purposes available for explicit inspection
        // and selection, but never put them ahead of ordinary signing IDs.
        let available = |e: &&Entry| e.eligible && !matches!(e.source, Source::Certificate);
        self.entries
            .iter()
            .filter(available)
            .filter(|e| !e.purpose().other_purpose())
            .chain(
                self.entries
                    .iter()
                    .filter(available)
                    .filter(|e| e.purpose().other_purpose()),
            )
    }
    pub(super) fn signature(&self, id: &str) -> Option<&SavedSignature> {
        self.signatures.iter().find(|s| s.id == id)
    }
    /// The request that draws `signature` on its own, as a preview.
    pub(super) fn signature_request(
        &self,
        signature: &SavedSignature,
        assets: &[Asset],
    ) -> DesktopSigningRequest {
        let artwork = signature
            .asset_id
            .as_ref()
            .and_then(|id| assets.iter().find(|a| &a.id == id))
            .cloned();
        let mut shown = signature.clone();
        if artwork.is_none() {
            shown.asset_id = None;
        }
        let layout = shown.layout().unwrap_or(AppearanceLayout::DetailsOnly);
        let mut request = DesktopSigningRequest {
            rect: Some(sample_rect(
                layout,
                artwork.as_ref(),
                signature.design.template,
            )),
            name: self
                .signer_of(signature)
                .map_or_else(|| "Your Name".to_owned(), Entry::signer_name),
            artwork,
            layout,
            ..Default::default()
        };
        Look::of(signature).apply(&mut request);
        request
    }
    /// A name for a new signature that no other signature uses.
    fn fresh_name(&self, base: &str) -> String {
        (1..)
            .map(|n| {
                if n == 1 {
                    base.to_owned()
                } else {
                    format!("{base} {n}")
                }
            })
            .find(|name| !self.signatures.iter().any(|s| &s.name == name))
            .unwrap()
    }
    /// Add a signature that signs with `identity`, or with the ID most likely
    /// meant: the Quick Sign one, or the only one there is. Returns its id.
    pub(super) fn add_signature(&mut self, identity: Option<DefaultIdentity>) -> String {
        let identity = identity
            .or_else(|| {
                self.default_signature()
                    .filter(|s| self.signer_of(s).is_some())
                    .and_then(|s| s.identity.clone())
            })
            .or_else(|| {
                let mut ids = self.signing_entries();
                match (ids.next(), ids.next()) {
                    (Some(only), None) if !only.purpose().other_purpose() => Some(only.reference()),
                    _ => None,
                }
            });
        let signature = SavedSignature {
            name: self.fresh_name("My signature"),
            identity,
            ..Default::default()
        };
        let id = signature.id.clone();
        self.signatures.push(signature);
        if self.default_signature().is_none() {
            self.default_signature = Some(id.clone());
        }
        self.manager.selected = Some(id.clone());
        self.manager.editing = true;
        self.commit_signatures();
        id
    }
    /// Make a signature the one Quick Sign uses.
    pub(super) fn make_default(&mut self, id: &str) {
        if self.signature(id).is_some() {
            self.default_signature = Some(id.to_owned());
            self.commit_signatures();
        }
    }
    pub(super) fn delete_signature(&mut self, id: &str) {
        self.signatures.retain(|s| s.id != id);
        if self.default_signature.as_deref() == Some(id) {
            // Quick Sign keeps working with the next signature.
            self.default_signature = self.signatures.first().map(|s| s.id.clone());
        }
        if self
            .manager
            .selected
            .as_ref()
            .is_none_or(|selected| self.signature(selected).is_none())
        {
            self.manager.selected = self
                .default_signature
                .clone()
                .filter(|selected| self.signature(selected).is_some())
                .or_else(|| self.signatures.first().map(|s| s.id.clone()));
        }
        self.manager.confirm_delete = None;
        self.manager.editing = false;
        if self.manager.sign_with.as_deref() == Some(id) {
            self.manager.sign_with = None;
        }
        self.commit_signatures();
    }
    fn duplicate_signature(&mut self, id: &str) {
        let Some(original) = self.signature(id).cloned() else {
            return;
        };
        let copy = SavedSignature {
            id: SavedSignature::default().id,
            name: self.fresh_name(&format!("{} copy", original.name)),
            ..original
        };
        self.manager.selected = Some(copy.id.clone());
        self.manager.editing = true;
        self.signatures.push(copy);
        self.commit_signatures();
    }
    /// Save the signatures and use the default one for signing.
    pub(super) fn commit_signatures(&mut self) {
        self.manager.dirty = false;
        self.apply_default_signature();
        self.select_default();
        if let Err(e) = self.save_catalogue() {
            self.error = Some(format!(
                "Your signatures apply to this session, but could not be saved: {e:#}"
            ));
        }
    }
    /// Use a signature for the next signing without changing the default.
    pub(super) fn use_signature(&mut self, id: &str) {
        let Some(signature) = self.signature(id).cloned() else {
            return;
        };
        let entry = self
            .signer_of(&signature)
            .map(|e| (e.id.clone(), e.signer_name()));
        if self.selected != entry.as_ref().map(|e| e.0.clone()) {
            self.sign_password = Zeroizing::new(String::new());
        }
        self.selected = entry.as_ref().map(|e| e.0.clone());
        if let Some((_, name)) = entry {
            self.request.name = name;
        }
        self.asset_id = signature.asset_id.clone();
        self.layout = signature.layout().unwrap_or(AppearanceLayout::DetailsOnly);
        self.look = Look::of(&signature);
        self.manager.sign_with = Some(signature.id);
    }

    /// Outside the scrolling form, so adjusting lower controls never hides the result.
    pub(super) fn pinned_preview(&mut self, ui: &mut egui::Ui, assets: &[Asset], placed: bool) {
        let signature = self
            .manager
            .selected
            .as_ref()
            .and_then(|id| self.signature(id))
            .or_else(|| self.default_signature())
            .or_else(|| self.signatures.first())
            .cloned();
        let Some(signature) = signature else {
            return;
        };
        let mut request = self.signature_request(&signature, assets);
        if placed {
            request.rect = self.request.rect;
            if !self.request.reason.trim().is_empty() {
                request.reason = self.request.reason.clone();
            }
            request.location = self.request.location.clone();
        }
        let preview = self
            .manager
            .preview_for(ui.ctx(), "pinned_signature", &request);
        ui.label(
            RichText::new("Live signature preview")
                .size(12.)
                .color(theme::muted()),
        );
        let height = (ui.ctx().content_rect().height() * 0.12).clamp(56., 96.);
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::hover());
        #[cfg(test)]
        ui.ctx().data_mut(|data| {
            data.insert_temp(egui::Id::new("signature_pinned_preview_rect"), rect)
        });
        paint_preview(
            ui,
            rect,
            preview.as_ref(),
            signature.background == Background::Clear,
        );
        if let Some(Err(error)) = preview {
            response.on_hover_text(error);
        }
        ui.separator();
    }

    /// Selecting a saved design does not edit it or change the Quick Sign default.
    fn digital_library(&mut self, ui: &mut egui::Ui, assets: &[Asset]) {
        let ctx = ui.ctx().clone();
        ui::section(ui, "Saved digital signatures", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(10., 10.);
                for signature in self.signatures.clone() {
                    let request = self.signature_request(&signature, assets);
                    let preview =
                        self.manager
                            .preview_for(&ctx, &format!("card:{}", signature.id), &request);
                    let selected = self.manager.selected.as_ref() == Some(&signature.id);
                    let default = self.default_signature.as_ref() == Some(&signature.id);
                    let ready =
                        self.signer_of(&signature).is_some() && signature.layout().is_some();
                    if signature_card(ui, &signature, preview.as_ref(), default, selected, ready)
                        .clicked()
                    {
                        self.save_if_dirty();
                        self.manager.selected = Some(signature.id.clone());
                    }
                }
                if new_card(ui, vec2(148., 104.), "New signature")
                    .on_hover_text(
                        "Create another signature, for example initials or a company stamp",
                    )
                    .clicked()
                {
                    self.save_if_dirty();
                    self.add_signature(None);
                }
            });
            let Some(signature) = self
                .manager
                .selected
                .as_deref()
                .and_then(|id| self.signature(id))
                .cloned()
            else {
                return;
            };
            ui.add_space(4.);
            let signer = self.signer_of(&signature);
            let ready = signer.is_some() && signature.layout().is_some();
            if let Some(entry) = signer {
                ui.label(
                    RichText::new(format!(
                        "Signs with {} · {}",
                        entry.signer_name(),
                        place(entry)
                    ))
                    .color(theme::muted()),
                );
                if signature.layout().is_none() {
                    ui.colored_label(
                        theme::warning(),
                        "Choose a name, date or image to show on the PDF.",
                    );
                }
            } else {
                ui.label("Choose a digital ID before using this signature.");
            }
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(
                        ActionButton::new(
                            Icon::Pen,
                            if ready {
                                "Edit signature"
                            } else {
                                "Finish setup"
                            },
                        )
                        .primary(),
                    )
                    .clicked()
                {
                    self.manager.editing = true;
                }
                if self.default_signature.as_ref() == Some(&signature.id) {
                    default_badge(ui, "Quick Sign default");
                } else if ui
                    .add_enabled(ready, ActionButton::new(Icon::Star, "Use for Quick Sign"))
                    .on_disabled_hover_text("Finish setup before choosing this as your default.")
                    .clicked()
                {
                    self.make_default(&signature.id);
                }
                self.signature_actions(ui);
            });
        });
    }

    /// A placed signature goes directly to the editor and keeps its on-page preview.
    pub(super) fn signatures_panel(
        &mut self,
        ui: &mut egui::Ui,
        editor: &mut editing::EditorState,
        assets: &[Asset],
        action: &mut Option<Action>,
        compact: bool,
    ) {
        if self.signatures.is_empty() {
            self.first_signature(ui);
            return;
        }
        if self
            .manager
            .selected
            .as_ref()
            .is_none_or(|id| self.signature(id).is_none())
        {
            self.manager.selected = self
                .default_signature
                .clone()
                .or_else(|| self.signatures.first().map(|s| s.id.clone()));
        }
        if compact {
            let selected_name = self
                .manager
                .selected
                .as_ref()
                .and_then(|id| self.signature(id))
                .map(|s| s.name.as_str())
                .unwrap_or("Signature");
            egui::ComboBox::from_id_salt("placed_signature_choice")
                .selected_text(selected_name)
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    for signature in self.signatures.clone() {
                        if ui
                            .selectable_label(
                                self.manager.selected.as_ref() == Some(&signature.id),
                                &signature.name,
                            )
                            .clicked()
                        {
                            self.save_if_dirty();
                            self.manager.selected = Some(signature.id);
                        }
                    }
                });
        } else if !self.manager.editing {
            self.digital_library(ui, assets);
            return;
        }
        let Some(id) = self.manager.selected.clone() else {
            return;
        };
        let Some(before) = self.signature(&id).cloned() else {
            return;
        };
        let mut signature = before.clone();
        let mut typing = false;
        let mut make_default = false;
        ui::settings_group(ui, Icon::Person, "Digital ID", |ui| {
            self.signs_with(ui, &mut signature, action);
            if !compact {
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Saved as").color(theme::muted()));
                    let r = ui
                        .add(
                            egui::TextEdit::singleline(&mut signature.name)
                                .margin(ui::FIELD_MARGIN)
                                .desired_width(180.)
                                .hint_text("Work, initials, approval…")
                                .char_limit(80),
                        )
                        .on_hover_text("This name is only for your signature library.");
                    typing |= r.has_focus();
                    if !r.has_focus() {
                        signature.name = signature.name.trim().to_owned();
                        if signature.name.is_empty() {
                            signature.name = self.fresh_name("My signature");
                        }
                    }
                    if self.default_signature.as_ref() == Some(&id) {
                        default_badge(ui, "Quick Sign default");
                    } else {
                        make_default = ui
                            .add(ActionButton::new(Icon::Star, "Use for Quick Sign"))
                            .clicked();
                    }
                });
            } else if self.default_signature.as_ref() != Some(&id) {
                make_default = ui
                    .add(ActionButton::new(Icon::Star, "Use for Quick Sign"))
                    .clicked();
            }
        });
        ui::settings_group(ui, Icon::Sign, "On the PDF", |ui| {
            ui.spacing_mut().item_spacing.y = 6.;
            ui.spacing_mut().slider_width = 120.;
            if design_choices(
                ui,
                &mut signature.design,
                &mut signature.background,
                &mut signature.transform,
                &mut signature.text_style,
            ) && signature.layout().is_none()
            {
                signature.show_name = true;
            }
            if signature.design.template.uses_artwork() {
                egui::CollapsingHeader::new("Handwriting or image")
                    .default_open(!compact)
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(8., 8.);
                            if no_image_card(ui, signature.asset_id.is_none()) {
                                signature.asset_id = None;
                            }
                            // General library artwork is only offered when explicitly requested.
                            for asset in assets.iter().rev().filter(|a| self.is_signature_image(a))
                            {
                                let selected = signature.asset_id.as_ref() == Some(&asset.id);
                                if artwork_card(ui, editor, asset, selected) {
                                    signature.asset_id = Some(asset.id.clone());
                                }
                            }
                        });

                        ui.horizontal_wrapped(|ui| {
                            ui.menu_button("Choose from library…", |ui| {
                                egui::ScrollArea::vertical()
                                    .max_height(240.)
                                    .show(ui, |ui| {
                                        for asset in assets {
                                            if ui
                                                .selectable_label(
                                                    signature.asset_id.as_ref() == Some(&asset.id),
                                                    &asset.name,
                                                )
                                                .clicked()
                                            {
                                                signature.asset_id = Some(asset.id.clone());
                                                ui.close();
                                            }
                                        }
                                        if assets.is_empty() {
                                            ui.weak("Your library is empty.");
                                        }
                                    });
                            });
                            if let Some(asset) = assets
                                .iter()
                                .find(|a| signature.asset_id.as_ref() == Some(&a.id))
                                && ui
                                    .add(ActionButton::new(Icon::Settings, "Manage image…"))
                                    .on_hover_text(
                                        "Rename or delete this saved image in Ink signatures",
                                    )
                                    .clicked()
                            {
                                self.manage_signature_image(asset);
                            }
                            if ui
                                .add(ActionButton::new(Icon::Pen, "Draw or type…"))
                                .on_hover_text("Draw your handwritten signature, or type it")
                                .clicked()
                            {
                                self.manager.adopt_into = Some(id.clone());
                                *action = Some(Action::DrawArtwork);
                            }
                            if ui
                            .add(ActionButton::new(Icon::Import, "Use a picture…"))
                            .on_hover_text(
                                "A scan or photo of your signature, or a logo (PNG, JPEG or SVG)",
                            )
                            .clicked()
                        {
                            self.manager.adopt_into = Some(id.clone());
                            *action = Some(Action::ImportArtwork);
                        }
                            if let Some(asset) = assets
                                .iter()
                                .find(|a| Some(&a.id) == signature.asset_id.as_ref())
                                && matches!(
                                    asset.kind,
                                    mypdf_milestone0::annotations::Kind::Image { .. }
                                )
                                && ui
                                    .add(ActionButton::new(Icon::FieldImage, "Remove background…"))
                                    .clicked()
                            {
                                *action = Some(Action::RemoveArtworkBackground(
                                    id.clone(),
                                    Box::new(asset.clone()),
                                ));
                            }
                        });
                    });
            }
            ui::field(ui, "Show on the signature", |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut signature.show_name, "Your name");
                    ui.checkbox(&mut signature.show_date, "Date and time");
                });
                if signature.show_name {
                    let certificate = self.signer_of(&signature).map_or_else(
                        || "The name in your digital ID".to_owned(),
                        Entry::signer_name,
                    );
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Name shown").color(theme::muted()));
                        typing |= text_field(ui, &mut signature.display_name, &certificate, 200)
                            .on_hover_text("Leave empty to use the name in your digital ID")
                            .has_focus();
                    });
                    let name = if signature.display_name.trim().is_empty() {
                        &certificate
                    } else {
                        &signature.display_name
                    };
                    typing |= name_field_controls(ui, &mut signature.design, name);
                }
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Note").color(theme::muted()));
                    typing |=
                        text_field(ui, &mut signature.note, "Optional, such as “Approved”", 300)
                            .has_focus();
                });
            });
            ui::field(ui, "Background", |ui| {
                background_choices(ui, &mut signature.background);
            });
            ui.separator();
            ui.collapsing("Size and spacing", |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut signature.transform.fit_to_content, "Fit box to content")
                        .on_hover_text("Trim empty outer space without stretching the image or text. The page preview and saved signature use the same fitted box.");
                });
                spacing_control(
                    ui,
                    "Outer padding",
                    &mut signature.transform.outer_padding,
                    32.,
                );
                ui.add_enabled_ui(
                    signature.asset_id.is_some()
                        && signature.design.template.uses_artwork()
                        && !signature.transform.image_overlay
                        && (signature.show_name
                            || signature.show_date
                            || !signature.note.trim().is_empty()),
                    |ui| {
                        spacing_control(
                            ui,
                            "Image–text gap",
                            &mut signature.transform.image_text_gap,
                            48.,
                        );
                    },
                )
                .response
                .on_hover_text("Space between the artwork and the signing details.");
                });
            egui::CollapsingHeader::new("Text appearance & position")
                .default_open(false)
                .show(ui, |ui| {
                    let style = &mut signature.text_style;
                    ui.spacing_mut().item_spacing = vec2(6., 4.);
                    ui.spacing_mut().interact_size.y = 24.;
                    ui.spacing_mut().button_padding.y = 3.;
                    ui.horizontal_wrapped(|ui| {
                        egui::ComboBox::from_id_salt("signature_text_family")
                            .width(130.)
                            .selected_text(if style.family.is_empty() {
                                "Default font"
                            } else {
                                &style.family
                            })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut style.family,
                                    String::new(),
                                    "Default font",
                                );
                                let mut families = std::collections::BTreeSet::new();
                                for font in mypdf_milestone0::text_style::fonts() {
                                    if families.insert(&font.family) {
                                        ui.selectable_value(
                                            &mut style.family,
                                            font.family.clone(),
                                            &font.family,
                                        );
                                    }
                                }
                            });
                        ui::numeric_value(
                            ui,
                            egui::DragValue::new(&mut style.size)
                                .range(6. ..=36.)
                                .speed(0.25)
                                .suffix(" pt"),
                        )
                        .on_hover_text("Font size: drag to adjust or click to type");
                        ui.menu_button("▾", |ui| {
                            for size in [6., 8., 9., 10., 11., 12., 14., 16., 18., 24., 30., 36.] {
                                if ui
                                    .selectable_label(style.size == size, format!("{size} pt"))
                                    .clicked()
                                {
                                    style.size = size;
                                    ui.close();
                                }
                            }
                        })
                        .response
                        .on_hover_text("Common font sizes");
                        ui::color_swatch(ui, &mut style.color, "Signature text color");
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.toggle_value(&mut style.bold, RichText::new("B").strong())
                            .on_hover_text("Bold");
                        ui.toggle_value(&mut style.italic, RichText::new("I").italics())
                            .on_hover_text("Italic");
                        ui.separator();
                        for (index, label) in ["Left", "Center", "Right"].iter().enumerate() {
                            ui.selectable_value(&mut style.alignment, index as u8, *label);
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().slider_width = 64.;
                        ui.label("X").on_hover_text("Horizontal position");
                        ui::numeric_slider(
                            ui,
                            egui::Slider::new(&mut style.offset[0], -100. ..=100.).suffix("%"),
                        )
                        .on_hover_text("Horizontal position within the signature box");
                        ui.label("Y").on_hover_text("Vertical position");
                        ui::numeric_slider(
                            ui,
                            egui::Slider::new(&mut style.offset[1], -100. ..=100.).suffix("%"),
                        )
                        .on_hover_text("Vertical position within the signature box");
                    });
                    ui.label("Text edge spacing");
                    edge_spacing(ui, "text_edges", &mut style.insets);
                });
            if signature.asset_id.is_some() && signature.design.template.uses_artwork() {
                ui.collapsing("Image layout", |ui| {
                    ui.add_enabled_ui(
                        signature.design.template.artwork_beside_details()
                            && (signature.show_name
                                || signature.show_date
                                || !signature.note.trim().is_empty()),
                        |ui| {
                            let selected = usize::from(signature.transform.image_overlay);
                            if let Some(index) =
                                ui::segmented(ui, &["Beside details", "Over details"], selected)
                            {
                                signature.transform.image_overlay = index == 1;
                            }
                        },
                    );
                    ui::numeric_slider(
                        ui,
                        egui::Slider::new(&mut signature.transform.image_opacity, 0.0..=1.0)
                            .text("Image opacity")
                            .custom_formatter(|v, _| format!("{:.0}%", v * 100.))
                            .custom_parser(|s| {
                                s.trim()
                                    .trim_end_matches('%')
                                    .trim()
                                    .parse::<f64>()
                                    .ok()
                                    .map(|v| v / 100.)
                            }),
                    );
                });
            }
            ui.add_enabled_ui(
                signature.asset_id.is_some() && signature.design.template.uses_artwork(),
                |ui| {
                    ui.collapsing("Image rotation & edge spacing", |ui| {
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .add(ActionButton::new(Icon::RotateLeft, "−30°"))
                                .clicked()
                            {
                                signature.transform.rotation =
                                    (signature.transform.rotation + 150.).rem_euclid(360.) - 180.;
                            }
                            if ui
                                .add(ActionButton::new(Icon::RotateRight, "+30°"))
                                .clicked()
                            {
                                signature.transform.rotation =
                                    (signature.transform.rotation + 210.).rem_euclid(360.) - 180.;
                            }
                            ui::numeric_slider(
                                ui,
                                egui::Slider::new(
                                    &mut signature.transform.rotation,
                                    -180.0..=180.0,
                                )
                                .show_value(false),
                            );
                            egui::ComboBox::from_id_salt("image_rotation_presets")
                                .width(66.)
                                .selected_text(format!("{:.0}°", signature.transform.rotation))
                                .show_ui(ui, |ui| {
                                    for angle in [
                                        -180., -90., -45., -30., -15., 0., 15., 30., 45., 90., 180.,
                                    ] {
                                        ui.selectable_value(
                                            &mut signature.transform.rotation,
                                            angle,
                                            format!("{angle}°"),
                                        );
                                    }
                                    ui.separator();
                                    ui::numeric_value(
                                        ui,
                                        egui::DragValue::new(&mut signature.transform.rotation)
                                            .range(-180. ..=180.)
                                            .suffix("°"),
                                    );
                                });
                        });
                        edge_spacing(ui, "image_edges", &mut signature.transform.image_insets);
                    });
                },
            );
        });
        editor.text_editing |= typing;
        if signature != before {
            if let Some(slot) = self.signatures.iter_mut().find(|s| s.id == id) {
                *slot = signature;
            }
            self.manager.dirty = true;
        }
        if self.manager.dirty && !typing && !ui.input(|i| i.pointer.any_down()) {
            self.commit_signatures();
        }
        if make_default {
            self.make_default(&id);
        }
    }

    pub(super) fn signature_actions(&mut self, ui: &mut egui::Ui) {
        let selected = self
            .manager
            .selected
            .clone()
            .filter(|id| self.signature(id).is_some())
            .or_else(|| self.signatures.first().map(|s| s.id.clone()));
        if let Some(id) = selected {
            if ui.add(ActionButton::new(Icon::Copy, "Duplicate")).clicked() {
                self.save_if_dirty();
                self.duplicate_signature(&id);
            }
            if ui
                .add(ActionButton::new(Icon::Trash, "Delete…").tint(theme::danger()))
                .clicked()
            {
                self.manager.confirm_delete = Some(id);
            }
        }
    }

    pub(in crate::desktop) fn save_if_dirty(&mut self) {
        if self.manager.dirty {
            self.commit_signatures();
        }
    }

    fn first_signature(&mut self, ui: &mut egui::Ui) {
        let hint = if self.signing_entries().next().is_some() {
            "Choose a digital ID and customize the name, date and signature image."
        } else {
            "Next, create a personal digital ID or import a file supplied by your organization."
        };
        if first_signature_card(
            ui,
            Icon::Shield,
            "Set up a digital signature",
            "A certificate lets readers check who signed and whether the PDF has changed.",
            hint,
            "Create a signature",
        ) {
            self.add_signature(None);
        }
    }

    /// "Signs with": the digital ID, or the ways to get one.
    fn signs_with(
        &mut self,
        ui: &mut egui::Ui,
        signature: &mut SavedSignature,
        action: &mut Option<Action>,
    ) {
        ui.vertical(|ui| {
            let ids: Vec<_> = self.signing_entries().map(IdentityChoice::new).collect();
            let add_id = |ui: &mut egui::Ui, action: &mut Option<Action>| {
                ui.horizontal_wrapped(|ui| {
                    if ui.add(ActionButton::new(Icon::Shield, "Create my digital ID…").primary()).clicked() {
                        *action = Some(Action::NewId(Some(signature.id.clone())));
                    }
                    if ui.add(ActionButton::new(Icon::Import, "Use a .p12 / .pfx file…")).clicked() {
                        *action = Some(Action::Import);
                    }
                    #[cfg(any(target_os = "macos", target_os = "windows"))]
                    if ui.add_enabled(!self.scanning, ActionButton::new(Icon::Reload, "Refresh")).on_hover_text("Look for a smart card or USB token").clicked() {
                        *action = Some(Action::Keychain);
                    }
                });
            };
            if ids.is_empty() {
                ui.label(if signature.identity.is_some() {
                    "Your digital ID is unavailable. Connect your card or token and refresh, or import your ID again."
                } else {
                    "Create a personal ID or use a certificate file from your organization."
                });
                add_id(ui, action);
                ui.weak("A personal ID is self-signed. Recipients may need to trust your certificate separately.");
                return;
            }
            let current = ids
                .iter()
                .find(|choice| Some(&choice.reference) == signature.identity.as_ref())
                .map(|choice| choice.title.clone());
            let missing = signature.identity.is_some() && current.is_none();
            let width = ui.available_width().min(460.);
            egui::ComboBox::from_id_salt(("signs_with", signature.id.as_str()))
                .selected_text(current.unwrap_or_else(|| {
                    if missing {
                        "Unavailable digital ID".into()
                    } else {
                        "Choose a digital ID".into()
                    }
                }))
                .width(width)
                .wrap_mode(egui::TextWrapMode::Truncate)
                .show_ui(ui, |ui| {
                    ui.set_width(width);
                    for choice in ids {
                        let mut text = egui::text::LayoutJob::default();
                        text.append(
                            &choice.title,
                            0.,
                            egui::TextFormat {
                                font_id: ui::strong(ui, 13.),
                                color: theme::ink(),
                                ..Default::default()
                            },
                        );
                        text.append(
                            &format!("\n{}", choice.detail),
                            0.,
                            egui::TextFormat {
                                font_id: FontId::proportional(11.5),
                                color: theme::muted(),
                                ..Default::default()
                            },
                        );
                        if ui
                            .add_sized(
                                vec2(width, 0.),
                                egui::Button::new(text)
                                    .selected(
                                        signature.identity.as_ref() == Some(&choice.reference),
                                    )
                                    .wrap(),
                            )
                            .on_hover_text(&choice.tooltip)
                            .clicked()
                        {
                            signature.identity = Some(choice.reference);
                            ui.close();
                        }
                    }
                });
            if missing {
                ui::callout(
                    ui,
                    ui::Tone::Warning,
                    "The digital ID for this signature is not available. Insert its card or token, or choose another ID.",
                );
            } else if signature.identity.is_none() {
                ui::callout(ui, ui::Tone::Warning, "Choose the digital ID that signs.");
            }
            if let Some(entry) = self.signer_of(signature) {
                let choice = IdentityChoice::new(entry);
                ui.add(
                    egui::Label::new(RichText::new(choice.detail).small().color(theme::muted()))
                        .wrap(),
                )
                .on_hover_text(choice.tooltip);
                let (text, tone) = status(entry);
                if !matches!(tone, ui::Tone::Success) {
                    ui::callout(ui, tone, &text);
                }
                if entry.purpose().other_purpose() {
                    ui.label(
                        RichText::new(entry.purpose().explanation())
                            .small()
                            .color(theme::muted()),
                    );
                }
                if entry.info.self_issued {
                    ui.label(
                        RichText::new("This ID is self-signed. Recipients may need to trust your certificate separately.")
                            .size(11.5)
                            .color(theme::muted()),
                    );
                }
            }
            ui.collapsing("Add or refresh a digital ID", |ui| add_id(ui, action));
        });
    }

    pub(super) fn confirm_delete(&mut self, ctx: &egui::Context) {
        let Some(id) = self.manager.confirm_delete.clone() else {
            return;
        };
        let Some(signature) = self.signature(&id) else {
            self.manager.confirm_delete = None;
            return;
        };
        let name = signature.name.clone();
        match ui::confirmation(
            ctx,
            "delete_signature",
            &format!("Delete “{name}”?"),
            "Only this signature's look is removed. Your digital ID stays on this computer, and documents you signed keep their signatures.",
            &[
                ("Delete", ui::DialogTone::Destructive),
                ("Cancel", ui::DialogTone::Secondary),
            ],
            1,
        ) {
            Some(0) => {
                self.manager.confirm_delete = None;
                self.delete_signature(&id);
                self.message = format!("“{name}” deleted.");
            }
            Some(_) => self.manager.confirm_delete = None,
            None => {}
        }
    }

    /// Digital IDs grouped by where they live, with what to do next.
    pub(super) fn identities_panel(
        &mut self,
        ui: &mut egui::Ui,
        editor: &mut editing::EditorState,
        action: &mut Option<Action>,
    ) {
        ui.label(
            RichText::new("Choose a digital ID to use for signing. You can add a certificate file or connect a smart card or USB token.")
                .color(theme::muted()),
        );
        ui.horizontal_wrapped(|ui| {
            if ui
                .add(ActionButton::new(Icon::Shield, "Create my digital ID…").primary())
                .clicked()
            {
                *action = Some(Action::NewId(None));
            }
            if ui
                .add(ActionButton::new(Icon::Import, "Add a .p12 / .pfx file…"))
                .clicked()
            {
                *action = Some(Action::Import);
            }
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            if ui
                .add_enabled(!self.scanning, ActionButton::new(Icon::Reload, "Refresh"))
                .on_hover_text("Look again for digital IDs, cards and tokens")
                .clicked()
            {
                *action = Some(Action::Keychain);
            }
        });
        let quick = self.default_signature().and_then(|s| s.identity.clone());
        let system = |e: &&Entry| {
            matches!(
                e.source,
                Source::Keychain { .. } | Source::WindowsStore { .. }
            )
        };
        let groups: [(&str, Vec<Entry>, &str); 5] = [
            (
                if cfg!(target_os = "windows") {
                    "On this computer"
                } else {
                    "On this Mac (Keychain)"
                },
                self.entries
                    .iter()
                    .filter(|e| system(e) && !e.token && !e.purpose().other_purpose())
                    .cloned()
                    .collect(),
                "",
            ),
            (
                "Smart cards and USB tokens",
                self.entries
                    .iter()
                    .filter(|e| system(e) && e.token && !e.purpose().other_purpose())
                    .cloned()
                    .collect(),
                "Insert your e-signature card or token and choose Refresh. It appears here once its driver is installed.",
            ),
            (
                "Files",
                self.entries
                    .iter()
                    .filter(|e| {
                        matches!(e.source, Source::File { .. }) && !e.purpose().other_purpose()
                    })
                    .cloned()
                    .collect(),
                "",
            ),
            (
                "Other purposes · software signing and authentication",
                self.entries
                    .iter()
                    .filter(|e| {
                        !matches!(e.source, Source::Certificate) && e.purpose().other_purpose()
                    })
                    .cloned()
                    .collect(),
                "",
            ),
            (
                "Certificates for checking signatures",
                self.entries
                    .iter()
                    .filter(|e| matches!(e.source, Source::Certificate))
                    .cloned()
                    .collect(),
                "",
            ),
        ];
        if self.entries.is_empty() && !self.scanning {
            ui::callout(
                ui,
                ui::Tone::Info,
                "No digital IDs yet. Create one, add a file, or insert your smart card or token.",
            );
        }
        ui.spacing_mut().item_spacing.y = 6.;
        for (title, entries, empty) in groups {
            let tokens = title.starts_with("Smart");
            if entries.is_empty()
                && !(tokens && cfg!(any(target_os = "macos", target_os = "windows")))
            {
                continue;
            }
            ui.add_space(6.);
            ui::caption(ui, title);
            if entries.is_empty() {
                ui.label(RichText::new(empty).size(12.).color(theme::muted()));
            }
            for entry in &entries {
                let selected = self.selected.as_ref() == Some(&entry.id);
                let used = quick.as_ref() == Some(&entry.reference());
                match identity_row(ui, entry, selected, used) {
                    Some(RowClick::Select) => self.selected = Some(entry.id.clone()),
                    Some(RowClick::Forget) => *action = Some(Action::Forget(entry.id.clone())),
                    None => {}
                }
            }
        }
        ui.spacing_mut().item_spacing.y = 10.;
        if let Some(entry) = self
            .entries
            .iter()
            .find(|e| Some(&e.id) == self.selected.as_ref())
            .cloned()
        {
            ui::section(ui, &entry.signer_name(), |ui| {
                let (text, tone) = status(&entry);
                ui::callout(ui, tone, &format!("{} · {text}", place(&entry)));
                ui.label(RichText::new(format!("Purpose: {}", entry.purpose().label())).strong());
                ui.label(
                    RichText::new(entry.purpose().explanation())
                        .small()
                        .color(theme::muted()),
                );
                if let Some(explanation) = &entry.explanation {
                    ui.label(RichText::new(explanation).small().color(theme::muted()));
                }
                ui.horizontal_wrapped(|ui| {
                    if entry.eligible
                        && !matches!(entry.source, Source::Certificate)
                        && ui
                            .add(ActionButton::new(Icon::Plus, "Use in a new signature").primary())
                            .clicked()
                    {
                        *action = Some(Action::NewSignature(entry.reference()));
                    }
                    if ui
                        .add(ActionButton::new(Icon::Export, "Share certificate…"))
                        .on_hover_text("Save the public part (.cer) to send to people who check your signatures")
                        .clicked()
                    {
                        *action = Some(Action::ExportPublic);
                    }
                    if matches!(entry.source, Source::File { .. })
                        && ui
                            .add(ActionButton::new(Icon::Save, "Back up…"))
                            .on_hover_text("Save an encrypted copy with a new passphrase")
                            .clicked()
                    {
                        *action = Some(Action::ExportP12);
                    }
                });
                egui::CollapsingHeader::new("Trust")
                    .id_salt(("identity_trust", &entry.id))
                    .show(ui, |ui| {
                        trust_controls(ui, &mut self.system_trust, &self.trust, &entry.der, action);
                    });
                egui::CollapsingHeader::new("Certificate details")
                    .id_salt(("identity_details", &entry.id))
                    .show(ui, |ui| certificate_info(ui, &entry.info));
            });
        }
        egui::CollapsingHeader::new("More options")
            .id_salt("identity_more")
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add(ActionButton::new(
                            Icon::Save,
                            "Create a .p12 file with a passphrase…",
                        ))
                        .clicked()
                    {
                        *action = Some(Action::Create);
                    }
                    if ui
                        .add(ActionButton::new(
                            Icon::Open,
                            "Add a certificate (.cer / .crt / .pem)…",
                        ))
                        .on_hover_text("A public certificate checks signatures; it cannot sign")
                        .clicked()
                    {
                        *action = Some(Action::ReadCertificate);
                    }
                });
                #[cfg(target_os = "macos")]
                {
                    let r = ui::field(ui, "Other keychain file", |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.keychain_path)
                                .margin(ui::FIELD_MARGIN)
                                .desired_width(f32::INFINITY)
                                .hint_text("Empty uses your usual keychains"),
                        )
                    });
                    editor.text_editing |= r.has_focus();
                }
                if !self.store_message.is_empty() {
                    ui.label(
                        RichText::new(&self.store_message)
                            .size(11.5)
                            .color(theme::muted()),
                    );
                }
            });
        let _ = &editor;
    }

    /// The "Create my digital ID" dialog: a name, an optional email, done.
    pub(super) fn new_id_dialog(
        &mut self,
        ctx: &egui::Context,
        editor: &mut editing::EditorState,
    ) -> Option<Action> {
        let draft = self.manager.new_id.as_mut()?;
        let mut decision = None;
        let modal = egui::Modal::new(egui::Id::new("create_digital_id"))
            .backdrop_color(Color32::from_black_alpha(64))
            .frame(ui::modal_frame())
            .show(ctx, |ui| {
                ui.set_width(ui::dialog_width(ctx, 360.));
                ui::modal_close(ui, true);
                ui::title(ui, "Create your digital ID", 16.);
                ui::dialog_body(ui, "create_identity_body", 420., |ui| {
                ui.vertical_centered(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(54., 54.), egui::Sense::hover());
                    ui::badge(ui.painter(), r, Icon::Shield, ui::Fill::Brand, Color32::WHITE);
                    ui.add_space(12.);
                    ui.label(
                        RichText::new(if cfg!(target_os = "windows") {
                            "Ashina creates a personal digital ID and keeps it in Windows. There is no password to remember."
                        } else {
                            "Ashina creates a personal digital ID and keeps it in your Keychain. There is no password to remember."
                        })
                        .size(13.)
                        .color(theme::muted()),
                    );
                });
                ui.add_space(12.);
                let mut focus = false;
                focus |= ui::field(ui, "Your full name", |ui| {
                    let r = text_field(ui, &mut draft.name, "As it should appear on documents", 200);
                    if draft.name.is_empty() && !r.has_focus() && !ui.memory(|m| m.focused().is_some()) {
                        r.request_focus();
                    }
                    r
                })
                .has_focus();
                focus |= ui::field(ui, "Email (optional)", |ui| {
                    text_field(ui, &mut draft.email, "name@example.com", 254)
                })
                .has_focus();
                editor.text_editing |= focus;
                ui.checkbox(
                    &mut draft.trust,
                    if cfg!(target_os = "windows") {
                        "Trust it on this computer (Windows asks you to confirm)"
                    } else {
                        "Trust it on this Mac (macOS asks for your password)"
                    },
                );
                ui.label(
                    RichText::new("Other people's apps, such as Adobe Acrobat, show it as trusted once they trust your certificate. For legally qualified signatures, use the card or token from a certificate provider.")
                        .size(11.5)
                        .color(theme::muted()),
                );
                if let Some(error) = &self.error {
                    ui::callout(ui, ui::Tone::Danger, error);
                }
                });
                ui.add_space(12.);
                let half = (ui.available_width() - 10.) / 2.;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.;
                    ui.allocate_ui(vec2(half, 32.), |ui| {
                        if ui::dialog_button(ui, "Cancel", ui::DialogTone::Secondary).clicked() {
                            decision = Some(false);
                        }
                    });
                    ui.allocate_ui(vec2(half, 32.), |ui| {
                        if ui::dialog_button(ui, "Create", ui::DialogTone::Primary).clicked() {
                            decision = Some(true);
                        }
                    });
                });
            });
        if ui::cancelled(&modal) {
            decision = decision.or(Some(false));
        }
        match decision {
            Some(true) if draft.name.trim().is_empty() => {
                self.error = Some("Enter your full name for the digital ID.".into());
                None
            }
            Some(true) => Some(Action::CreateInStore),
            Some(false) => {
                self.manager.new_id = None;
                None
            }
            None => None,
        }
    }
}

/// Create a personal ID in the system store; the passphrase only carries the
/// key into the store and is then forgotten.
pub(super) fn create_in_store(
    name: &str,
    email: &str,
    trust: bool,
    signature: Option<String>,
) -> anyhow::Result<Event> {
    let password = Zeroizing::new(format!("{:032x}", rand::random::<u128>()));
    let created = identity::create_personal(
        &PersonalId {
            name: name.trim().into(),
            organization: String::new(),
            email: email.trim().into(),
            validity_days: 3 * 365,
            ecdsa: false,
        },
        &password,
    )?;
    let info = identity::info(&created.certificate_der)?;
    platform_import(&created.pkcs12, &password)?;
    // The ID works without system trust; a declined password prompt is not a failure.
    let trusted = if trust {
        platform_trust(&created.certificate_der, true).map_err(|e| format!("{e:#}"))
    } else {
        Err(String::new())
    };
    #[cfg(target_os = "windows")]
    let source = Source::WindowsStore {
        fingerprint: info.sha256.clone(),
    };
    #[cfg(not(target_os = "windows"))]
    let source = Source::Keychain {
        path: None,
        fingerprint: info.sha256.clone(),
    };
    Ok(Event::Stored {
        entry: Entry {
            id: format!("{:032x}", rand::random::<u128>()),
            source,
            info,
            der: created.certificate_der,
            eligible: true,
            explanation: None,
            token: false,
        },
        signature,
        trusted,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_identity_keeps_actions_visible_with_a_long_error() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.digital.manager.new_id = Some(NewId {
            signature: None,
            name: "Preview Person".into(),
            email: String::new(),
            trust: false,
        });
        app.digital.error = Some(
            "This example error explains why the digital ID could not be created. ".repeat(20),
        );
        let mut bounds = HashMap::new();
        for _ in 0..4 {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(720., 480.))),
                    ..Default::default()
                },
                |ctx| {
                    app.digital.new_id_dialog(ctx, &mut app.editor);
                },
            );
            for (_, node) in output.platform_output.accesskit_update.unwrap().nodes {
                if let (Some(label), Some(rect)) = (node.label(), node.bounds()) {
                    bounds.insert(label.to_owned(), rect);
                }
            }
        }
        for label in ["Create", "Cancel"] {
            let rect = bounds
                .get(label)
                .unwrap_or_else(|| panic!("Missing {label}"));
            assert!(
                rect.x0 >= 0. && rect.y0 >= 0. && rect.x1 <= 720. && rect.y1 <= 480.,
                "{label} is outside the viewport: {rect:?}"
            );
        }
    }
}

impl DigitalState {
    fn is_signature_image(&self, asset: &Asset) -> bool {
        asset.signature
            || self
                .signatures
                .iter()
                .any(|s| s.asset_id.as_deref() == Some(&asset.id))
    }
    pub(in crate::desktop) fn select_saved_ink(&mut self, asset: &Asset) {
        self.manager.ink_selected = Some(asset.id.clone());
        self.manager.ink_name = asset.name.clone();
        self.manager.renaming_ink = false;
        self.manager.ink_delete = false;
    }
    fn manage_signature_image(&mut self, asset: &Asset) {
        self.select_saved_ink(asset);
        self.panel = Panel::Ink;
    }
    fn ink_candidate(&self, asset: &Asset) -> bool {
        self.is_signature_image(asset)
            || matches!(asset.kind, mypdf_milestone0::annotations::Kind::Ink { .. })
            || asset.name.to_lowercase().contains("signature")
    }

    pub(in crate::desktop) fn ink_assets(&self, assets: &[Asset]) -> Vec<Asset> {
        let mut choices: Vec<_> = assets
            .iter()
            .filter(|asset| self.ink_candidate(asset))
            .cloned()
            .collect();
        choices.sort_by_key(|a| self.default_ink.as_deref() != Some(&a.id));
        choices
    }
    pub(in crate::desktop) fn ink_is_default(&self, id: &str) -> bool {
        self.default_ink.as_deref() == Some(id)
    }

    fn delete_signature_image(
        &mut self,
        editor: &mut editing::EditorState,
        id: &str,
    ) -> Result<(), String> {
        let library = editor.library.as_mut().ok_or("Library is unavailable")?;
        let i = library
            .entries
            .iter()
            .position(|a| a.id == id)
            .ok_or("The image is no longer in the library")?;
        let removed = library.entries.remove(i);
        if let Err(error) = library.save() {
            library.entries.insert(i, removed);
            return Err(format!("Could not delete image: {error:#}"));
        }
        let previous = (
            self.signatures.clone(),
            self.default_ink.clone(),
            self.asset_id.clone(),
            self.layout,
        );
        for signature in &mut self.signatures {
            if signature.asset_id.as_deref() == Some(id) {
                signature.asset_id = None;
            }
        }
        if self.default_ink.as_deref() == Some(id) {
            self.default_ink = None;
        }
        if self.asset_id.as_deref() == Some(id) {
            self.asset_id = None;
            self.layout = AppearanceLayout::DetailsOnly;
        }
        if let Err(error) = self.save_catalogue() {
            (
                self.signatures,
                self.default_ink,
                self.asset_id,
                self.layout,
            ) = previous;
            library.entries.insert(i, removed);
            return match library.save() {
                Ok(()) => Err(format!(
                    "Could not update signature designs; image deletion was canceled: {error:#}"
                )),
                Err(restore) => Err(format!(
                    "Could not save signature designs ({error:#}) or restore the image library ({restore:#}). The image is still available in this session."
                )),
            };
        }
        editor.removed_asset = Some(removed);
        self.manager.ink_selected = None;
        Ok(())
    }

    pub(super) fn confirm_ink_delete(
        &mut self,
        ctx: &egui::Context,
        editor: &mut editing::EditorState,
    ) {
        if !self.manager.ink_delete {
            return;
        }
        let asset = editor
            .library
            .as_ref()
            .and_then(|l| {
                l.entries
                    .iter()
                    .find(|a| Some(&a.id) == self.manager.ink_selected.as_ref())
            })
            .cloned();
        let Some(asset) = asset else {
            self.manager.ink_delete = false;
            return;
        };
        let decision = ui::confirmation(
            ctx,
            "delete_ink_signature",
            &format!("Delete “{}”?", asset.name),
            "This removes the image from your library and from saved signature designs that use it. Copies already placed in PDFs stay unchanged.",
            &[
                ("Delete", ui::DialogTone::Destructive),
                ("Cancel", ui::DialogTone::Secondary),
            ],
            1,
        );
        if let Some(choice) = decision {
            self.manager.ink_delete = false;
            if choice == 0
                && let Err(error) = self.delete_signature_image(editor, &asset.id)
            {
                self.error = Some(error);
            }
        }
    }

    pub(super) fn has_ink_selection(&self) -> bool {
        self.manager.ink_selected.is_some()
    }

    fn existing_ink_artwork(
        &mut self,
        ui: &mut egui::Ui,
        editor: &mut editing::EditorState,
        assets: &[Asset],
    ) {
        let unused: Vec<_> = assets
            .iter()
            .filter(|asset| !self.ink_candidate(asset))
            .collect();
        if !unused.is_empty() {
            ui.menu_button("Use existing artwork…", |ui| {
                egui::ScrollArea::vertical()
                    .max_height(240.)
                    .show(ui, |ui| {
                        for asset in unused {
                            if ui.button(&asset.name).clicked() {
                                let mut asset = asset.clone();
                                asset.signature = true;
                                match editor.add_asset(asset.clone()) {
                                    Ok(()) => self.select_saved_ink(&asset),
                                    Err(e) => self.error = Some(e),
                                }
                                ui.close();
                            }
                        }
                    });
            });
        }
    }

    pub(super) fn ink_panel(
        &mut self,
        ui: &mut egui::Ui,
        editor: &mut editing::EditorState,
        assets: &[Asset],
        can_place: bool,
    ) -> Option<Asset> {
        let choices = self.ink_assets(assets);
        if !choices
            .iter()
            .any(|a| self.manager.ink_selected.as_ref() == Some(&a.id))
        {
            self.manager.ink_selected = None;
            self.manager.renaming_ink = false;
            self.manager.ink_delete = false;
            if let Some(asset) = choices.first() {
                self.select_saved_ink(asset);
            }
        }
        let mut place = None;
        let mut create = false;
        if choices.is_empty() {
            create = first_signature_card(
                ui,
                Icon::Pen,
                "Create your first ink signature",
                "Add your handwriting, type your name or import a picture. You can reuse it on any PDF.",
                "An ink signature is a visual mark. Choose Digital signatures if you need a certificate.",
                "New ink signature…",
            );
            self.existing_ink_artwork(ui, editor, assets);
        } else {
            ui::section(ui, "Saved ink signatures", |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(10., 10.);
                    for asset in &choices {
                        let selected = self.manager.ink_selected.as_ref() == Some(&asset.id);
                        if artwork_card(ui, editor, asset, selected) {
                            self.select_saved_ink(asset);
                        }
                    }
                    create = new_card(ui, vec2(112., 78.), "New signature").clicked();
                });
                ui.add_space(4.);
                if let Some(asset) = choices
                    .iter()
                    .find(|a| self.manager.ink_selected.as_ref() == Some(&a.id))
                {
                    ui.horizontal_wrapped(|ui| {
                        if can_place
                            && ui
                                .add(ActionButton::new(Icon::Sign, "Place signature").primary())
                                .clicked()
                        {
                            place = Some(asset.clone());
                        }
                        if self.ink_is_default(&asset.id) {
                            default_badge(ui, "Default ink signature");
                        } else if ui
                            .add(ActionButton::new(Icon::Star, "Make default"))
                            .clicked()
                        {
                            let previous = self.default_ink.replace(asset.id.clone());
                            if let Err(e) = self.save_catalogue() {
                                self.default_ink = previous;
                                self.error = Some(format!("{e:#}"));
                            }
                        }
                        if ui
                            .add(
                                ActionButton::new(Icon::Pen, "Rename")
                                    .selected(self.manager.renaming_ink),
                            )
                            .clicked()
                        {
                            self.manager.renaming_ink = !self.manager.renaming_ink;
                            self.manager.ink_name = asset.name.clone();
                        }
                        if ui
                            .add(ActionButton::new(Icon::Trash, "Delete…").tint(theme::danger()))
                            .clicked()
                        {
                            self.manager.ink_delete = true;
                        }
                        self.existing_ink_artwork(ui, editor, assets);
                    });
                    if self.manager.renaming_ink {
                        ui.horizontal_wrapped(|ui| {
                            let response = ui.add(
                                egui::TextEdit::singleline(&mut self.manager.ink_name)
                                    .desired_width(220.)
                                    .margin(ui::FIELD_MARGIN)
                                    .hint_text("Signature name")
                                    .char_limit(200),
                            );
                            editor.text_editing |= response.has_focus();
                            let name = self.manager.ink_name.trim();
                            let save = ui
                                .add_enabled(
                                    !name.is_empty(),
                                    ActionButton::new(Icon::Check, "Save name").primary(),
                                )
                                .clicked();
                            if !name.is_empty()
                                && (save
                                    || response.lost_focus()
                                        && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                            {
                                let mut updated = asset.clone();
                                updated.name = name.into();
                                updated.signature = true;
                                match editor.add_asset(updated) {
                                    Ok(()) => self.manager.renaming_ink = false,
                                    Err(error) => self.error = Some(error),
                                }
                            }
                            if ui.button("Cancel").clicked() {
                                self.manager.renaming_ink = false;
                            }
                        });
                    }
                }
            });
        }
        if create {
            self.adopt_asset = false;
            editor.open_signature();
            editor.signature_manage_only = true;
        }
        place
    }
}

#[cfg(test)]
mod image_management_tests {
    use super::*;
    use mypdf_milestone0::annotations::{Kind, Style};

    #[test]
    fn image_choices_exclude_general_artwork_and_management_clears_references() {
        let temp = tempfile::tempdir().unwrap();
        let mut state = DigitalState::at(temp.path().join("profile"));
        let mut editor = editing::EditorState::new();
        editor.library =
            Some(mypdf_milestone0::assets::Library::open(temp.path().join("library")).unwrap());
        let unrelated = Asset::new(
            "Arrow coral",
            Kind::Line {
                start: [0., 0.5],
                end: [1., 0.5],
                arrow: true,
            },
            Style::default(),
            3.,
        );
        let mut ink = Asset::new(
            "My signature",
            Kind::Ink {
                strokes: vec![vec![[0., 0.], [1., 1.]]],
            },
            Style::default(),
            3.,
        );
        ink.signature = true;
        let imported = Asset::new("Company image", Kind::Rectangle, Style::default(), 3.);
        for asset in [&unrelated, &ink, &imported] {
            editor.add_asset(asset.clone()).unwrap();
        }
        state.signatures = vec![
            SavedSignature {
                asset_id: Some(imported.id.clone()),
                ..Default::default()
            },
            SavedSignature {
                asset_id: Some(imported.id.clone()),
                ..Default::default()
            },
        ];
        state.default_ink = Some(imported.id.clone());
        state.asset_id = Some(imported.id.clone());
        state.save_catalogue().unwrap();
        assert!(!state.is_signature_image(&unrelated));
        assert!(state.is_signature_image(&ink));
        assert!(state.is_signature_image(&imported));
        state.manage_signature_image(&imported);
        assert!(state.panel == Panel::Ink);
        assert_eq!(
            state.manager.ink_selected.as_deref(),
            Some(imported.id.as_str())
        );
        assert_eq!(state.manager.ink_name, "Company image");
        let mut renamed = imported.clone();
        renamed.name = "Company logo".into();
        editor.add_asset(renamed).unwrap();
        assert!(
            state.is_signature_image(
                editor
                    .library
                    .as_ref()
                    .unwrap()
                    .entries
                    .iter()
                    .find(|a| a.id == imported.id)
                    .unwrap()
            )
        );
        state
            .delete_signature_image(&mut editor, &imported.id)
            .unwrap();
        let reloaded = DigitalState::at(temp.path().join("profile"));
        assert!(reloaded.signatures.iter().all(|s| s.asset_id.is_none()));
        assert!(reloaded.default_ink.is_none() && reloaded.asset_id.is_none());
        assert!(
            editor
                .library
                .as_ref()
                .unwrap()
                .entries
                .iter()
                .any(|a| a.id == unrelated.id)
        );
        // A second deletion remains possible after the first selected image disappears.
        state.manage_signature_image(&ink);
        state.delete_signature_image(&mut editor, &ink.id).unwrap();
        assert_eq!(editor.library.as_ref().unwrap().entries.len(), 1);
    }

    #[test]
    fn image_deletion_rolls_back_if_signature_catalogue_changed_elsewhere() {
        let temp = tempfile::tempdir().unwrap();
        let mut state = DigitalState::at(temp.path().join("profile"));
        let mut editor = editing::EditorState::new();
        editor.library =
            Some(mypdf_milestone0::assets::Library::open(temp.path().join("library")).unwrap());
        let asset = Asset::new("Saved ink", Kind::Rectangle, Style::default(), 2.);
        editor.add_asset(asset.clone()).unwrap();
        state.signatures = vec![SavedSignature {
            asset_id: Some(asset.id.clone()),
            ..Default::default()
        }];
        state.save_catalogue().unwrap();
        std::fs::write(&state.catalogue, b"{}").unwrap();
        assert!(
            state
                .delete_signature_image(&mut editor, &asset.id)
                .is_err()
        );
        assert_eq!(
            state.signatures[0].asset_id.as_deref(),
            Some(asset.id.as_str())
        );
        let library = mypdf_milestone0::assets::Library::open(temp.path().join("library")).unwrap();
        assert_eq!(library.entries, vec![asset]);
    }
}

#[cfg(test)]
mod preview_stability_tests {
    use super::*;
    #[test]
    fn preview_refreshes_on_a_new_minute_or_offset_only_when_showing_time() {
        let mut request = DesktopSigningRequest {
            show_date: true,
            ..Default::default()
        };
        let now = signing::parse_signing_time("D:20261127212714+03'00").unwrap();
        let later = now + chrono::Duration::minutes(1);
        let utc = now.to_utc().fixed_offset();
        assert_eq!(
            request_key(&request, now),
            request_key(&request, now + chrono::Duration::seconds(1))
        );
        assert_ne!(request_key(&request, now), request_key(&request, later));
        assert_ne!(request_key(&request, now), request_key(&request, utc));
        request.show_date = false;
        assert_eq!(request_key(&request, now), request_key(&request, later));
        request.show_date = true;
        request.layout = AppearanceLayout::ImageOnly;
        assert_eq!(request_key(&request, now), request_key(&request, utc));
    }
    #[test]
    fn edge_spacing_invalidates_both_preview_caches() {
        let mut request = DesktopSigningRequest::default();
        let now = signing::signing_time_now();
        let original = request_key(&request, now);
        request.transform.image_insets[0] = 12.;
        assert_ne!(original, request_key(&request, now));
        let image = request_key(&request, now);
        request.text_style.insets[3] = 15.;
        assert_ne!(image, request_key(&request, now));
        let previous = request_key(&request, now);
        request.transform.outer_padding = Some(0.);
        assert_ne!(previous, request_key(&request, now));
        let previous = request_key(&request, now);
        request.transform.image_text_gap = Some(12.);
        assert_ne!(previous, request_key(&request, now));
        let previous = request_key(&request, now);
        request.transform.fit_to_content = true;
        assert_ne!(previous, request_key(&request, now));
    }
    #[test]
    fn rapid_changes_keep_last_preview_and_bound_render_workers() {
        let ctx = egui::Context::default();
        let mut manager = ManagerState::new();
        let mut request = DesktopSigningRequest {
            name: "Preview signer".into(),
            show_date: false,
            ..Default::default()
        };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        let first = loop {
            manager.receive(&ctx);
            if let Some(Ok(texture)) = manager.preview_for(&ctx, "editor", &request) {
                break texture;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        for angle in 1..100 {
            request.transform.rotation = angle as f32;
            let Some(Ok(shown)) = manager.preview_for(&ctx, "editor", &request) else {
                panic!("Preview must never blank while updating")
            };
            assert_eq!(shown.id(), first.id());
            assert!(manager.active <= 2);
            assert!(
                manager.queued.len() <= 1,
                "only the latest unstarted preview should remain"
            );
        }
        while !manager.idle() {
            manager.receive(&ctx);
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let Some(Ok(latest)) = manager.preview_for(&ctx, "editor", &request) else {
            panic!("latest preview")
        };
        assert_ne!(latest.id(), first.id());
    }
}

#[cfg(test)]
mod identity_choice_tests {
    use super::*;

    fn same_name_identity(code_signing: bool) -> Entry {
        use rcgen::{
            CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, KeyPair,
        };
        let key = KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
        let mut params = CertificateParams::default();
        params.distinguished_name = DistinguishedName::new();
        params
            .distinguished_name
            .push(DnType::CommonName, "Same Person");
        if code_signing {
            params.extended_key_usages = vec![ExtendedKeyUsagePurpose::CodeSigning];
        }
        let der = params.self_signed(&key).unwrap().der().to_vec();
        let info = identity::info(&der).unwrap();
        Entry {
            id: info.sha256.clone(),
            source: Source::Keychain {
                path: None,
                fingerprint: info.sha256.clone(),
            },
            info,
            der,
            eligible: true,
            explanation: None,
            token: false,
        }
    }

    #[test]
    fn same_name_and_expiry_choices_are_distinct_and_keep_the_selected_certificate() {
        let first = same_name_identity(false);
        let second = same_name_identity(false);
        assert_eq!(first.signer_name(), second.signer_name());
        assert_eq!(first.info.not_after, second.info.not_after);
        let a = IdentityChoice::new(&first);
        let b = IdentityChoice::new(&second);
        assert_ne!(a.title, b.title);
        assert!(a.title.contains(&first.short_certificate_id()));
        assert!(a.detail.contains("Valid until"));
        assert!(a.tooltip.contains(&first.info.sha256));
        assert!(a.tooltip.contains(&first.info.issuer));
        let temp = tempfile::tempdir().unwrap();
        let mut state = DigitalState::at(temp.path().into());
        state.entries = vec![first, second.clone()];
        let id = state.add_signature(Some(b.reference.clone()));
        state.entries.reverse();
        let signature = state.signature(&id).unwrap();
        assert_eq!(
            state.signer_of(signature).unwrap().info.sha256,
            second.info.sha256
        );
        assert_eq!(signature.identity.as_ref(), Some(&b.reference));
    }

    #[test]
    fn choices_keep_source_details_and_software_signing_warning() {
        let mut entry = same_name_identity(true);
        let choice = IdentityChoice::new(&entry);
        assert!(choice.detail.contains("Code signing"));
        entry.source = Source::File {
            path: "/example/team.p12".into(),
            alias: "Team ID".into(),
        };
        let choice = IdentityChoice::new(&entry);
        assert!(choice.detail.contains("Team ID"));
        assert!(choice.tooltip.contains("/example/team.p12"));
    }
}
