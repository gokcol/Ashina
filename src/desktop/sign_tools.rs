//! Signing ribbon and persisted placement preferences.
use super::*;
use mypdf_milestone0::signature_edit::SignatureField;

pub(super) struct State {
    signing: SigningPreferences,
    preference_root: PathBuf,
    preference_error: Option<String>,
    armed: Option<&'static str>,
}
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct SigningPreferences {
    ink_default: bool,
    quick_default: bool,
}
impl Default for SigningPreferences {
    fn default() -> Self {
        Self {
            ink_default: false,
            quick_default: true,
        }
    }
}
impl Default for State {
    fn default() -> Self {
        #[cfg(not(test))]
        let root = mypdf_milestone0::assets::data_directory();
        #[cfg(test)]
        let root = std::env::temp_dir().join(format!(
            "mypdf-sign-tools-test-{:016x}",
            rand::random::<u64>()
        ));
        Self::at(root)
    }
}
impl State {
    fn at(root: PathBuf) -> Self {
        let (signing, preference_error) = match preferences::load(&root, "signing-options.json") {
            Ok(value) => (value, None),
            Err(error) => (
                SigningPreferences::default(),
                Some(format!("Could not load signing options: {error}")),
            ),
        };
        Self {
            signing,
            preference_root: root,
            preference_error,
            armed: None,
        }
    }
    fn save_signing(&mut self) {
        self.preference_error =
            preferences::save(&self.preference_root, "signing-options.json", &self.signing)
                .err()
                .map(|error| format!("Could not save signing options: {error}"));
    }
    pub(super) fn placement_settings(&mut self, ui: &mut egui::Ui, ink: bool) {
        ui.push_id(if ink { "ink_placement" } else { "quick_placement" }, |ui| {
            ui::settings_group(ui, if ink { Icon::Pen } else { Icon::Sign }, if ink { "Ink signature placement" } else { "Quick Sign placement" }, |ui| {
            let choice = if ink { &mut self.signing.ink_default } else { &mut self.signing.quick_default };
            let mut changed = false;
            ui.horizontal_wrapped(|ui| {
                changed |= ui.radio_value(choice, true, if ink { "Use my default ink signature" } else { "Use my default digital signature" }).changed();
                changed |= ui.radio_value(choice, false, if ink { "Choose a signature each time" } else { "Review options after drawing" }).changed();
            });
            ui.weak(if ink { "Choose the default with Make default below. You always place the signature yourself." } else { "Select a signature below and choose Use for Quick Sign." });
            if changed { self.save_signing(); }
            if let Some(error) = &self.preference_error {
                ui.colored_label(theme::danger(), error);
            }
            });
            ui.add_space(6.);
        });
    }
}

impl Viewer {
    pub(super) fn signature_fields_visible(&self) -> bool {
        self.editor.mode == editing::Mode::Sign
            && !self.digital.open
            && !self.digital.busy
            && !self.editor.signature_open
            && self.workbench.paste.is_none()
            && self
                .tabs
                .get(self.active)
                .is_some_and(|tab| digital::signing_limitation(tab).is_none())
    }

    pub(super) fn signing_workflow(&mut self, ui: &mut egui::Ui) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let placing = self.editor.tool == editing::Tool::SignArea;
        let next_field = self
            .signature_fields_visible()
            .then(|| {
                tab.empty_signature_fields()
                    .filter_map(|field| Some((field.page?, field.rect?[1])))
                    .min_by(|a, b| {
                        (a.0 < tab.page)
                            .cmp(&(b.0 < tab.page))
                            .then(a.0.cmp(&b.0))
                            .then(a.1.total_cmp(&b.1))
                    })
            })
            .flatten();
        let (title, hint) = if self.digital.signing_tab == Some(tab.id) {
            (
                "Signing and saving a copy…",
                "Your original PDF stays open.",
            )
        } else if placing {
            if next_field.is_some() {
                (
                    "Place your digital signature",
                    "Choose a field, click to place, or drag to size the box.",
                )
            } else {
                (
                    "Place your digital signature",
                    "Click the page to place a box, or drag to choose its size.",
                )
            }
        } else if self.digital_docked() {
            let hint = if self.digital.panel == digital::Panel::Signatures {
                "Check the appearance, then choose Back to signing."
            } else {
                "Check the preview, then choose Sign and save a copy."
            };
            ("Review your digital signature", hint)
        } else if next_field.is_some() {
            (
                "Digital signature field available",
                "Click a highlighted Sign here box on the page.",
            )
        } else {
            return;
        };
        ui.add_space(3.);
        let clicked = egui::Frame::new()
            .fill(theme::accent_soft())
            .stroke(Stroke::new(1., theme::accent_line()))
            .corner_radius(8.)
            .inner_margin(egui::Margin::symmetric(12, 5))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    if self.digital.signing_tab == Some(tab.id) {
                        ui.spinner();
                    } else {
                        let (icon, _) =
                            ui.allocate_exact_size(vec2(19., 19.), egui::Sense::hover());
                        ui::draw_icon(ui.painter(), icon, Icon::Shield, theme::accent());
                    }
                    ui.label(
                        RichText::new(title)
                            .font(ui::strong(ui, 14.))
                            .color(theme::ink()),
                    );
                    ui.label(RichText::new(hint).size(13.).color(theme::ink()));
                    if placing {
                        ui.add(ActionButton::new(Icon::Close, "Cancel placement").compact())
                            .on_hover_text("Esc")
                            .clicked()
                    } else if next_field.is_some() && self.digital.signing_tab != Some(tab.id) {
                        ui.add(ActionButton::new(Icon::Right, "Go to field").compact())
                            .clicked()
                    } else {
                        false
                    }
                })
                .inner
            })
            .inner;
        if clicked {
            if placing {
                self.cancel_signing_tool();
            } else if let Some((page, y)) = next_field {
                let tab = &mut self.tabs[self.active];
                tab.jump(page);
                tab.jump = Some((tab.page, Some(y - 24.)));
            }
        }
    }

    pub(super) fn signing_ribbon(&mut self, ui: &mut egui::Ui) -> Option<&'static str> {
        let mut action = None;
        for (icon, label, key) in [
            (Icon::Pen, "Sign in ink", "sign_ink"),
            (Icon::Shield, "Digital Sign", "sign_digital"),
            (Icon::Sign, "Quick Sign", "sign_quick"),
            (Icon::Settings, "Manage Signs", "sign_manage"),
        ] {
            let selected = self.signing_tool_selected(key);
            if ui
                .add_enabled(
                    !self.digital.busy,
                    ActionButton::new(icon, label).selected(selected),
                )
                .clicked()
            {
                if selected {
                    self.cancel_signing_tool();
                } else {
                    action = Some(key);
                }
            }
            if key != "sign_manage" {
                ui.separator();
            }
        }
        if let Some(tab) = self.tabs.get_mut(self.active)
            && (tab.signed || tab.signed_original.is_some())
        {
            ui.separator();
            if ui
                .add(
                    ActionButton::new(Icon::Document, "Document signatures")
                        .selected(tab.signatures.panel),
                )
                .on_hover_text("Inspect this PDF’s signatures and editing options")
                .clicked()
            {
                tab.signatures.show_panel(!tab.signatures.panel);
            }
        }
        action
    }

    fn signing_tool_selected(&self, action: &str) -> bool {
        self.sign_tools.armed == Some(action)
            && (self.editor.tool == editing::Tool::SignArea
                || self.editor.signature_open
                || self.workbench.paste.is_some())
    }
    fn cancel_signing_tool(&mut self) {
        self.sign_tools.armed = None;
        self.editor.signature_open = false;
        self.editor.pending_sign_rect = None;
        self.editor.select_tool(editing::Tool::Select);
        self.workbench.paste = None;
        self.digital.quick = false;
        self.status = None;
    }

    pub(super) fn signing_ribbon_action(&mut self, action: &str) {
        if self.digital.busy || !self.apply_pending_annotation() {
            return;
        }
        self.workbench.paste = None;
        self.editor.signature_open = false;
        self.editor.pending_sign_rect = None;
        self.editor.mode = editing::Mode::Sign;
        self.sign_tools.armed = match action {
            "sign_ink" => Some("sign_ink"),
            "sign_quick" => Some("sign_quick"),
            "sign_digital" => Some("sign_digital"),
            _ => None,
        };
        match action {
            "sign_ink" => {
                self.editor.tool = editing::Tool::Select;
                self.start_ink_signature();
                if self.sign_tools.signing.ink_default {
                    self.place_default_ink_signature();
                }
            }
            "sign_quick" if self.sign_tools.signing.quick_default => self.quick_sign_in_area(),
            _ => self.sign_in_area(),
        }
    }
}

pub(super) fn empty_fields_overlay(
    tab: &Tab,
    ui: &mut egui::Ui,
    page: usize,
    page_rect: Rect,
    scale: f32,
) -> Option<SignatureField> {
    let painter = ui
        .painter()
        .with_clip_rect(page_rect.intersect(ui.clip_rect()));
    let mut chosen = None;
    for field in tab
        .empty_signature_fields()
        .filter(|field| field.page == Some(page))
    {
        let Some([l, t, r, b]) = field.rect else {
            continue;
        };
        let rect = Rect::from_min_max(
            page_rect.min + vec2(l, t) * scale,
            page_rect.min + vec2(r, b) * scale,
        );
        let response = ui
            .interact(
                rect,
                egui::Id::new((tab.id, page, "sign_here", &field.name)),
                egui::Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!("Sign here · {}", field.name));
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                true,
                format!("Sign here · {}", field.name),
            )
        });
        let active = response.hovered() || response.has_focus();
        painter.rect_filled(
            rect,
            4.,
            theme::accent().gamma_multiply(if active { 0.22 } else { 0.12 }),
        );
        painter.rect_stroke(
            rect,
            4.,
            Stroke::new(if active { 3. } else { 2. }, theme::accent()),
            egui::StrokeKind::Inside,
        );
        let text =
            painter.layout_no_wrap("Sign here".into(), ui::strong(ui, 12.5), theme::on_accent());
        let size = vec2(text.size().x + 34., 22.);
        if rect.width() >= size.x + 4. && rect.height() >= size.y + 4. {
            let badge = Rect::from_center_size(rect.center(), size);
            painter.rect_filled(badge, 4., theme::accent());
            ui::draw_icon(
                &painter,
                Rect::from_center_size(pos2(badge.left() + 13., badge.center().y), vec2(15., 15.)),
                Icon::Shield,
                theme::on_accent(),
            );
            painter.galley(
                pos2(badge.left() + 25., badge.center().y - text.size().y * 0.5),
                text,
                theme::on_accent(),
            );
        } else if rect.width().min(rect.height()) >= 16. {
            ui::draw_icon(
                &painter,
                Rect::from_center_size(rect.center(), vec2(14., 14.)),
                Icon::Shield,
                theme::accent(),
            );
        }
        if response.clicked() {
            chosen = Some(field.clone());
        }
    }
    chosen
}

pub(super) fn paint_signature_region(ui: &egui::Ui, page: Rect, rect: Rect, caption: &str) {
    let clip = page.intersect(ui.clip_rect());
    if !clip.intersects(rect) {
        return;
    }
    let painter = ui.painter().with_clip_rect(clip);
    painter.rect_stroke(
        rect,
        3.,
        Stroke::new(2., theme::accent()),
        egui::StrokeKind::Outside,
    );
    let text = painter.layout_no_wrap(caption.into(), ui::strong(ui, 12.), theme::on_accent());
    let size = text.size() + vec2(16., 6.);
    if size.x > clip.width() {
        return;
    }
    let x = rect.left().clamp(clip.left(), clip.right() - size.x);
    let y = if rect.top() - size.y - 3. >= clip.top() {
        rect.top() - size.y - 3.
    } else if rect.bottom() + size.y + 3. <= clip.bottom() {
        rect.bottom() + 3.
    } else {
        return;
    };
    let badge = Rect::from_min_size(pos2(x, y), size);
    painter.rect_filled(badge, 4., theme::accent());
    painter.galley(badge.min + vec2(8., 3.), text, theme::on_accent());
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::App;

    fn frame(app: &mut Viewer, ctx: &egui::Context, events: Vec<egui::Event>) -> egui::FullOutput {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1200., 800.))),
                events,
                ..Default::default()
            },
            |ctx| app.update(ctx, &mut eframe::Frame::_new_kittest()),
        )
    }
    fn click(app: &mut Viewer, ctx: &egui::Context, at: egui::Pos2) {
        for pressed in [true, false] {
            frame(
                app,
                ctx,
                vec![
                    egui::Event::PointerMoved(at),
                    egui::Event::PointerButton {
                        pos: at,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
    }
    fn bounds(app: &mut Viewer, ctx: &egui::Context, label: &str) -> Vec<egui::Pos2> {
        for _ in 0..3 {
            frame(app, ctx, vec![]);
        }
        let nodes = frame(app, ctx, vec![])
            .platform_output
            .accesskit_update
            .unwrap()
            .nodes;
        let ribbon_y = nodes
            .iter()
            .find(|(_, n)| n.label() == Some("Read"))
            .and_then(|(_, n)| n.bounds())
            .map(|r| r.y0);
        let mut results: Vec<_> = nodes
            .into_iter()
            .filter(|(_, n)| n.label() == Some(label))
            .filter_map(|(_, n)| n.bounds())
            .filter(|r| label != "Sign" || Some(r.y0) == ribbon_y)
            .map(|r| pos2(((r.x0 + r.x1) / 2.) as f32, ((r.y0 + r.y1) / 2.) as f32))
            .collect();
        results.sort_by(|a, b| a.x.total_cmp(&b.x));
        results
    }
    #[test]
    fn ribbon_routes_actions_and_preserves_default_choices_without_signing() {
        for theme in [egui::Theme::Light, egui::Theme::Dark] {
            let profile = tempfile::tempdir().unwrap();
            // Existing context-menu preferences are reused without migration or reset.
            std::fs::write(
                profile.path().join("signing-options.json"),
                r#"{"ink_default":false,"quick_default":true}"#,
            )
            .unwrap();
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("preview_portable_menu"), true));
            ctx.set_theme(theme);
            let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
            app.sign_tools = State::at(profile.path().into());
            app.new_blank(&ctx);
            for _ in 0..500 {
                frame(&mut app, &ctx, vec![]);
                if app.tabs[0].session.is_some() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(app.tabs[0].session.is_some());
            let at = bounds(&mut app, &ctx, "Sign")[0];
            click(&mut app, &ctx, at);
            assert!(app.editor.mode == editing::Mode::Sign);
            for label in ["Sign in ink", "Digital Sign", "Quick Sign", "Manage Signs"] {
                assert_eq!(bounds(&mut app, &ctx, label).len(), 1, "{label}");
            }
            assert!(bounds(&mut app, &ctx, "Use default").is_empty());
            let at = bounds(&mut app, &ctx, "Manage Signs")[0];
            click(&mut app, &ctx, at);
            assert!(app.digital.open);
            let at = bounds(&mut app, &ctx, "Use my default ink signature")[0];
            click(&mut app, &ctx, at);
            let at = bounds(&mut app, &ctx, "Digital signatures")[0];
            click(&mut app, &ctx, at);
            let at = bounds(&mut app, &ctx, "Review options after drawing")[0];
            click(&mut app, &ctx, at);
            assert!(app.editor.pending_sign_rect.is_none());
            assert_eq!(app.tabs[0].session.as_ref().unwrap().revision(), 0);
            let at = bounds(&mut app, &ctx, "Close window")[0];
            click(&mut app, &ctx, at);
            assert!(!app.digital.open);
            let restored = State::at(profile.path().into());
            assert!(restored.signing.ink_default && !restored.signing.quick_default);
            for label in ["Quick Sign", "Digital Sign"] {
                let at = bounds(&mut app, &ctx, label)[0];
                click(&mut app, &ctx, at);
                assert!(!app.digital.open && !app.digital.quick);
                assert!(app.editor.tool == editing::Tool::SignArea);
                assert!(app.editor.pending_sign_rect.is_none());
                assert_eq!(bounds(&mut app, &ctx, "Cancel placement").len(), 1);
                click(&mut app, &ctx, at);
                assert!(app.editor.tool == editing::Tool::Select);
                assert!(app.editor.mode == editing::Mode::Sign);
                let action = if label == "Quick Sign" {
                    "sign_quick"
                } else {
                    "sign_digital"
                };
                // Commands keep arming; only a ribbon re-click toggles off.
                app.signing_ribbon_action(action);
                app.signing_ribbon_action(action);
                assert!(app.editor.tool == editing::Tool::SignArea);
                app.cancel_signing_tool();
            }
            // An absent default opens the ink picker rather than dropping the action.
            let at = bounds(&mut app, &ctx, "Sign in ink")[0];
            click(&mut app, &ctx, at);
            assert!(app.editor.signature_open);
            assert!(app.workbench.paste.is_none());
            app.editor.signature_open = false;
            let at = bounds(&mut app, &ctx, "Manage Signs")[0];
            click(&mut app, &ctx, at);
            assert!(app.digital.open && app.digital.panel == digital::Panel::Ink);
            assert!(app.editor.tool == editing::Tool::Select);
            assert_eq!(app.tabs[0].session.as_ref().unwrap().revision(), 0);
        }
    }

    #[test]
    fn sign_mode_reveals_a_form_field_and_reviews_it_at_its_exact_position() {
        use mypdf_milestone0::form_design::{self, FieldType, Properties};

        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        let page = mypdf_milestone0::convert::blank(500., 700.).unwrap();
        let region = [100., 120., 320., 170.];
        let (pdf, _) = form_design::add(
            &page,
            0,
            region,
            FieldType::Signature,
            &Properties::new(FieldType::Signature, "Approval"),
        )
        .unwrap();
        app.open_memory(PathBuf::from("Approval.pdf"), pdf, &ctx);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !app.active_document_ready() {
            assert!(std::time::Instant::now() < deadline);
            frame(&mut app, &ctx, vec![]);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(bounds(&mut app, &ctx, "Sign here · Approval").is_empty());
        let at = bounds(&mut app, &ctx, "Sign")[0];
        click(&mut app, &ctx, at);
        while app.tabs[0].empty_signature_fields().next().is_none() {
            assert!(std::time::Instant::now() < deadline);
            frame(&mut app, &ctx, vec![]);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(bounds(&mut app, &ctx, "Go to field").len(), 1);
        let arm = bounds(&mut app, &ctx, "Digital Sign")[0];
        click(&mut app, &ctx, arm);
        let field = bounds(&mut app, &ctx, "Sign here · Approval")[0];
        click(&mut app, &ctx, field);
        assert_eq!(
            app.signature_preview_region(),
            Some((app.tabs[0].id, 0, region))
        );
        assert!(app.digital_docked());
        assert!(bounds(&mut app, &ctx, "Sign here · Approval").is_empty());
        assert_eq!(app.tabs[0].session.as_ref().unwrap().revision(), 0);
    }
}
