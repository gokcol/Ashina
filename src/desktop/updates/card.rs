//! One modal owns the information views. No tab, selection or document state lives here.
use super::*;

const SUPPORT: &str = "mailto:orhan.gokcol@hotmail.com";

#[derive(Clone, Copy)]
enum Action {
    Show(View),
    Check,
    Install,
    Store(&'static str),
}

fn version() -> String {
    format!("Version {} · Build {}", release::VERSION, release::BUILD)
}

impl State {
    pub(in crate::desktop) fn settings(&mut self, ui: &mut egui::Ui) -> Option<&'static str> {
        let mut action = None;
        ui.horizontal_wrapped(|ui| {
            ui.weak(version());
            if ui
                .add(ActionButton::new(Icon::Sparkle, command::WHATS_NEW_LABEL))
                .clicked()
            {
                action = Some("whats_new");
            }
            if ui
                .add(ActionButton::new(Icon::Reload, self.edition.check_label()))
                .clicked()
            {
                action = Some("check_updates");
            }
        });
        self.schedule(ui);
        action
    }

    fn schedule(&mut self, ui: &mut egui::Ui) {
        if !self.edition.can_check() {
            ui.weak(self.edition.check_detail());
            return;
        }
        if ui
            .checkbox(
                &mut self.prefs.automatic,
                "Check daily while Ashina is open",
            )
            .changed()
        {
            if !self.prefs.automatic {
                self.prefs.pending_notice = false;
            }
            self.next_tick = Instant::now();
            self.persist();
        }
        if let Some(error) = &self.preference_error {
            ui.colored_label(theme::danger(), error);
        }
    }

    pub(super) fn badge(&mut self, ctx: &egui::Context, home: bool) {
        let update = self.prefs.pending_notice;
        if !update && (!home || self.prefs.seen_notes == release::VERSION) {
            return;
        }
        egui::Area::new(egui::Id::new("update_notification"))
            .anchor(egui::Align2::RIGHT_BOTTOM, vec2(-16., -48.))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .corner_radius(14)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (icon, label, view) = if update {
                                (Icon::Reload, "Update available", View::Update)
                            } else {
                                (Icon::Sparkle, command::WHATS_NEW_LABEL, View::Notes)
                            };
                            if ui.add(ActionButton::new(icon, label)).clicked() {
                                self.show(view);
                            }
                            if ui
                                .add(ActionButton::new(Icon::Close, "Later").compact())
                                .clicked()
                            {
                                if update {
                                    self.acknowledge();
                                } else {
                                    self.dismiss_notes();
                                }
                            }
                        });
                    });
            });
    }

    pub(super) fn window_with_store(
        &mut self,
        ctx: &egui::Context,
        unsaved: bool,
        video_topic: &'static str,
        open_store: impl FnOnce(Option<isize>, &str) -> Result<(), String>,
    ) {
        let Some(view) = self.view else { return };
        let mut close = false;
        let mut action = None;
        let modal = egui::Modal::new(egui::Id::new(("ashina_information", view)))
            .frame(ui::modal_frame().inner_margin(16))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = vec2(8., 5.);
                let preferred = if view == View::About { 398. } else { 462. };
                ui.set_width((ctx.content_rect().width() - 54.).clamp(230., preferred));
                self.header(ui, view);
                ui.add_space(4.);
                let reserve = ui.min_rect().height() + 94. + ui::control_height();
                ui::dialog_scroll(ui, "info_body", 460., reserve, |ui| {
                    action = match view {
                        View::About => self.about(ui),
                        View::Help => help(ui, video_topic),
                        View::Notes => {
                            highlights::show(ui, self.edition);
                            self.review(ui)
                        }
                        View::Update => self.update_body(ui, unsaved),
                        View::Privacy => {
                            privacy(ui);
                            None
                        }
                    };
                    if let Some(error) = &self.action_error {
                        ui.colored_label(theme::danger(), error);
                    }
                });
                ui::dialog_footer(ui, |ui| {
                    close = ui
                        .add(ActionButton::new(Icon::Close, "Close").primary())
                        .clicked();
                    if matches!(view, View::Privacy | View::Notes | View::Update)
                        && ui.available_width() > 274.
                        && ui.add(ActionButton::new(Icon::Info, "About")).clicked()
                    {
                        action = Some(Action::Show(View::About));
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(self.edition.label())
                                .size(12.)
                                .color(theme::muted()),
                        );
                    });
                });
            });
        if close || modal.should_close() {
            self.view = None;
            return;
        }
        match action {
            Some(Action::Show(view)) => self.show(view),
            Some(Action::Check) => self.check(ctx),
            Some(Action::Install) => {
                #[cfg(all(target_os = "macos", not(feature = "mac-app-store")))]
                if let Err(error) = super::super::mac_updater::check(ctx, false) {
                    self.action_error = Some(error);
                } else {
                    self.view = None;
                }
            }
            Some(Action::Store(uri)) => {
                if open_store(self.window_handle, uri).is_err() {
                    // No registered handler. Fall back only to this product's official listing.
                    ctx.open_url(egui::OpenUrl::new_tab(release::STORE_WEB_URL));
                }
            }
            None => {}
        }
    }

    fn header(&mut self, ui: &mut egui::Ui, view: View) {
        let about = view == View::About;
        let title = match view {
            View::About => "Ashina",
            View::Help => command::HELP_LABEL,
            View::Notes => command::WHATS_NEW_LABEL,
            View::Update => "Ashina updates",
            View::Privacy => "Privacy",
        };
        let small = ui.available_width() < 340.;
        egui::Frame::new()
            .fill(theme::accent_soft())
            .inner_margin(10)
            .corner_radius(12)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui::modal_close(ui, true);
                ui.horizontal(|ui| {
                    let size = if small {
                        36.
                    } else if about {
                        64.
                    } else {
                        48.
                    };
                    let (icon, _) = ui.allocate_exact_size(vec2(size, size), egui::Sense::hover());
                    ui::logo(ui.painter(), icon);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.;
                        let width = ui.available_width();
                        ui.set_max_width(width - ui::control_height() + 8.);
                        ui.label(
                            RichText::new(title)
                                .font(ui::bold(
                                    ui,
                                    if small {
                                        17.
                                    } else if about {
                                        23.
                                    } else {
                                        20.
                                    },
                                ))
                                .color(theme::ink()),
                        );
                        if about {
                            ui.label(
                                RichText::new("PDF editing and annotation")
                                    .size(13.)
                                    .color(theme::muted()),
                            );
                        }
                        ui.set_max_width(width);
                        if about {
                            self.copy_version(ui);
                        } else {
                            ui.label(RichText::new(version()).color(theme::muted()).size(12.));
                        }
                    });
                });
            });
    }

    fn copy_version(&mut self, ui: &mut egui::Ui) {
        let copied = self.copied_until.is_some_and(|t| Instant::now() < t);
        let text = if copied {
            "Copied".to_owned()
        } else {
            version()
        };
        let font = FontId::proportional(12.);
        let color = theme::accent();
        let line = ui
            .painter()
            .layout(text, font, color, ui.available_width() - 25.);
        let size = vec2(line.size().x + 25., ui::target_size(26.).max(line.size().y));
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
        let label = "Copy version and build";
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_value(version()));
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
        if response.hovered() || response.has_focus() {
            ui.painter()
                .rect_filled(rect.expand2(vec2(3., 0.)), 6, theme::hover());
        }
        ui.painter().galley(
            rect.left_center() - vec2(0., line.size().y / 2.),
            line,
            color,
        );
        let mark = Rect::from_center_size(rect.right_center() - vec2(10., 0.), vec2(15., 15.));
        ui::draw_icon(
            ui.painter(),
            mark,
            if copied { Icon::Check } else { Icon::Copy },
            color,
        );
        if response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(label)
            .clicked()
        {
            ui.ctx().copy_text(format!("Ashina · {}", version()));
            let duration = Duration::from_millis(1600);
            self.copied_until = Some(Instant::now() + duration);
            ui.ctx().request_repaint_after(duration);
        }
    }

    fn about(&self, ui: &mut egui::Ui) -> Option<Action> {
        let mut action = None;
        if row(
            ui,
            Icon::Sparkle,
            theme::accent(),
            command::WHATS_NEW_LABEL,
            "Highlights of this version",
            false,
        ) {
            action = Some(Action::Show(View::Notes));
        }
        ui.separator();
        if row(
            ui,
            Icon::Reload,
            theme::success(),
            self.edition.check_label(),
            self.edition.check_detail(),
            self.edition == Edition::MacAppStore,
        ) {
            action = Some(Action::Check);
        }
        action = self.review(ui).or(action);
        ui.add_space(4.);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("Developed by Orhan Gökçöl")
                    .color(theme::muted())
                    .size(12.),
            );
            ui.hyperlink_to("Support", SUPPORT);
            if ui.link("Privacy").clicked() {
                action = Some(Action::Show(View::Privacy));
            }
        });
        action
    }

    fn review(&self, ui: &mut egui::Ui) -> Option<Action> {
        let destination = self.edition.review_url()?;
        ui.separator();
        if row(
            ui,
            Icon::Star,
            theme::warning(),
            self.edition.review_label(),
            self.edition.review_detail(),
            true,
        ) {
            if self.edition == Edition::MicrosoftStore {
                return Some(Action::Store(destination));
            }
            ui.ctx().open_url(egui::OpenUrl::new_tab(destination));
        }
        None
    }

    fn update_body(&mut self, ui: &mut egui::Ui, unsaved: bool) -> Option<Action> {
        let mut action = None;
        let store = matches!(self.edition, Edition::MicrosoftStore | Edition::Sideloaded);
        let report = self.prefs.cached.as_ref();
        let available = report.and_then(|r| r.available.as_ref());
        if self.pending.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui::title(ui, "Checking for updates…", 16.);
            });
        } else if let Some(error) = &self.error {
            ui::title(ui, "Unable to check for updates", 16.);
            ui.colored_label(theme::danger(), error);
        } else if let Some(update) = available {
            let title = update.version.as_ref().map_or_else(
                || "Update available".into(),
                |v| format!("Version {v} is available"),
            );
            ui::title(ui, &title, 16.);
        } else if let Some(report) = report {
            ui::title(
                ui,
                if store {
                    "No update reported"
                } else {
                    "You’re up to date"
                },
                16.,
            );
            ui.weak(format!("Last result from {}", report.channel.label()));
        } else if self.edition.can_check() {
            ui::title(ui, "Check for updates", 16.);
        }
        ui.horizontal_wrapped(|ui| {
            if self.edition.can_check() {
                let label = if self.error.is_some() {
                    "Retry"
                } else {
                    "Check now"
                };
                if ui
                    .add_enabled(
                        self.pending.is_none(),
                        ActionButton::new(Icon::Reload, label),
                    )
                    .clicked()
                {
                    action = Some(Action::Check);
                }
            }
            if store {
                let label = if available.is_some() {
                    "Update through Microsoft Store"
                } else {
                    "Open Microsoft Store"
                };
                if ui
                    .add_enabled(!unsaved, ActionButton::new(Icon::Export, label).primary())
                    .clicked()
                {
                    action = Some(Action::Store(release::STORE_URL));
                }
            } else if self.edition == Edition::Direct {
                if let (Some(report), Some(update)) = (report, available) {
                    if matches!(report.channel, Channel::MacArm | Channel::MacIntel) {
                        if ui
                            .add_enabled(
                                !unsaved,
                                ActionButton::new(Icon::Export, "Download and Install…").primary(),
                            )
                            .clicked()
                        {
                            action = Some(Action::Install);
                        }
                    } else if let Some(page) =
                        release::windows_release_page(report.channel, &update.url)
                        && ui
                            .add(ActionButton::new(Icon::Export, "View Windows release").primary())
                            .clicked()
                    {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(page));
                    }
                }
                ui.hyperlink_to("GitHub releases", release::RELEASES_URL);
            }
        });
        if unsaved
            && (store
                || report.is_some_and(|r| {
                    matches!(r.channel, Channel::MacArm | Channel::MacIntel) && available.is_some()
                }))
        {
            ui.weak("Save your open documents before updating.");
        }
        if let Some(update) = available.filter(|a| !a.notes.trim().is_empty()) {
            ui.separator();
            // Remote notes are plain text, never clickable markup.
            ui.add(egui::Label::new(&update.notes).wrap());
        }
        ui.separator();
        self.schedule(ui);
        action
    }
}

fn row(
    ui: &mut egui::Ui,
    icon: Icon,
    tint: Color32,
    title: &str,
    detail: &str,
    external: bool,
) -> bool {
    let width = ui.available_width();
    let text_width = (width - 82.).max(80.);
    let heading = ui
        .painter()
        .layout(title.into(), ui::strong(ui, 14.), theme::ink(), text_width);
    let description = detail;
    let detail = ui.painter().layout(
        detail.into(),
        FontId::proportional(12.),
        theme::muted(),
        text_width,
    );
    let height = heading.size().y + detail.size().y + 3.;
    let (rect, response) =
        ui.allocate_exact_size(vec2(width, (height + 16.).max(54.)), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), title)
    });
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_description(description));
    let center = rect.center();
    let painter = ui.painter();
    if response.hovered() || response.has_focus() {
        painter.rect_filled(rect, 10, theme::hover());
        if response.has_focus() {
            painter.rect_stroke(
                rect.shrink(1.),
                10,
                Stroke::new(1.5, theme::accent()),
                egui::StrokeKind::Inside,
            );
        }
    }
    let tile = Rect::from_center_size(pos2(rect.left() + 25., center.y), vec2(34., 34.));
    painter.rect_filled(tile, 10, tint.gamma_multiply(0.14));
    ui::draw_icon(painter, tile.shrink(7.), icon, tint);
    let origin = pos2(rect.left() + 53., center.y - height / 2.);
    let offset = heading.size().y + 3.;
    painter.galley(origin, heading, theme::ink());
    painter.galley(origin + vec2(0., offset), detail, theme::muted());
    let arrow = Rect::from_center_size(pos2(rect.right() - 16., center.y), vec2(15., 15.));
    if external {
        let stroke = Stroke::new(1.5, theme::muted());
        painter.line_segment(
            [
                arrow.left_bottom() + vec2(2., -2.),
                arrow.right_top() - vec2(2., -2.),
            ],
            stroke,
        );
        painter.line_segment(
            [
                arrow.left_top() + vec2(4., 2.),
                arrow.right_top() + vec2(-2., 2.),
            ],
            stroke,
        );
        painter.line_segment(
            [
                arrow.right_top() + vec2(-2., 2.),
                arrow.right_bottom() - vec2(2., 4.),
            ],
            stroke,
        );
    } else {
        ui::draw_icon(painter, arrow, Icon::Right, theme::muted());
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

fn help(ui: &mut egui::Ui, video_topic: &'static str) -> Option<Action> {
    if row(
        ui,
        Icon::Play,
        theme::accent(),
        command::VIDEOS_LABEL,
        "Open lessons for your current task and download practice PDFs.",
        true,
    ) {
        open_video_tutorials(ui.ctx(), video_topic);
    }
    ui.separator();
    let modifier = if cfg!(target_os = "macos") {
        "⌘"
    } else {
        "Ctrl+"
    };
    ui.label(format!(
        "Press {modifier}K to find a tool by name or {modifier}F to search the PDF."
    ));
    ui.add_space(4.);
    for (title, body) in [
        (
            "Read and navigate",
            "Open the Navigation panel and select a page thumbnail. Use the bottom toolbar to fit the page to the window or its width.",
        ),
        (
            "Highlight and annotate",
            "In Read, select text and right-click or touch and hold. Choose Highlight or add a note. Use Annotate for comments, stamps and text boxes.",
        ),
        (
            "Edit text and images",
            "In Edit, click existing text to type, or drag around several lines. Drag a selection to move it. Click outside to finish the edit.",
        ),
        (
            "Sign a PDF",
            "Choose Sign, then Digital Sign. Click or drag to place the preview. Move it with the arrow keys and confirm before signing. Use Sign in ink for handwriting.",
        ),
        (
            "Save or recover a document",
            "Use Save As to keep the original. To review unsaved copies, choose View → Document Recovery. Open a copy and check it before saving.",
        ),
    ] {
        egui::CollapsingHeader::new(RichText::new(title).font(ui::strong(ui, 14.))).show(
            ui,
            |ui| {
                ui.label(body);
            },
        );
    }
    ui.separator();
    ui.collapsing("Credits and disclaimer", |ui| {
        ui.label(RichText::new(menu::ABOUT).size(12.).color(theme::muted()));
    });
    let mut action = None;
    ui.horizontal_wrapped(|ui| {
        ui.hyperlink_to("Support", SUPPORT);
        if ui.link("Privacy").clicked() {
            action = Some(Action::Show(View::Privacy));
        }
        if ui.link(command::ABOUT_LABEL).clicked() {
            action = Some(Action::Show(View::About));
        }
    });
    action
}

fn privacy(ui: &mut egui::Ui) {
    for paragraph in include_str!("../../../PRIVACY.md").split("\n\n").skip(1) {
        if let Some(title) = paragraph.strip_prefix("## ") {
            ui::title(ui, title, 15.);
        } else {
            let paragraph = if paragraph.starts_with("- ") {
                paragraph.replace("- ", "• ")
            } else {
                paragraph.replace('\n', " ")
            };
            ui.label(paragraph.replace('`', ""));
        }
    }
}
