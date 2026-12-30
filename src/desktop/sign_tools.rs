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
    pub(super) fn placement_settings(&mut self, ui: &mut egui::Ui, ink: bool, name: Option<&str>) {
        let (title, use_default, review, choice) = if ink {
            (
                "When I choose Sign in ink",
                "Use my default ink signature",
                "Choose a signature each time",
                &mut self.signing.ink_default,
            )
        } else {
            (
                "When I choose Quick Sign",
                "Use my default digital signature",
                "Review options after drawing",
                &mut self.signing.quick_default,
            )
        };
        let mut changed = false;
        ui::settings_group(ui, if ink { Icon::Pen } else { Icon::Sign }, title, |ui| {
            ui.horizontal_wrapped(|ui| {
                changed |= ui
                    .add_enabled_ui(name.is_some(), |ui| {
                        ui.radio_value(choice, true, use_default)
                    })
                    .inner
                    .changed();
                changed |= ui.radio_value(choice, false, review).changed();
            });
            let hint = match (ink, *choice, name) {
                (true, _, None) => {
                    "Select Make default above, then choose whether to skip the picker.".into()
                }
                (true, true, Some(name)) => format!("Click on the PDF to place “{name}”."),
                (true, false, _) => {
                    "Choose the signature first, then click on the PDF to place it.".into()
                }
                (false, true, Some(name)) => {
                    format!("Place “{name}”, adjust the preview, then confirm to sign a copy.")
                }
                (false, true, None) => {
                    "Finish setting up your default signature to use Quick Sign.".into()
                }
                (false, _, _) => "Draw a box, then review the signature before you sign.".into(),
            };
            ui.weak(hint);
        });
        if changed {
            self.save_signing();
        }
        if let Some(error) = &self.preference_error {
            ui.colored_label(theme::danger(), error);
        }
    }
}

/// Reserve the action first so a long hint never pushes it onto a new row.
fn workflow_message(
    ui: &mut egui::Ui,
    title: &str,
    hint: &str,
    action: Option<ActionButton<'_>>,
) -> bool {
    let font = ui::strong(ui, 14.);
    let gap = ui.spacing().item_spacing.x;
    let action = action.map(|button| {
        let title_width = ui
            .painter()
            .layout_no_wrap(title.into(), font.clone(), theme::ink())
            .size()
            .x;
        if title_width + gap + button.width(ui) <= ui.available_width() {
            button
        } else {
            button.compact()
        }
    });
    let width = (ui.available_width() - action.as_ref().map_or(0., |b| b.width(ui) + gap)).max(0.);
    ui.allocate_ui_with_layout(
        vec2(width, ui::control_height()),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_width(width);
            let heading = ui.add(
                egui::Label::new(RichText::new(title).font(font).color(theme::ink()))
                    .truncate()
                    .show_tooltip_when_elided(false),
            );
            let detail =
                ui.painter()
                    .layout_no_wrap(hint.into(), FontId::proportional(13.), theme::ink());
            if detail.size().x <= ui.available_width() {
                ui.label(detail);
            } else {
                heading.on_hover_ui(|ui| {
                    ui.strong(title);
                    ui.label(hint);
                });
            }
        },
    );
    action.is_some_and(|button| ui.add(button).clicked())
}

impl Viewer {
    pub(super) fn signature_fields_visible(&self) -> bool {
        self.editor.mode == editing::Mode::Sign
            && !self.digital.open
            && !self.digital.quick_review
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
        let signing = self.digital.signing_tab == Some(tab.id);
        let mut field_count = 0;
        let next_field = self
            .signature_fields_visible()
            .then(|| {
                tab.empty_signature_fields()
                    .filter_map(|field| Some((field.page?, field.rect?[1])))
                    .inspect(|_| field_count += 1)
                    .min_by(|a, b| {
                        (a.0 < tab.page)
                            .cmp(&(b.0 < tab.page))
                            .then(a.0.cmp(&b.0))
                            .then(a.1.total_cmp(&b.1))
                    })
            })
            .flatten();
        let field_summary = match field_count {
            0 => String::new(),
            1 => "1 empty signature field".into(),
            n => format!("{n} empty signature fields"),
        };
        let (title, hint) = if signing {
            (
                "Signing and saving a copy…",
                "Your original PDF stays open.",
            )
        } else if placing {
            if next_field.is_some() {
                (
                    "Place your digital signature",
                    "Choose a field, click to place or drag to size · Esc cancels",
                )
            } else {
                (
                    "Place your digital signature",
                    "Click to place a box or drag to choose its size · Esc cancels",
                )
            }
        } else if self.reviewing_placement() {
            let hint = if self.digital.panel == digital::Panel::Signatures {
                "Check the appearance, then choose Back to signing."
            } else if self.digital.fixed_signature_field() {
                "This field stays in place · ✓ signs a copy · Esc cancels"
            } else {
                "Drag or use arrows to move · Shift moves 10 pt · ✓ signs a copy · Esc cancels"
            };
            ("Review your digital signature", hint)
        } else if next_field.is_some() {
            (
                field_summary.as_str(),
                "Choose a highlighted field to review your signature.",
            )
        } else {
            return;
        };
        let destination = next_field.map(|(page, _)| format!("Go to field · p. {}", page + 1));
        let action = if signing {
            None
        } else if placing {
            Some(ActionButton::new(Icon::Close, "Cancel placement"))
        } else {
            destination
                .as_deref()
                .map(|label| ActionButton::new(Icon::Right, label).primary())
        };
        ui.add_space(3.);
        let clicked = egui::Frame::new()
            .fill(theme::accent_soft())
            .stroke(Stroke::new(1., theme::accent_line()))
            .corner_radius(8.)
            .inner_margin(egui::Margin::symmetric(12, 5))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().interact_size.y = ui::control_height();
                ui.horizontal(|ui| {
                    if signing {
                        ui.spinner();
                    } else {
                        let (icon, _) =
                            ui.allocate_exact_size(vec2(19., 19.), egui::Sense::hover());
                        ui::draw_icon(ui.painter(), icon, Icon::Shield, theme::accent());
                    }
                    workflow_message(ui, title, hint, action)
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
        let compact = ui.available_width() < 760.;
        for (icon, label, key) in [
            (Icon::Pen, "Sign in ink", "sign_ink"),
            (Icon::Shield, "Digital Sign", "sign_digital"),
            (Icon::Sign, "Quick Sign", "sign_quick"),
            (Icon::Form, "Request signature", "request_signature"),
            (Icon::Settings, "Manage signatures", "sign_manage"),
        ] {
            let selected = self.signing_tool_selected(key);
            let mut button = ActionButton::new(icon, label).selected(selected);
            if compact && key == "sign_manage" {
                button = button.compact();
            }
            if key == "request_signature" {
                button = button.tooltip("Place a blank signature field for someone else. Save and share the PDF when ready.");
            }
            if ui
                .add_enabled(
                    !self.digital.busy
                        && (key != "request_signature" || self.can_request_signature()),
                    button,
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
    pub(super) fn cancel_signing_tool(&mut self) {
        self.digital.quick_review = false;
        self.sign_tools.armed = None;
        self.editor.signature_open = false;
        self.editor.pending_sign_rect = None;
        self.editor.select_tool(editing::Tool::Select);
        self.workbench.paste = None;
        self.digital.quick = false;
        self.status = None;
    }

    pub(super) fn prepare_signing_tool(&mut self, action: &str) -> bool {
        if self.digital.busy || !self.apply_pending_annotation() {
            return false;
        }
        self.workbench.paste = None;
        self.editor.signature_open = false;
        self.digital.quick_review = false;
        self.editor.pending_sign_rect = None;
        self.editor.mode = editing::Mode::Sign;
        self.sign_tools.armed = match action {
            "sign_ink" => Some("sign_ink"),
            "sign_quick" => Some("sign_quick"),
            "sign_digital" => Some("sign_digital"),
            _ => None,
        };
        true
    }

    pub(super) fn signing_ribbon_action(&mut self, action: &str) {
        if !self.prepare_signing_tool(action) {
            return;
        }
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
        // "Sign here" is a creation default. A cleared prompt stays blank
        // even in Sign mode, with a shield and an accessible action instead.
        let prompt = field.caption.trim();
        let label = if prompt.is_empty() {
            format!("Sign · {}", field.name)
        } else {
            format!("{prompt} · {}", field.name)
        };
        let response = ui
            .interact(
                rect,
                egui::Id::new((tab.id, page, "sign_here", &field.name)),
                egui::Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(&label);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
        let active = response.hovered() || response.has_focus();
        let badge = (!prompt.is_empty())
            .then(|| {
                let text =
                    painter.layout_no_wrap(prompt.into(), ui::strong(ui, 12.5), theme::on_accent());
                let size = vec2(text.size().x + 34., 22.);
                (text, size)
            })
            .filter(|(_, size)| rect.width() >= size.x + 4. && rect.height() >= size.y + 4.);
        if badge.is_some() {
            // Hide the printed prompt only when replacing it with a clickable badge.
            painter.rect_filled(rect, 0., theme::surface());
        }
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
        if let Some((text, size)) = badge {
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
        } else if prompt.is_empty() && rect.width().min(rect.height()) >= 16. {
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
    if caption.is_empty() {
        return;
    }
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
    fn key(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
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
    fn managing_a_signature_never_arms_signing_or_revives_a_closed_placement() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.new_blank(&ctx);
        for _ in 0..500 {
            frame(&mut app, &ctx, vec![]);
            if app.tabs[0].session.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        app.signing_ribbon_action("sign_digital");
        assert!(app.editor.tool == editing::Tool::SignArea);
        app.action("sign_manage", &ctx);
        let press = |app: &mut Viewer, label| {
            let at = bounds(app, &ctx, label)
                .into_iter()
                .next()
                .unwrap_or_else(|| panic!("Missing {label}"));
            click(app, &ctx, at);
        };
        press(&mut app, "Digital signatures");
        assert!(!app.digital_docked());
        press(&mut app, "Create a signature");
        assert!(!bounds(&mut app, &ctx, "Use a .p12 / .pfx file…").is_empty());
        assert!(bounds(&mut app, &ctx, "Delete…").is_empty());
        press(&mut app, "Done");
        press(&mut app, "Finish setup");
        press(&mut app, "Done");
        press(&mut app, "Digital IDs");
        assert!(app.digital.panel == digital::Panel::Identities);
        press(&mut app, "Back to signatures");
        press(&mut app, "Ink signatures");
        press(&mut app, "New ink signature…");
        assert!(app.editor.signature_manage_only);
        press(&mut app, "Cancel");
        assert!(app.digital.open && !app.editor.signature_open);
        assert!(!bounds(&mut app, &ctx, "New ink signature…").is_empty());
        assert!(app.editor.tool == editing::Tool::Select && app.sign_tools.armed.is_none());
        assert!(app.workbench.paste.is_none() && app.editor.pending_sign_rect.is_none());
        assert_eq!(app.tabs[0].session.as_ref().unwrap().revision(), 0);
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
            for label in [
                "Sign in ink",
                "Digital Sign",
                "Quick Sign",
                "Manage signatures",
            ] {
                assert_eq!(bounds(&mut app, &ctx, label).len(), 1, "{label}");
            }
            assert!(bounds(&mut app, &ctx, "Use default").is_empty());
            let at = bounds(&mut app, &ctx, "Manage signatures")[0];
            click(&mut app, &ctx, at);
            assert!(app.digital.open);
            assert!(!bounds(&mut app, &ctx, "New ink signature…").is_empty());
            assert!(bounds(&mut app, &ctx, "Use my default ink signature").is_empty());
            assert!(bounds(&mut app, &ctx, "Reusable styles").is_empty());
            let at = bounds(&mut app, &ctx, "Digital signatures")[0];
            click(&mut app, &ctx, at);
            assert!(!bounds(&mut app, &ctx, "Create a signature").is_empty());
            assert!(bounds(&mut app, &ctx, "Review options after drawing").is_empty());
            let at = bounds(&mut app, &ctx, "Close window")[0];
            click(&mut app, &ctx, at);

            let mut ink = mypdf_milestone0::assets::Asset::new(
                "My ink",
                mypdf_milestone0::annotations::Kind::Text {
                    text: "Test".into(),
                },
                Default::default(),
                2.,
            );
            ink.signature = true;
            app.editor.library.as_mut().unwrap().put(ink).unwrap();
            app.digital.preview_identities(digital::Panel::Ink);
            app.digital.open = false;
            app.action("sign_manage", &ctx);
            let at = bounds(&mut app, &ctx, "Make default")[0];
            click(&mut app, &ctx, at);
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
            // Placing from Settings should arm a preview in Sign, even from Read.
            let at = bounds(&mut app, &ctx, "Read")[0];
            click(&mut app, &ctx, at);
            assert!(app.editor.mode == editing::Mode::Read);
            app.action("settings", &ctx);
            let at = bounds(&mut app, &ctx, "Place signature")[0];
            click(&mut app, &ctx, at);
            assert!(app.editor.mode == editing::Mode::Sign && !app.digital.open);
            assert!(app.signing_tool_selected("sign_ink") && app.workbench.paste.is_some());
            assert_eq!(app.tabs[0].session.as_ref().unwrap().revision(), 0);
            app.cancel_signing_tool();
            // An absent default opens the ink picker rather than dropping the action.
            app.editor.library.as_mut().unwrap().entries.clear();
            let at = bounds(&mut app, &ctx, "Sign in ink")[0];
            click(&mut app, &ctx, at);
            assert!(app.editor.signature_open);
            assert!(app.workbench.paste.is_none());
            app.editor.signature_open = false;
            let at = bounds(&mut app, &ctx, "Manage signatures")[0];
            click(&mut app, &ctx, at);
            assert!(app.digital.open && app.digital.panel == digital::Panel::Ink);
            assert!(app.editor.tool == editing::Tool::Select);
            assert_eq!(app.tabs[0].session.as_ref().unwrap().revision(), 0);
        }
    }

    #[test]
    fn preview_moves_with_mouse_touch_and_keys_before_discard_without_editing() {
        use super::super::tests::click_event;
        use egui::{Event, Key, Modifiers, TouchPhase};
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.new_blank(&ctx);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !app.active_document_ready() || app.tabs[0].capabilities.is_none() {
            assert!(std::time::Instant::now() < deadline);
            frame(&mut app, &ctx, vec![]);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let id = app.tabs[0].id;
        let original = app.tabs[0].bytes.clone();
        app.digital.preview_identities(digital::Panel::Sign);
        app.digital.open = false;
        app.sidebar = false;
        app.tabs[0].zoom = Zoom::Scale(1.5);
        app.sign_in_area();
        app.editor.select_tool(editing::Tool::Select);
        app.editor.pending_sign_rect = Some((id, 0, [100., 110., 340., 182.]));
        let cancel = "Cancel signature placement";
        assert_eq!(bounds(&mut app, &ctx, cancel).len(), 1);
        // Creating four test identities is synchronous. Give the asynchronous
        // preview its own deadline, independent of PDF opening and fixture setup.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !app.digital.previews_ready() {
            assert!(
                std::time::Instant::now() < deadline,
                "signature preview did not render"
            );
            frame(&mut app, &ctx, vec![]);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let region = |app: &Viewer| app.signature_preview_region().unwrap().2;
        let start = region(&app);
        frame(
            &mut app,
            &ctx,
            vec![
                key(Key::ArrowRight, Modifiers::NONE),
                key(Key::ArrowDown, Modifiers::SHIFT),
            ],
        );
        let moved = region(&app);
        assert_eq!(
            moved,
            [start[0] + 1., start[1] + 10., start[2] + 1., start[3] + 10.]
        );
        for touch in [false, true] {
            frame(&mut app, &ctx, vec![]);
            let rect = ctx
                .read_response(egui::Id::new((id, 0usize, "signature_placement")))
                .unwrap()
                .rect;
            let press = rect.center() + vec2(-16., 7.);
            let before = region(&app);
            for (phase, delta) in [
                (TouchPhase::Start, vec2(0., 0.)),
                (TouchPhase::Move, vec2(21., 9.)),
                (TouchPhase::End, vec2(36., 18.)),
            ] {
                let pos = press + delta;
                let mut events = if phase == TouchPhase::Move {
                    vec![Event::PointerMoved(pos)]
                } else {
                    click_event(pos, phase == TouchPhase::Start)
                };
                if touch {
                    events.insert(
                        0,
                        Event::Touch {
                            device_id: egui::TouchDeviceId(1),
                            id: egui::TouchId(1),
                            phase,
                            pos,
                            force: None,
                        },
                    );
                    if phase == TouchPhase::End {
                        events.push(Event::PointerGone);
                    }
                }
                frame(&mut app, &ctx, events);
            }
            assert_eq!(
                region(&app),
                [
                    before[0] + 24.,
                    before[1] + 12.,
                    before[2] + 24.,
                    before[3] + 12.
                ],
                "touch={touch}"
            );
        }
        let at = bounds(&mut app, &ctx, cancel)[0];
        click(&mut app, &ctx, at);
        assert!(app.signature_preview_region().is_none() && !app.digital.open);
        for shortcut in [Key::Delete, Key::Escape] {
            app.quick_sign_in_area();
            app.editor.select_tool(editing::Tool::Select);
            app.editor.pending_sign_rect = Some((id, 0, start));
            frame(&mut app, &ctx, vec![]);
            assert!(app.digital.quick_review);
            frame(&mut app, &ctx, vec![key(shortcut, Modifiers::NONE)]);
            assert!(!app.digital.quick_review && app.signature_preview_region().is_none());
        }
        assert!(!app.digital.busy);
        assert_eq!(app.tabs[0].bytes, original);
        assert_eq!(app.tabs[0].session.as_ref().unwrap().revision(), 0);
    }

    #[test]
    fn sign_mode_finds_fields_then_reviews_the_chosen_one_at_its_exact_position() {
        use mypdf_milestone0::form_design::{self, FieldType, Properties};
        use mypdf_milestone0::pages::{self, Operation};

        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        let page = mypdf_milestone0::convert::blank(500., 700.).unwrap();
        let pages = pages::apply(
            &page,
            &Operation::InsertBlank {
                at: 1,
                width: 500.,
                height: 700.,
            },
        )
        .unwrap();
        let region = [100., 120., 320., 170.];
        let mut approval = Properties::new(FieldType::Signature, "Approval");
        approval.caption = "Auditor approval".into();
        let (pdf, _) =
            form_design::add(&pages, 1, region, FieldType::Signature, &approval).unwrap();
        let mut reviewer = Properties::new(FieldType::Signature, "Reviewer");
        reviewer.caption.clear();
        let (pdf, _) = form_design::add(
            &pdf,
            1,
            [100., 320., 320., 370.],
            FieldType::Signature,
            &reviewer,
        )
        .unwrap();
        app.open_memory(PathBuf::from("Approval.pdf"), pdf, &ctx);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !app.active_document_ready() {
            assert!(std::time::Instant::now() < deadline);
            frame(&mut app, &ctx, vec![]);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(bounds(&mut app, &ctx, "Auditor approval · Approval").is_empty());
        let at = bounds(&mut app, &ctx, "Sign")[0];
        click(&mut app, &ctx, at);
        while app.tabs[0].empty_signature_fields().next().is_none() {
            assert!(std::time::Instant::now() < deadline);
            frame(&mut app, &ctx, vec![]);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let go = bounds(&mut app, &ctx, "Go to field · p. 2");
        assert_eq!(go.len(), 1);
        let output = frame(&mut app, &ctx, vec![]);
        assert!(
            output
                .platform_output
                .accesskit_update
                .unwrap()
                .nodes
                .iter()
                .any(|(_, node)| node.value() == Some("2 empty signature fields"))
        );
        assert_eq!(app.tabs[0].page, 0, "Showing fields must not move the PDF");
        click(&mut app, &ctx, go[0]);
        let arm = bounds(&mut app, &ctx, "Digital Sign")[0];
        assert_eq!(app.tabs[0].page, 1);
        assert!(!app.digital.open && !app.digital.busy);
        assert!(app.signature_preview_region().is_none());
        click(&mut app, &ctx, arm);
        app.inspector = false;
        assert_eq!(bounds(&mut app, &ctx, "Sign · Reviewer").len(), 1);
        let output = frame(&mut app, &ctx, vec![]);
        let painted = |label: &str| {
            output
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == label))
        };
        assert!(painted("Auditor approval"));
        assert!(!painted("Sign here"));
        let field = bounds(&mut app, &ctx, "Auditor approval · Approval")[0];
        click(&mut app, &ctx, field);
        assert_eq!(
            app.signature_preview_region(),
            Some((app.tabs[0].id, 1, region))
        );
        assert!(app.digital_docked());
        assert!(app.inspector);
        assert!(bounds(&mut app, &ctx, "Auditor approval · Approval").is_empty());
        let float = bounds(&mut app, &ctx, "Float right panel")[0];
        click(&mut app, &ctx, float);
        let minimize = bounds(&mut app, &ctx, "Minimize Inspector to toolbar")[0];
        click(&mut app, &ctx, minimize);
        assert!(bounds(&mut app, &ctx, "Dock right panel").is_empty());
        assert!(!app.inspector && app.digital_docked());
        frame(
            &mut app,
            &ctx,
            vec![key(egui::Key::ArrowRight, egui::Modifiers::SHIFT)],
        );
        assert_eq!(
            app.signature_preview_region(),
            Some((app.tabs[0].id, 1, region))
        );
        let reopen = bounds(&mut app, &ctx, "Show Inspector · Digital signature")[0];
        click(&mut app, &ctx, reopen);
        assert_eq!(bounds(&mut app, &ctx, "Dock right panel").len(), 1);
        assert_eq!(
            app.signature_preview_region(),
            Some((app.tabs[0].id, 1, region))
        );
        // A tap on a fixed field with Quick Sign armed must not bypass approval.
        let close = bounds(&mut app, &ctx, "Cancel signature placement")[0];
        click(&mut app, &ctx, close);
        app.inspector = false;
        app.digital.preview_identities(digital::Panel::Sign);
        app.quick_sign_in_area();
        let fixed = bounds(&mut app, &ctx, "Auditor approval · Approval")[0];
        click(&mut app, &ctx, fixed);
        assert!(app.digital.quick_review && !app.digital.busy && !app.digital.open);
        assert!(app.digital.fixed_signature_field());
        assert_eq!(
            app.signature_preview_region(),
            Some((app.tabs[0].id, 1, region))
        );
        let close = bounds(&mut app, &ctx, "Cancel signature placement")[0];
        click(&mut app, &ctx, close);
        assert!(!app.digital.quick_review && !app.digital.busy);
        assert_eq!(app.tabs[0].session.as_ref().unwrap().revision(), 0);
    }

    #[test]
    fn field_navigation_keeps_a_single_row_and_an_accessible_destination() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let _app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        let label = "Go to field · p. 3";
        for width in [240., 1100.] {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(width, 120.))),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        ui.spacing_mut().interact_size.y = ui::control_height();
                        let row = ui.horizontal(|ui| {
                            workflow_message(
                                ui,
                                "1 empty signature field",
                                "Choose a highlighted field to review your signature.",
                                Some(ActionButton::new(Icon::Right, label).primary()),
                            )
                        });
                        assert!(row.response.rect.height() <= ui::control_height() + 1.);
                        assert!(
                            row.response.rect.width() <= width + 1.,
                            "{width}: {:?}",
                            row.response.rect
                        );
                    });
            });
            let nodes = output.platform_output.accesskit_update.unwrap().nodes;
            let button = nodes
                .iter()
                .find(|(_, n)| n.label() == Some(label))
                .unwrap();
            let button_width = button.1.bounds().unwrap().width() as f32;
            if width < 300. {
                assert_eq!(button_width, ui::control_height());
            } else {
                assert!(button_width > ui::control_height());
            }
        }
    }
}
