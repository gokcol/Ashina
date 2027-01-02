//! One-shot link placement. Nothing is written until the destination is confirmed.
use super::*;
use navigation::{Link, Target};

#[cfg(test)]
#[path = "link_tool_tests.rs"]
mod tests;

#[derive(Default)]
pub(in crate::desktop) struct LinkTool {
    document: (u64, u64),
    drag: Option<(usize, egui::Pos2)>,
    area: Option<(usize, [f32; 4])>,
    kind: usize,
    values: [String; 3],
    focus: bool,
}

fn destination(kind: usize, input: &str, count: usize) -> Option<Target> {
    let value = input.trim();
    if value.is_empty() {
        return None;
    }
    if kind == 2 {
        return value
            .parse::<usize>()
            .ok()
            .filter(|n| (1..=count).contains(n))
            .map(|n| Target::Page(n - 1));
    }
    let lower = value.to_ascii_lowercase();
    let uri = match kind {
        0 if lower.starts_with("https://") || lower.starts_with("http://") => value.to_owned(),
        0 if !value.contains([':', '@', '\\'])
            && value.split(['/', '?', '#']).next()?.contains('.') =>
        {
            format!("https://{value}")
        }
        1 if lower.starts_with("mailto:") => value.to_owned(),
        1 if !value.contains(':') => format!("mailto:{value}"),
        _ => return None,
    };
    navigation::valid_link_uri(&uri).then_some(Target::Uri(uri))
}

fn bounds(rects: impl IntoIterator<Item = [f32; 4]>, size: PageSize) -> Option<[f32; 4]> {
    let [l, t, r, b] = rects.into_iter().reduce(|a, b| {
        [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ]
    })?;
    let [l, t, r, b] = [l.max(0.), t.max(0.), r.min(size.width), b.min(size.height)];
    (r - l >= 1. && b - t >= 1.).then_some([l, t, r, b])
}

// Resolve a character selection against the PDF glyphs, not the editor's
// substitute font. Ambiguous selections fall back to explicit placement.
fn selected_text(ctx: &egui::Context, tab: &Tab, draft: &InlineText) -> Option<(usize, [f32; 4])> {
    let (id, revision, page) = draft.key;
    if id != tab.id || revision != tab.session.as_ref()?.revision() || draft.changed() {
        return None;
    }
    let mut selection = None;
    let editor = egui::Id::new((id, page, "inline_existing_text"));
    if let Some(state) = egui::text_edit::TextEditState::load(ctx, editor) {
        formatting::capture(&draft.text, &mut selection, state.cursor.char_range());
    }
    let chars = selection.filter(|r| !r.is_empty())?;
    let index = tab.text.get(page)?.as_ref()?;
    let selected = draft.text.get(chars.clone())?;
    if selected.trim().is_empty() || selected.contains('\n') {
        return None;
    }
    let range = context::indexed_copy_range(index, &draft.text, draft.bounds())
        .filter(|r| index.text.get(r.clone()) == Some(draft.text.as_str()))
        .map(|r| r.start + chars.start..r.start + chars.end)
        .or_else(|| context::indexed_copy_range(index, selected, draft.bounds()))?;
    Some((
        page,
        bounds(index.match_rects(&range), *tab.pages.get(page)?)?,
    ))
}

impl LinkTool {
    pub(in crate::desktop) fn cancel_drag(&mut self) {
        self.drag = None;
    }

    pub(in crate::desktop) fn overlay(
        &mut self,
        tab: &Tab,
        ui: &mut egui::Ui,
        page: usize,
        page_rect: Rect,
        scale: f32,
    ) {
        let Some(size) = tab.pages.get(page).copied() else {
            return;
        };
        let painter = ui
            .painter()
            .with_clip_rect(page_rect.intersect(ui.clip_rect()));
        let paint = |[l, t, r, b]: [f32; 4]| {
            let r = Rect::from_min_max(
                page_rect.min + vec2(l, t) * scale,
                page_rect.min + vec2(r, b) * scale,
            );
            painter.rect_filled(r, 2., theme::accent().gamma_multiply(0.14));
            ui::dashed_rect(&painter, r, theme::accent());
        };
        if let Some((source, rect)) = self.area {
            if source == page {
                paint(rect);
            }
            return;
        }
        let response = ui
            .interact(
                page_rect,
                egui::Id::new((tab.id, page, "add_link")),
                egui::Sense::click_and_drag(),
            )
            .on_hover_cursor(egui::CursorIcon::Crosshair);
        let point = |p: egui::Pos2| ((p - page_rect.min) / scale).to_pos2();
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
        {
            self.drag = Some((page, point(origin)));
        }
        if let Some((source, start)) = self.drag {
            if source != page {
                return;
            }
            let released = response.drag_stopped_by(egui::PointerButton::Primary);
            if let Some(to) = ui.input(|i| i.pointer.interact_pos()) {
                let r = Rect::from_two_pos(start, point(to));
                if let Some(rect) = bounds([[r.left(), r.top(), r.right(), r.bottom()]], size) {
                    paint(rect);
                    if released {
                        self.area = Some((page, rect));
                    }
                }
            }
            if released || !ui.input(|i| i.pointer.primary_down()) {
                self.drag = None;
            }
        } else if response.hovered() || response.clicked() {
            if let Some(pos) = response
                .interact_pointer_pos()
                .or_else(|| response.hover_pos())
                && let Some(word) =
                    text_selection::TextSelection::word_at(tab, page, point(pos).into())
                && let Some(rect) = bounds(word.rects(tab), size)
            {
                paint(rect);
                if response.clicked() {
                    self.area = Some((page, rect));
                }
            } else if response.hovered() {
                response.on_hover_text("Drag to create a link area");
            }
        }
    }
}

impl Viewer {
    fn link_document(&self) -> Option<(u64, u64)> {
        let tab = self.tabs.get(self.active)?;
        let session = tab.session.as_ref()?;
        (self.editor.mode == editing::Mode::Edit
            && !self.home.visible
            && self.comparison.is_none()
            && self.zen.is_none()
            && !self.organizer.busy
            && !self.content.busy
            && session.editable
            && !tab.signed
            && tab.signed_original.is_none()
            && tab.xfa.is_none()
            && !tab.pages.is_empty()
            && !self.table.has_editor(tab.id)
            && !self.table.chooser
            && !self.table.placing
            && !self.table.deferring_input()
            && !self.content.has_pending_text_change(tab.id)
            && self.content.after_text.is_none()
            && !self.content.image_nudge_pending(tab.id))
        .then(|| (tab.id, session.revision()))
    }

    pub(super) fn link_menu_item(&mut self, ui: &mut egui::Ui, width: f32) {
        let enabled = self.link_document().is_some();
        let button = ui::MenuItem::new(Icon::Link, "Link")
            .width(width)
            .selected(self.content.link.is_some())
            .tooltip("Add link · Click a word or drag an area");
        if ui
            .add_enabled(enabled, button)
            .on_disabled_hover_text("Finish pending edits and use an editable, unsigned PDF")
            .clicked()
        {
            ui.close();
            self.toggle_link_tool(ui.ctx());
        }
    }

    fn toggle_link_tool(&mut self, ctx: &egui::Context) {
        if self.content.link.take().is_some() {
            return;
        }
        let Some(document) = self.link_document() else {
            return;
        };
        let tab = &self.tabs[self.active];
        let area = self
            .content
            .existing
            .as_ref()
            .and_then(|draft| selected_text(ctx, tab, draft));
        self.finish_content_selection(ctx);
        if self.content.busy || self.content.pending_text().is_some() {
            return;
        }
        self.redaction.active = false;
        self.content.pending_text_hit = None;
        self.content.image_mode = false;
        self.editor.text_selection = None;
        self.editor.selection_handles = None;
        self.content.link = Some(LinkTool {
            document,
            area,
            focus: true,
            ..Default::default()
        });
        ctx.request_repaint();
    }

    pub(in crate::desktop) fn check_link_tool(&mut self, ctx: &egui::Context) {
        let Some(link) = &self.content.link else {
            return;
        };
        if Some(link.document) != self.link_document()
            || self.redaction.active
            || self.watermark.is_some()
            || self.file_insert.draft.is_some()
            || self.content.add_target.is_some()
            || self.content.image_mode
            || self.content.area_mode
            || self.workbench_owns_shortcuts()
            || (link.area.is_none()
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)))
        {
            self.content.link = None;
        }
    }

    pub(in crate::desktop) fn link_window(&mut self, ctx: &egui::Context) {
        let Some(link) = &self.content.link else {
            return;
        };
        let Some((page, rect)) = link.area else {
            return;
        };
        if self.link_document() != Some(link.document) {
            self.content.link = None;
            return;
        }
        let count = self.tabs[self.active].pages.len();
        let link = self.content.link.as_mut().unwrap();
        let mut cancel = false;
        let mut add = None;
        let modal = egui::Modal::new(egui::Id::new(("link_destination", link.document)))
            .backdrop_color(Color32::from_black_alpha(55))
            .frame(ui::modal_frame())
            .show(ctx, |ui| {
                ui.set_width(ui::dialog_width(ctx, 330.));
                ui::modal_close(ui, true);
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(30., 30.), egui::Sense::hover());
                    ui::badge(ui.painter(), r, Icon::Link, ui::Fill::Brand, Color32::WHITE);
                    ui::title(ui, "Add link", 17.);
                    ui.weak(format!("Page {}", page + 1));
                });
                ui.add_space(10.);
                if let Some(kind) = ui::segmented(ui, &["Web", "Email", "Page"], link.kind) {
                    link.kind = kind;
                    link.focus = true;
                }
                ui.add_space(8.);
                let page_hint = format!("Page number (1–{count})");
                let (label, hint, invalid) = match link.kind {
                    0 => (
                        "Web address",
                        "https://example.com",
                        "Enter a valid web address.",
                    ),
                    1 => (
                        "Email address",
                        "name@example.com",
                        "Enter a valid email address.",
                    ),
                    _ => (
                        page_hint.as_str(),
                        "1",
                        "Enter a page number in this document.",
                    ),
                };
                let value = &mut link.values[link.kind];
                let response = ui::field(ui, label, |ui| {
                    ui.add(
                        egui::TextEdit::singleline(value)
                            .id_salt(("target", link.kind))
                            .char_limit(2001)
                            .hint_text(hint)
                            .margin(ui::FIELD_MARGIN)
                            .desired_width(f32::INFINITY),
                    )
                });
                if std::mem::take(&mut link.focus) {
                    response.request_focus();
                }
                let target = destination(link.kind, value, count);
                let enter = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if target.is_none() && !value.is_empty() {
                    ui.colored_label(theme::danger(), invalid);
                }
                if enter && target.is_none() {
                    response.request_focus();
                }
                ui::dialog_footer(ui, |ui| {
                    let apply = ui
                        .add_enabled(
                            target.is_some(),
                            ActionButton::new(Icon::Check, "Add link").primary(),
                        )
                        .clicked();
                    cancel = ui.add(ActionButton::new(Icon::Close, "Cancel")).clicked();
                    if apply || enter {
                        add = target;
                    }
                });
            });
        self.editor.text_editing = true;
        if cancel || ui::cancelled(&modal) {
            self.content.link = None;
        } else if let Some(target) = add {
            self.content_change(ctx, Edit::AddLink(Link { page, rect, target }));
            if self.content.busy {
                self.content.link = None;
            }
        }
    }
}
