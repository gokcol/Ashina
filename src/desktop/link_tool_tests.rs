//! Drive the whole desktop frame so Edit's normal text and image tools must
//! yield to the link gesture, and the dialog must keep keyboard focus.
use crate::desktop::tests::{click_event, key, test_button_center};
use crate::desktop::{Viewer, Zoom, editing};
use eframe::{App, egui};
use egui::{Rect, pos2, vec2};
use mypdf_milestone0::{convert, navigation, pages};
use std::time::{Duration, Instant};

struct LinkUi {
    app: Viewer,
    ctx: egui::Context,
}

impl LinkUi {
    fn new() -> Self {
        let pdf = pages::apply(
            &convert::blank(600., 800.).unwrap(),
            &pages::Operation::InsertBlank {
                at: 1,
                width: 600.,
                height: 800.,
            },
        )
        .unwrap();
        Self::with_pdf(pdf)
    }

    fn with_pdf(pdf: Vec<u8>) -> Self {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.open_memory("Link test.pdf".into(), pdf, &ctx);
        app.editor.mode = editing::Mode::Edit;
        app.tabs[0].zoom = Zoom::Page;
        let mut ui = Self { app, ctx };
        ui.wait(|app| app.active_document_ready() && app.tabs[0].session.is_some());
        ui
    }

    fn frame(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
        self.ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1200., 900.))),
                events,
                ..Default::default()
            },
            |ctx| self.app.update(ctx, &mut eframe::Frame::_new_kittest()),
        )
    }

    fn wait(&mut self, ready: impl Fn(&Viewer) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(15);
        while !ready(&self.app) {
            assert!(Instant::now() < deadline, "{:?}", self.app.status);
            self.frame(vec![]);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn settle(&mut self) {
        for _ in 0..4 {
            self.frame(vec![]);
        }
    }

    fn click(&mut self, label: &str) {
        self.settle();
        let at = test_button_center(&self.frame(vec![]), label);
        for pressed in [true, false] {
            self.frame(click_event(at, pressed));
        }
    }

    fn activate(&mut self) -> Rect {
        self.click("Insert");
        self.click("Link");
        self.settle();
        let id = egui::Id::new((self.app.tabs[0].id, 0_usize, "add_link"));
        self.ctx.read_response(id).expect("Link owns the page").rect
    }

    fn place(&mut self) {
        let page = self.activate();
        // Drag backwards at a non-unit zoom. Persisted bounds must still be
        // ordered and measured in PDF points from the page's top left.
        let from = page.min + page.size() * 0.5;
        let to = page.min + page.size() * 0.25;
        self.frame(click_event(from, true));
        self.frame(vec![egui::Event::PointerMoved(to)]);
        self.frame(click_event(to, false));
        self.settle();
        assert!(self.ctx.memory(|m| m.top_modal_layer().is_some()));
        assert!(!self.app.content.text_editor_active());
    }

    fn type_value(&mut self, value: &str) {
        self.settle();
        let mut events = key(egui::Key::A, egui::Modifiers::COMMAND);
        events.push(egui::Event::Text(value.into()));
        self.frame(events);
    }

    fn follow_in_read(&mut self) {
        self.click("Read");
        self.settle();
        let id = egui::Id::new((self.app.tabs[0].id, 0_usize, "link", 0_usize));
        let ctx = self.ctx.clone();
        self.wait(|_| ctx.read_response(id).is_some());
        let pos = self.ctx.read_response(id).unwrap().rect.center();
        for down in [true, false] {
            self.frame(click_event(pos, down));
        }
        self.settle();
    }

    fn saved_link(&mut self) -> navigation::Link {
        self.wait(|app| !app.content.busy);
        let session = self.app.tabs[0].session.as_ref().unwrap();
        let links = navigation::links(&session.snapshot_bytes().unwrap()).unwrap();
        assert_eq!(links.len(), 1, "{:?}", self.app.status);
        assert_eq!(links[0].page, 0);
        links.into_iter().next().unwrap()
    }

    fn assert_link(&mut self, target: navigation::Target) {
        let link = self.saved_link();
        assert_eq!(link.target, target);
        for (actual, expected) in link.rect.into_iter().zip([150., 200., 300., 400.]) {
            assert!((actual - expected).abs() < 1., "{:?}", link.rect);
        }
    }
}

#[test]
fn link_click_targets_only_the_tapped_word_without_rewriting_text() {
    let mut ui = LinkUi::with_pdf(convert::text_to_pdf("Guide overview", false).unwrap());
    ui.wait(|app| app.tabs[0].index_done);
    let page = ui.activate();
    let tab = &ui.app.tabs[0];
    let text = tab.text[0].as_ref().unwrap();
    let [l, t, r, b] = text.glyphs[1].rect;
    let next = text.glyphs.last().unwrap().rect;
    let scale = page.width() / tab.pages[0].width;
    let at = page.min + vec2(l + r, t + b) * (scale / 2.);
    for pressed in [true, false] {
        ui.frame(click_event(at, pressed));
    }
    ui.type_value("https://example.org/guide");
    ui.click("Add link");
    let [left, top, right, bottom] = ui.saved_link().rect;
    assert!(left <= l + 0.1 && right >= r - 0.1 && top < b && bottom > t);
    assert!(
        right < next[0],
        "The adjacent word must not become clickable"
    );
    let session = ui.app.tabs[0].session.as_ref().unwrap();
    assert!(
        String::from_utf8(
            convert::export_text(&session.source, &[0], convert::Format::Text).unwrap()
        )
        .unwrap()
        .contains("Guide overview")
    );
}

#[test]
fn link_dialog_cancel_close_and_escape_leave_no_document_change() {
    let mut ui = LinkUi::new();
    for label in ["Cancel", "Close dialog"] {
        ui.place();
        ui.type_value("https://example.org/");
        ui.click(label);
        ui.settle();
        assert!(ui.ctx.memory(|m| m.top_modal_layer().is_none()));
    }
    ui.place();
    ui.frame(key(egui::Key::Escape, egui::Modifiers::NONE));
    ui.settle();
    assert!(ui.ctx.memory(|m| m.top_modal_layer().is_none()));
    let session = ui.app.tabs[0].session.as_ref().unwrap();
    assert_eq!(session.revision(), 0);
    assert!(session.undo_label().is_none());
    assert!(!ui.app.content.busy);
}

#[test]
fn web_link_is_one_undoable_edit_and_survives_redo() {
    let mut ui = LinkUi::new();
    ui.place();
    let url = "https://example.org/guide";
    ui.type_value(url);
    ui.frame(key(egui::Key::Enter, egui::Modifiers::NONE));
    ui.assert_link(navigation::Target::Uri(url.into()));
    ui.app.editor_undo(false);
    let session = ui.app.tabs[0].session.as_ref().unwrap();
    assert!(navigation::links(&session.source).unwrap().is_empty());
    assert!(session.undo_label().is_none());
    ui.app.editor_undo(true);
    ui.assert_link(navigation::Target::Uri(url.into()));
    ui.follow_in_read();
    assert_eq!(ui.app.link_confirm.as_deref(), Some(url));
}

#[test]
fn email_and_page_links_use_mailto_and_one_based_destinations() {
    let mut ui = LinkUi::new();
    ui.place();
    ui.click("Email");
    ui.type_value("editor@example.org");
    ui.click("Add link");
    ui.assert_link(navigation::Target::Uri("mailto:editor@example.org".into()));
    ui.follow_in_read();
    assert_eq!(
        ui.app.link_confirm.as_deref(),
        Some("mailto:editor@example.org")
    );

    let mut ui = LinkUi::new();
    ui.place();
    ui.click("Page");
    ui.type_value("3");
    ui.frame(key(egui::Key::Enter, egui::Modifiers::NONE));
    assert!(ui.ctx.memory(|m| m.top_modal_layer().is_some()));
    assert!(!ui.app.content.busy);
    ui.type_value("2");
    ui.click("Add link");
    ui.assert_link(navigation::Target::Page(1));
    ui.follow_in_read();
    assert_eq!(ui.app.tabs[0].page, 1);
}

#[test]
fn selection_uses_glyphs_from_the_active_document_only() {
    use super::{InlineTarget, InlineText, selected_text};
    use egui::text::{CCursor, CCursorRange};
    let mut ui = LinkUi::with_pdf(convert::text_to_pdf("A short guide", false).unwrap());
    ui.wait(|app| app.tabs[0].index_done);
    let tab = &ui.app.tabs[0];
    let page = tab.text[0].as_ref().unwrap();
    let draft = InlineText {
        key: (tab.id, tab.session.as_ref().unwrap().revision(), 0),
        target: InlineTarget::Run(0),
        original: "A short guide".into(),
        text: "A short guide".into(),
        rect: [0., 0., tab.pages[0].width, tab.pages[0].height],
        geometry: None,
        size: 12.,
        font: String::new(),
        focus: false,
        color: [0.; 3],
    };
    let id = egui::Id::new((tab.id, 0usize, "inline_existing_text"));
    let mut state = egui::text_edit::TextEditState::default();
    state
        .cursor
        .set_char_range(Some(CCursorRange::two(CCursor::new(2), CCursor::new(7))));
    state.store(&ui.ctx, id);
    let (source, [left, _, right, _]) = selected_text(&ui.ctx, tab, &draft).unwrap();
    assert_eq!(source, 0);
    assert!(left > page.glyphs.first().unwrap().rect[0]);
    assert!(right < page.glyphs.last().unwrap().rect[0]);
    let mut stale = draft;
    stale.key.1 += 1;
    assert!(selected_text(&ui.ctx, tab, &stale).is_none());
}

#[test]
fn destination_validation_stays_in_the_chosen_category() {
    use super::destination;
    use navigation::Target;
    assert_eq!(
        destination(0, "  example.org/guide ", 4),
        Some(Target::Uri("https://example.org/guide".into()))
    );
    assert_eq!(
        destination(1, "mailto:a@example.org", 4),
        Some(Target::Uri("mailto:a@example.org".into()))
    );
    for (kind, value) in [
        (0, "file:///tmp/a.pdf"),
        (0, "a@example.org"),
        (1, "https://example.org"),
        (1, "missing-at"),
        (2, "0"),
        (2, "5"),
    ] {
        assert!(destination(kind, value, 4).is_none(), "{value}");
    }
}

#[test]
fn starting_a_header_edit_cancels_link_placement() {
    let mut ui = LinkUi::new();
    ui.activate();
    ui.app
        .open_header_footer(mypdf_milestone0::header_footer::Kind::Text);
    ui.settle();
    assert!(ui.app.content.link.is_none());
    assert_eq!(ui.app.tabs[0].session.as_ref().unwrap().revision(), 0);
}

#[test]
fn switching_modes_or_documents_abandons_link_placement() {
    let mut ui = LinkUi::new();
    ui.activate();
    ui.app.editor.mode = editing::Mode::Read;
    ui.settle();
    assert!(ui.app.content.link.is_none());
    ui.app.editor.mode = editing::Mode::Edit;
    ui.activate();
    ui.app.open_memory(
        "Other.pdf".into(),
        convert::blank(500., 700.).unwrap(),
        &ui.ctx,
    );
    ui.settle();
    assert!(ui.app.content.link.is_none());
    assert_eq!(ui.app.tabs[0].session.as_ref().unwrap().revision(), 0);
}
