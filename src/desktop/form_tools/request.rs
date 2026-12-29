//! An unsigned field is only a preview until the author approves it.
//! Keep it separate from the signing identity and the document undo history.
use super::*;
use digital::placement::{self, Decision};

pub(super) struct Request {
    tab: u64,
    revision: u64,
    pub caption: String,
    pub area: Option<(usize, [f32; 4])>,
    pub decision: Option<Decision>,
}

impl Request {
    pub fn new(tab: &Tab) -> Option<Self> {
        Some(Self {
            tab: tab.id,
            revision: tab.session.as_ref()?.revision(),
            caption: form_design::DEFAULT_SIGNATURE_CAPTION.into(),
            area: None,
            decision: None,
        })
    }

    fn matches(&self, tab: &Tab) -> bool {
        tab.id == self.tab
            && tab
                .session
                .as_ref()
                .is_some_and(|s| s.revision() == self.revision)
    }

    pub fn panel(&mut self, ui: &mut egui::Ui) {
        ui::section(ui, "Request signature", |ui| {
            prompt(ui, &mut self.caption, "Request signing prompt");
            let placed = self.area.is_some();
            let hint = if let Some((page, _)) = self.area {
                format!(
                    "Page {} · Drag the box or use the arrow keys to adjust its position.",
                    page + 1
                )
            } else {
                "Click or drag on the page to preview the field.".to_owned()
            };
            ui.label(RichText::new(hint).size(12.5).color(theme::muted()));
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        placed,
                        ActionButton::new(Icon::Check, "Add field").primary(),
                    )
                    .clicked()
                {
                    self.decision = Some(Decision::Approve);
                }
                if ui.add(ActionButton::new(Icon::Close, "Cancel")).clicked() {
                    self.decision = Some(Decision::Cancel);
                }
            });
        });
    }

    pub fn overlay(&mut self, ui: &mut egui::Ui, tab: &Tab, page: usize, sheet: Rect, scale: f32) {
        if !self.matches(tab) {
            return;
        }
        let Some((target, bounds)) = &mut self.area else {
            return;
        };
        if *target != page {
            return;
        }
        let id = egui::Id::new((self.tab, page, "signature_request"));
        let mut rect = screen(sheet, scale, *bounds);
        if let Some(next) =
            placement::move_box(ui, id, rect, *bounds, tab.pages[page], sheet, scale)
        {
            *bounds = next;
            rect = screen(sheet, scale, next);
        }
        let clip = sheet.intersect(ui.clip_rect());
        if !rect.intersects(clip) {
            return;
        }
        let painter = ui.painter().with_clip_rect(clip);
        painter.rect_filled(rect, 3., theme::accent().gamma_multiply(0.10));
        let text = self.caption.trim();
        if !text.is_empty() {
            let font = (12. * scale).min(rect.height() * 0.7);
            let mut label =
                painter.layout_no_wrap(text.into(), FontId::proportional(font), theme::accent());
            let width = (rect.width() - 6.).max(1.);
            if label.size().x > width {
                label = painter.layout_no_wrap(
                    text.into(),
                    FontId::proportional(font * width / label.size().x),
                    theme::accent(),
                );
            }
            painter.with_clip_rect(rect.intersect(clip)).galley(
                rect.center() - label.size() * 0.5,
                label,
                theme::accent(),
            );
        }
        sign_tools::paint_signature_region(ui, sheet, rect, "");
        if let Some(choice) = placement::controls(
            ui,
            id,
            rect,
            true,
            "Add signature field",
            "Cancel signature request",
        ) {
            self.decision = Some(choice);
        }
    }
}

pub(super) fn prompt(ui: &mut egui::Ui, caption: &mut String, label: &str) -> bool {
    ui::field(ui, "Signing prompt", |ui| {
        ui.horizontal(|ui| {
            let before = caption.clone();
            let width = (ui.available_width()
                - ui::control_height()
                - ui.spacing().item_spacing.x
                - 2. * ui::FIELD_MARGIN.x)
                .max(40.);
            let response = ui.add(
                egui::TextEdit::singleline(caption)
                    .margin(ui::FIELD_MARGIN)
                    .desired_width(width)
                    .hint_text("No prompt")
                    .char_limit(120),
            );
            response.widget_info(|| {
                let mut info =
                    egui::WidgetInfo::text_edit(true, &before, caption.as_str(), "No prompt");
                info.label = Some(label.to_owned());
                info
            });
            if ui
                .add_enabled(
                    !caption.is_empty(),
                    ActionButton::new(Icon::Close, "Clear prompt").compact(),
                )
                .clicked()
            {
                caption.clear();
            }
            response.has_focus()
        })
        .inner
    })
}

impl Viewer {
    /// Resolve the preview after both the inspector and page have had input.
    /// Never insert a request into a different tab or a changed document.
    pub(super) fn request_events(&mut self, ctx: &egui::Context) {
        let Some(request) = &mut self.forms.request else {
            return;
        };
        if self.forms.tool != Some(FieldType::Signature)
            || self.editor.mode != editing::Mode::Forms
            || self.home.visible
            || self
                .tabs
                .get(self.active)
                .is_none_or(|t| !request.matches(t))
        {
            self.forms.request = None;
            if self.forms.tool == Some(FieldType::Signature) {
                self.forms.tool = None;
            }
            return;
        }
        if !ctx.wants_keyboard_input()
            && ctx.memory(|m| m.top_modal_layer().is_none())
            && !egui::Popup::is_any_open(ctx)
            && ctx.input_mut(|input| {
                [egui::Key::Escape, egui::Key::Delete, egui::Key::Backspace]
                    .into_iter()
                    .any(|k| input.consume_key(egui::Modifiers::NONE, k))
            })
        {
            request.decision = Some(Decision::Cancel);
        }
        let Some(choice) = request.decision.take() else {
            return;
        };
        if let Decision::Approve = choice {
            let Some((page, rect)) = request.area else {
                return;
            };
            let revision = request.revision;
            let caption = request.caption.trim().to_owned();
            if !self.form_editable() {
                return;
            }
            let Some(fields) = self
                .fresh_inspection()
                .and_then(|i| i.designed.as_ref().ok())
            else {
                return;
            };
            let kind = FieldType::Signature;
            let mut properties = Properties::new(kind, &next_name(fields, kind));
            properties.caption = caption;
            self.forms.pending_select = Some((properties.name.clone(), page, rect, revision));
            self.forms.pending_edit = Some(Edit::AddField {
                page,
                rect,
                kind,
                properties,
            });
        }
        self.forms.tool = None;
        self.forms.grab = None;
        self.forms.request = None;
        self.status = None;
        ctx.request_repaint();
    }
}
