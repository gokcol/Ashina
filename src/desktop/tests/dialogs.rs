//! Exercise the full event loop, including layers that can intercept a visible control.
use super::*;

#[derive(Debug, Clone, Copy)]
enum Dismiss {
    Mouse,
    Touch,
    Escape,
    Cancel,
}

fn open(app: &mut Viewer, ctx: &egui::Context, action: &str) {
    match action {
        "ocr_choose" => app.ocr_confirm = true,
        "ocr_error" => app.ocr_error = Some("Test error. ".repeat(400)),
        "ocr_result" => {
            app.ocr_result = Some(recognize::Results::new(
                app.tabs[0].id,
                "Sample.pdf".into(),
                mypdf_milestone0::ocr::Report {
                    pages: 1,
                    skipped: 0,
                    lines: 1,
                    text: vec![(0, "Example".into())],
                },
            ))
        }
        "collection" => app.editor.collections.open("Stamps"),
        "new_id" => app.digital.preview_new_id(),
        "import_id" => app.digital.preview_import_id(),
        "asset_details" => app.editor.preview_asset_details(),
        "store_update" => app
            .updates
            .preview_available(mypdf_milestone0::updates::Channel::Store),
        "crop" => app.preview_crop_dialog(ctx),
        "ocr_progress" => {
            app.ocr_progress = Some(Arc::new(recognize::Progress::default()));
            app.content.busy = true;
        }
        "quick_prompt" => app.digital.preview_quick_prompt(),
        "handwritten" => app.editor.open_signature(),
        "artwork" => app.editor.create_stamp_prompt(),
        "form_layout" => {
            app.forms.layout_dialog = Some(mypdf_milestone0::form_layout::Layout::table())
        }
        "prepare_sharing" => app.request_sharing(),
        "touch_palette" => {
            app.editor.mode = editing::Mode::Draw;
            touch_tools::preview(ctx);
        }
        "open_link" => app.link_confirm = Some("https://example.invalid/".into()),
        "password" => app.preview_password_prompt(),
        "performance" => {
            app.show_home();
            app.memory.performance = Some(Default::default());
        }
        "home_import" => {
            app.show_home();
            app.home.import_open = true;
        }
        "tab_group" => app.tab_controls.group_editor = Some((None, String::new())),
        "details_review" => {
            app.details.review = Some(
                (0..14)
                    .map(|i| {
                        (
                            mypdf_milestone0::form_profile::Suggestion {
                                field: (i, 0),
                                detail: mypdf_milestone0::form_profile::Detail::FullName,
                                name: format!("Name {i}"),
                                value: "Example".to_string(),
                            },
                            true,
                        )
                    })
                    .collect(),
            )
        }
        "import_review" => app.review.preview_import(&app.tabs[0]),
        "page_resize" => {
            app.organizer.use_tab(&app.tabs[0]);
            app.organizer.selected.insert(0);
            app.open_page_resize();
        }
        "insert_pages" => ctx.data_mut(|d| d.insert_temp(egui::Id::new("insert_pages_open"), true)),
        "bookmark" => {
            let tab = &app.tabs[0];
            app.open_selection_bookmark(
                "Test".into(),
                (tab.id, tab.session.as_ref().unwrap().revision(), 0),
            );
        }
        "insert_files" => app.prepare_file_insert(vec![PathBuf::from("Test.pdf")], Some(0), ctx),
        "background" => app.background_preview(),
        "region" => app.region_preview(),
        _ => app.action(action, ctx),
    }
}

fn button(output: &egui::FullOutput, label: &str) -> Option<Rect> {
    let nodes = &output
        .platform_output
        .accesskit_update
        .as_ref()
        .unwrap()
        .nodes;
    let r = nodes
        .iter()
        .rev()
        .find(|(_, n)| n.label() == Some(label) && n.role() == egui::accesskit::Role::Button)?
        .1
        .bounds()?;
    Some(Rect::from_min_max(
        pos2(r.x0 as f32, r.y0 as f32),
        pos2(r.x1 as f32, r.y1 as f32),
    ))
}

fn small_screen() -> Rect {
    Rect::from_min_size(pos2(0., 0.), vec2(720., 480.))
}

fn render(
    app: &mut Viewer,
    ctx: &egui::Context,
    screen: Rect,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    ctx.run(
        egui::RawInput {
            screen_rect: Some(screen),
            events,
            ..Default::default()
        },
        |ctx| app.update(ctx, &mut eframe::Frame::_new_kittest()),
    )
}

fn settle(app: &mut Viewer, ctx: &egui::Context, screen: Rect) -> egui::FullOutput {
    // egui measures dialogs and settles their position over several frames.
    for _ in 0..4 {
        render(app, ctx, screen, vec![]);
    }
    render(app, ctx, screen, vec![])
}

fn click(app: &mut Viewer, ctx: &egui::Context, pos: egui::Pos2) {
    for pressed in [true, false] {
        render(app, ctx, small_screen(), click_event(pos, pressed));
    }
}

fn click_button(app: &mut Viewer, ctx: &egui::Context, label: &str) {
    let output = settle(app, ctx, small_screen());
    click(app, ctx, button(&output, label).unwrap().center());
}

fn exercise(dismiss: Dismiss) {
    struct Restore(theme::Density);
    impl Drop for Restore {
        fn drop(&mut self) {
            theme::set_density(self.0);
        }
    }
    let _restore = Restore(theme::density());
    let mut failures = Vec::new();
    let screen = if matches!(dismiss, Dismiss::Escape) {
        Rect::from_min_size(pos2(0., 0.), vec2(1100., 760.))
    } else {
        small_screen()
    };
    let cases: &[(&str, &[&str])] = &[
        ("about", &["Close"]),
        ("help", &["Close"]),
        ("ocr_error", &["OK"]),
        ("ocr_result", &["Show page in PDF", "Save PDF…"]),
        ("tab_group", &["Create", "Cancel"]),
        ("form_layout", &["Place on page", "Cancel"]),
        ("collection", &["Save changes", "Cancel"]),
        ("handwritten", &["Save & place", "Cancel"]),
        ("asset_details", &["Save changes", "Cancel"]),
        ("crop", &["Done", "Cancel"]),
        (
            "store_update",
            &["Update through Microsoft Store", "Check now", "Close"],
        ),
        ("ocr_progress", &["Cancel recognition"]),
        ("import_id", &["Unlock and import", "Cancel"]),
        ("artwork", &["Save to library & place", "Cancel"]),
        ("prepare_sharing", &["Save sharing copy…"]),
        ("quick_prompt", &["Sign", "Cancel"]),
        ("new_id", &["Create", "Cancel"]),
        ("touch_palette", &[]),
        ("open_link", &["Open", "Cancel"]),
        ("tool_search", &[]),
        ("performance", &[]),
        ("home_import", &["Cancel"]),
        ("details_review", &["Fill 14 fields", "Cancel"]),
        ("import_review", &["Import comments", "Cancel"]),
        ("password", &["Open", "Cancel"]),
        ("whats_new", &["Close"]),
        ("settings", &[]),
        ("workflow_settings", &[]),
        ("templates", &[]),
        ("automations", &[]),
        ("page_text", &[]),
        ("workspace", &[]),
        ("history", &[]),
        ("review_comments", &[]),
        ("recovery", &[]),
        ("sign_manage", &[]),
        ("compare", &["Compare", "Cancel"]),
        ("my_details", &["Save", "Cancel"]),
        ("shrink", &["Reduce", "Cancel"]),
        ("protect", &["Save As…", "Cancel"]),
        ("document_health", &[]),
        ("document_properties", &["Apply", "Close"]),
        ("watermark", &["Apply", "Cancel"]),
        ("hf_text", &["Apply", "Cancel"]),
        ("hf_bates", &["Apply", "Cancel"]),
        ("nup", &["Save as PDF…", "Cancel"]),
        ("flatten", &["Flatten", "Cancel"]),
        ("ocr_choose", &["Recognize selected pages", "Cancel"]),
        ("edit_table", &["Place", "Cancel"]),
        ("page_resize", &["Apply page size", "Cancel"]),
        (
            "insert_pages",
            &["Blank page · A4", "Pages from files…", "Cancel"],
        ),
        ("edit_navigation", &["Save changes", "Cancel"]),
        ("bookmark", &["Add bookmark", "Cancel"]),
        ("insert_files", &["Insert", "Cancel"]),
        ("background", &["Use transparent image", "Cancel"]),
        ("region", &["Add image layer", "Copy image", "Cancel"]),
        ("close", &["Save", "Don’t Save", "Cancel"]),
    ];
    for &(action, footer) in cases {
        let dismiss_button = footer
            .last()
            .filter(|label| matches!(**label, "Close" | "Cancel" | "OK" | "Cancel recognition"));
        if matches!(dismiss, Dismiss::Cancel) && dismiss_button.is_none() {
            continue;
        }
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        let density = if matches!(dismiss, Dismiss::Touch) {
            theme::Density::Comfortable
        } else {
            theme::Density::Compact
        };
        ui::set_density(&ctx, density).unwrap();
        app.new_blank(&ctx);
        until(&mut app, &ctx, |a| a.tabs[0].session.is_some());
        app.home.visible = false;
        if action == "crop" {
            use mypdf_milestone0::annotations::{Annotation, Kind};
            let mut png = std::io::Cursor::new(Vec::new());
            image::RgbaImage::new(4, 3)
                .write_to(&mut png, image::ImageFormat::Png)
                .unwrap();
            let mark = Annotation::new(
                0,
                [100., 100., 300., 250.],
                Kind::Image {
                    png: Arc::new(png.into_inner()),
                },
                Default::default(),
            );
            let id = mark.id.clone();
            app.tabs[0]
                .session
                .as_mut()
                .unwrap()
                .commit(vec![mark])
                .unwrap();
            selection::set(&mut app.tabs[0], &mut app.editor, vec![id]);
        }
        let tab = app.tabs[0].id;
        let revision = app.tabs[0].session.as_ref().unwrap().revision();
        render(&mut app, &ctx, screen, vec![]);
        open(&mut app, &ctx, action);
        if matches!(action, "templates" | "automations") {
            // The snapshot disables Close. Measure its position only after
            // the progress row disappears and the dialog recenters.
            until(&mut app, &ctx, |a| !a.productivity.is_busy());
        }
        let output = settle(&mut app, &ctx, screen);
        let x = match action {
            "automations" => "Close automations",
            "collection" => "Close collection manager",
            "prepare_sharing" => "Close sharing preparation",
            "tool_search" => "Close",
            "performance" => "Close performance",
            _ if ctx.memory(|m| m.top_modal_layer().is_some()) => "Close dialog",
            _ => "Close window",
        };
        let target = if matches!(dismiss, Dismiss::Cancel) {
            *dismiss_button.unwrap()
        } else {
            x
        };
        for label in std::iter::once(x).chain(footer.iter().copied()) {
            match button(&output, label) {
                None => failures.push(format!("{action} missing {label}")),
                Some(rect) if !screen.contains_rect(rect) => {
                    failures.push(format!("{action} {label} clipped {rect:?}"))
                }
                _ => (),
            }
        }
        if action == "settings" {
            assert!(
                button(&output, "Close").is_none(),
                "Immediate settings need only one close button"
            );
        }
        let Some(rect) = button(&output, target) else {
            continue;
        };
        let at = rect.center();
        match dismiss {
            Dismiss::Touch => tap(at, |events| {
                render(&mut app, &ctx, screen, events);
            }),
            Dismiss::Escape => {
                render(
                    &mut app,
                    &ctx,
                    screen,
                    key(egui::Key::Escape, egui::Modifiers::NONE),
                );
            }
            _ => click(&mut app, &ctx, at),
        }
        let after = settle(&mut app, &ctx, screen);
        let still_open = match action {
            "ocr_progress" => !app
                .ocr_progress
                .as_ref()
                .unwrap()
                .cancellation
                .is_cancelled(),
            "new_id" | "import_id" => {
                assert!(
                    app.digital.open,
                    "Closing the nested prompt also dismissed its parent"
                );
                button(&after, x).is_some()
            }
            _ => button(&after, x).is_some(),
        };
        if still_open {
            failures.push(format!("{action} still open after {target} at {at:?}"));
        }
        if action == "password" {
            if !app.tabs.is_empty() {
                failures.push("password prompt did not abandon opening a locked PDF".to_string());
            }
            continue;
        }
        assert_eq!(app.tabs.len(), 1, "{action}");
        assert_eq!(app.tabs[0].id, tab, "{action}");
        assert_eq!(
            app.tabs[0].session.as_ref().unwrap().revision(),
            revision,
            "{action}"
        );
    }
    assert!(failures.is_empty(), "{dismiss:?}\n{}", failures.join("\n"));
}

#[test]
fn mouse_close() {
    exercise(Dismiss::Mouse);
}
#[test]
fn touch_close() {
    exercise(Dismiss::Touch);
}
#[test]
fn escape() {
    exercise(Dismiss::Escape);
}
#[test]
fn footer_cancel() {
    exercise(Dismiss::Cancel);
}

fn assert_video_link(output: &egui::FullOutput, topic: &str) {
    let [egui::OutputCommand::OpenUrl(url)] = &output.platform_output.commands[..] else {
        panic!("Expected exactly one browser link for {topic}");
    };
    assert!(url.new_tab);
    assert_eq!(url.url, format!("https://ashina.gokcol.online/#{topic}"));
}

fn check_video_command(app: &mut Viewer, ctx: &egui::Context, topic: &str) {
    let output = ctx.run(Default::default(), |ctx| app.action("video_tutorials", ctx));
    assert_video_link(&output, topic);
    assert!(!app.updates.is_open());
}

#[test]
fn video_tutorials_follow_the_current_mode_and_visible_tool() {
    use editing::{Mode, Tool};
    let ctx = egui::Context::default();
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    app.new_blank(&ctx);
    until(&mut app, &ctx, |a| a.tabs[0].session.is_some());
    for (mode, topic) in [
        (Mode::Read, "reading"),
        (Mode::Edit, "editing"),
        (Mode::Draw, "drawing"),
        (Mode::Forms, "forms"),
        (Mode::Sign, "signatures"),
        (Mode::Pages, "reading"),
        (Mode::Convert, "export-share"),
        (Mode::Annotate, "annotations"),
    ] {
        app.editor.mode = mode;
        check_video_command(&mut app, &ctx, topic);
        assert!(app.editor.mode == mode);
    }
    app.inspector = true;
    app.editor.library_open = true;
    check_video_command(&mut app, &ctx, "stamps");
    assert!(app.editor.library_open);
    app.inspector = false;
    check_video_command(&mut app, &ctx, "annotations");
    app.inspector = true;
    app.editor.library_open = false;
    app.editor.tool = Tool::Asset;
    check_video_command(&mut app, &ctx, "stamps");
    app.editor.mode = Mode::Draw;
    app.translation.open = true;
    check_video_command(&mut app, &ctx, "translate-zen");
    app.inspector = false;
    check_video_command(&mut app, &ctx, "drawing");
    app.translation.open = false;
    app.ocr_confirm = true;
    check_video_command(&mut app, &ctx, "pdf-tools");
    assert!(app.ocr_confirm);
    app.ocr_confirm = false;
    app.toggle_zen(&ctx);
    check_video_command(&mut app, &ctx, "translate-zen");
    assert!(app.zen.is_some());
    app.toggle_zen(&ctx);
    app.home.visible = true;
    check_video_command(&mut app, &ctx, "tutorials");
}

#[test]
fn video_tutorials_for_comparison_and_sharing_preserve_the_active_view() {
    for sharing in [false, true] {
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.new_blank(&ctx);
        until(&mut app, &ctx, |a| a.tabs[0].session.is_some());
        if sharing {
            app.request_sharing();
            assert!(app.sharing.is_open());
            check_video_command(&mut app, &ctx, "export-share");
            assert!(app.sharing.is_open());
        } else {
            app.new_blank(&ctx);
            until(&mut app, &ctx, |a| a.tabs[1].session.is_some());
            app.start_compare(
                comparison::Pick::Tab(app.tabs[0].id),
                comparison::Pick::Tab(app.tabs[1].id),
                &ctx,
            );
            check_video_command(&mut app, &ctx, "pdf-tools");
            assert!(app.comparison.is_some());
        }
    }
}

#[test]
fn video_tutorials_leave_automation_and_batch_dialogs_in_place() {
    for (command, topic) in [("automations", "automations"), ("batch", "batch")] {
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.action(command, &ctx);
        settle(&mut app, &ctx, small_screen());
        assert!(app.productivity.owns_input());
        check_video_command(&mut app, &ctx, topic);
        assert!(app.productivity.owns_input());
        app.action("help", &ctx);
        assert!(!app.updates.is_open());
    }
}

#[test]
fn information_views_return_to_the_same_page_and_unsaved_selection() {
    use mypdf_milestone0::{
        annotations::{Annotation, Kind},
        convert, pages,
    };
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    let bytes = pages::apply(
        &convert::blank(420., 680.).unwrap(),
        &pages::Operation::InsertBlank {
            at: 1,
            width: 420.,
            height: 680.,
        },
    )
    .unwrap();
    app.open_memory("Annotated.pdf".into(), bytes.clone(), &ctx);
    until(&mut app, &ctx, |a| a.tabs[0].session.is_some());
    app.editor.mode = editing::Mode::Annotate;
    app.tabs[0].jump(1);
    let screen = small_screen();
    settle(&mut app, &ctx, screen);
    let note = Annotation::new(
        1,
        [34., 70., 69., 105.],
        Kind::Note {
            text: "Unsaved review note".into(),
        },
        Default::default(),
    );
    let tab = app.tabs[0].id;
    let session = app.tabs[0].session.as_mut().unwrap();
    session.commit(vec![note.clone()]).unwrap();
    let revision = session.revision();
    selection::set(&mut app.tabs[0], &mut app.editor, vec![note.id.clone()]);
    let check_document = |app: &Viewer| {
        assert!(!app.home.visible && app.close_intent.is_none());
        assert!(app.editor.mode == editing::Mode::Annotate);
        let active = &app.tabs[app.active];
        assert_eq!(active.id, tab);
        assert_eq!(active.page, 1);
        assert_eq!(active.selected_annotation.as_ref(), Some(&note.id));
        let session = active.session.as_ref().unwrap();
        assert!(session.dirty());
        assert_eq!(session.revision(), revision);
        assert_eq!(session.source.as_ref(), bytes.as_slice());
        assert_eq!(session.annotations.as_slice(), std::slice::from_ref(&note));
    };
    check_document(&app);
    check_video_command(&mut app, &ctx, "annotations");
    check_document(&app);
    for action in ["help", "about", "whats_new"] {
        for native_close in [true, false] {
            app.action(action, &ctx);
            let output = settle(&mut app, &ctx, screen);
            assert!(app.updates.is_open(), "{action}");
            assert!(button(&output, "Close").is_some());
            // Native menu commands must not modify a PDF behind the dialog.
            app.action("edit_undo", &ctx);
            check_document(&app);
            if native_close {
                app.action("close", &ctx);
            } else {
                render(
                    &mut app,
                    &ctx,
                    screen,
                    key(egui::Key::Escape, egui::Modifiers::NONE),
                );
            }
            settle(&mut app, &ctx, screen);
            assert!(!app.updates.is_open(), "{action}");
            check_document(&app);
        }
    }
}

#[test]
fn information_commands_leave_active_tasks_and_microphone_permission_alone() {
    let ctx = egui::Context::default();
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    app.new_blank(&ctx);
    until(&mut app, &ctx, |a| a.tabs[0].session.is_some());
    let assert_blocked = |app: &mut Viewer| {
        let output = ctx.run(Default::default(), |ctx| app.action("video_tutorials", ctx));
        assert!(output.platform_output.commands.is_empty());
        for action in ["help", "about", "whats_new", "check_updates"] {
            app.action(action, &ctx);
            assert!(!app.updates.is_open(), "{action}");
        }
    };
    // Do not render during this simulation. A real microphone is never started.
    app.editor.voice.pending_permission = true;
    assert_blocked(&mut app);
    assert!(app.editor.voice.pending_permission);
    app.editor.voice.pending_permission = false;
    app.content.busy = true;
    assert_blocked(&mut app);
    assert!(app.content.busy);
    app.content.busy = false;
    app.action("help", &ctx);
    assert!(app.updates.is_open());
}

#[test]
fn video_tutorials_open_from_home_by_keyboard() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    let screen = small_screen();
    settle(&mut app, &ctx, screen);
    render(
        &mut app,
        &ctx,
        screen,
        key(egui::Key::K, egui::Modifiers::COMMAND),
    );
    settle(&mut app, &ctx, screen);
    render(
        &mut app,
        &ctx,
        screen,
        vec![egui::Event::Text("video tutorials".into())],
    );
    let results = settle(&mut app, &ctx, screen);
    assert!(button(&results, command::VIDEOS_LABEL).is_some());
    let output = render(
        &mut app,
        &ctx,
        screen,
        key(egui::Key::Enter, egui::Modifiers::NONE),
    );
    assert_video_link(&output, "tutorials");
    assert!(app.home.visible && !app.updates.is_open());
    assert!(!app.workbench_owns_shortcuts());
}

#[test]
fn find_a_tool_can_hand_off_keyboard_focus_to_help() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    app.new_blank(&ctx);
    until(&mut app, &ctx, |a| a.tabs[0].session.is_some());
    app.editor.mode = editing::Mode::Draw;
    app.action("tool_search", &ctx);
    let screen = small_screen();
    settle(&mut app, &ctx, screen);
    render(
        &mut app,
        &ctx,
        screen,
        vec![egui::Event::Text("tutorials".into())],
    );
    let results = settle(&mut app, &ctx, screen);
    assert!(button(&results, command::HELP_LABEL).is_some());
    render(
        &mut app,
        &ctx,
        screen,
        key(egui::Key::Enter, egui::Modifiers::NONE),
    );
    settle(&mut app, &ctx, screen);
    assert!(
        app.updates.is_open(),
        "Enter in Find a Tool should open Help"
    );
    let help = settle(&mut app, &ctx, screen);
    let at = button(&help, command::VIDEOS_LABEL).unwrap().center();
    render(&mut app, &ctx, screen, click_event(at, true));
    assert_video_link(
        &render(&mut app, &ctx, screen, click_event(at, false)),
        "drawing",
    );
    assert!(
        app.updates.is_open(),
        "Keep offline Help open behind the browser"
    );
    render(
        &mut app,
        &ctx,
        screen,
        key(egui::Key::Escape, egui::Modifiers::NONE),
    );
    settle(&mut app, &ctx, screen);
    assert!(!app.updates.is_open());
    assert!(!app.workbench_owns_shortcuts());
}

#[test]
fn destructive_prompts_require_a_deliberate_choice() {
    use ui::DialogTone::{Destructive, Secondary};
    for (buttons, cancel) in [
        ([("Delete", Destructive), ("Cancel", Secondary)], 1),
        ([("Cancel", Secondary), ("Remove", Destructive)], 0),
    ] {
        for key_or_click in [Some(egui::Key::Enter), Some(egui::Key::Escape), None] {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let draw = |events| {
                let mut answer = None;
                let output = ctx.run(
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        answer = ui::confirmation(
                            ctx,
                            "delete_test",
                            "Remove item?",
                            "This cannot be undone.",
                            &buttons,
                            cancel,
                        );
                    },
                );
                (output, answer)
            };
            for _ in 0..3 {
                assert!(draw(vec![]).1.is_none());
            }
            if let Some(k) = key_or_click {
                assert_eq!(draw(key(k, egui::Modifiers::NONE)).1, Some(cancel));
            } else {
                let pos = button(&draw(vec![]).0, buttons[1 - cancel].0)
                    .unwrap()
                    .center();
                assert!(draw(click_event(pos, true)).1.is_none());
                assert_eq!(draw(click_event(pos, false)).1, Some(1 - cancel));
            }
        }
    }
}

#[test]
fn my_details_drafts_survive_backdrop_and_failed_save_and_can_be_retried() {
    use mypdf_milestone0::form_profile;
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    let file = app.details.path().to_path_buf();
    app.edit_details(false);
    app.details.editor.as_mut().unwrap().full_name = "Example Person".into();
    settle(&mut app, &ctx, small_screen());
    click(&mut app, &ctx, pos2(4., 4.));
    assert_eq!(
        app.details.editor.as_ref().unwrap().full_name,
        "Example Person"
    );
    // A directory at the temporary profile's file path makes persistence fail.
    std::fs::create_dir(&file).unwrap();
    click_button(&mut app, &ctx, "Save");
    assert_eq!(
        app.details.editor.as_ref().unwrap().full_name,
        "Example Person"
    );
    assert!(matches!(app.status, Some((_, true))));
    std::fs::remove_dir(&file).unwrap();
    click_button(&mut app, &ctx, "Save");
    assert!(app.details.editor.is_none());
    assert_eq!(
        form_profile::load(&file).unwrap().full_name,
        "Example Person"
    );
    for label in ["Cancel", "Close dialog"] {
        app.edit_details(false);
        app.details.editor.as_mut().unwrap().full_name = "Uncommitted".into();
        click_button(&mut app, &ctx, label);
        assert!(app.details.editor.is_none());
        assert_eq!(
            form_profile::load(&file).unwrap().full_name,
            "Example Person"
        );
    }
}

#[test]
fn properties_only_apply_explicit_edits_and_support_undo() {
    use mypdf_milestone0::properties;
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    app.new_blank(&ctx);
    until(&mut app, &ctx, |a| a.tabs[0].session.is_some());
    let original = app.tabs[0].session.as_ref().unwrap().source.clone();
    for label in ["Cancel", "Close dialog", "Apply"] {
        app.action("document_properties", &ctx);
        let deadline = Instant::now() + Duration::from_secs(10);
        let title = loop {
            let output = settle(&mut app, &ctx, small_screen());
            let nodes = &output
                .platform_output
                .accesskit_update
                .as_ref()
                .unwrap()
                .nodes;
            if let Some(bounds) = nodes.iter().find_map(|(_, n)| {
                (n.role() == egui::accesskit::Role::TextInput
                    && nodes.iter().any(|(id, name)| {
                        n.labelled_by().contains(id) && name.value() == Some("Title")
                    }))
                .then(|| n.bounds())
                .flatten()
            }) {
                break pos2(
                    ((bounds.x0 + bounds.x1) / 2.) as f32,
                    ((bounds.y0 + bounds.y1) / 2.) as f32,
                );
            }
            assert!(Instant::now() < deadline, "Title field unavailable");
            std::thread::sleep(Duration::from_millis(10));
        };
        click(&mut app, &ctx, title);
        render(
            &mut app,
            &ctx,
            small_screen(),
            vec![egui::Event::Text("Edited title".into())],
        );
        click_button(&mut app, &ctx, label);
        assert!(app.document_properties.is_none(), "{label}");
        until(&mut app, &ctx, |a| !a.content.busy);
        if label == "Apply" {
            let session = app.tabs[0].session.as_ref().unwrap();
            assert_eq!(
                properties::read(&session.source).unwrap().metadata.fields[0],
                "Edited title"
            );
            app.editor_undo(false);
        }
        assert_eq!(
            app.tabs[0].session.as_ref().unwrap().source,
            original,
            "{label}"
        );
    }
}

#[test]
fn escape_dismisses_only_the_top_utility_window() {
    let ctx = egui::Context::default();
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    app.new_blank(&ctx);
    until(&mut app, &ctx, |a| a.tabs[0].session.is_some());
    for action in ["workspace", "review_comments"] {
        app.action(action, &ctx);
        settle(&mut app, &ctx, small_screen());
    }
    assert!(app.workspace.options && app.review.open);
    for workspace_open in [true, false] {
        render(
            &mut app,
            &ctx,
            small_screen(),
            key(egui::Key::Escape, egui::Modifiers::NONE),
        );
        settle(&mut app, &ctx, small_screen());
        assert!(!app.review.open);
        assert_eq!(app.workspace.options, workspace_open);
    }
}

#[test]
fn document_health_navigates_and_drops_outdated_findings() {
    use mypdf_milestone0::{
        annotations::{Annotation, Kind},
        convert, pages,
    };
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    let bytes = pages::apply(
        &convert::blank(300., 480.).unwrap(),
        &pages::Operation::InsertBlank {
            at: 1,
            width: 300.,
            height: 480.,
        },
    )
    .unwrap();
    app.open_memory("Review.pdf".into(), bytes.clone(), &ctx);
    until(&mut app, &ctx, |a| a.tabs[0].session.is_some());
    let mut note = Annotation::new(
        1,
        [30., 40., 65., 75.],
        Kind::Note {
            text: "Review this".into(),
        },
        Default::default(),
    );
    let session = app.tabs[0].session.as_mut().unwrap();
    session.commit(vec![note.clone()]).unwrap();
    let revision = session.revision();
    app.action("document_health", &ctx);
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let output = settle(&mut app, &ctx, small_screen());
        if button(&output, "Page 2").is_some() {
            break;
        }
        assert!(Instant::now() < deadline, "No jump to page 2");
        std::thread::sleep(Duration::from_millis(10));
    }
    click_button(&mut app, &ctx, "Page 2");
    assert_eq!(app.tabs[0].page, 1);
    let session = app.tabs[0].session.as_mut().unwrap();
    assert_eq!(session.revision(), revision);
    assert_eq!(session.source.as_ref(), bytes.as_slice());
    note.object.review.resolved = true;
    session.commit(vec![note]).unwrap();
    let output = settle(&mut app, &ctx, small_screen());
    assert!(button(&output, "Page 2").is_none());
    assert!(button(&output, "Check again").is_some());
    click_button(&mut app, &ctx, "Check again");
    app.new_blank(&ctx);
    settle(&mut app, &ctx, small_screen());
    assert!(app.health.is_none());
}

#[test]
fn keyboard_skips_disabled_actions_and_returns_to_cancel() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    app.new_blank(&ctx);
    until(&mut app, &ctx, |a| a.tabs[0].session.is_some());
    app.action("document_properties", &ctx);
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let output = settle(&mut app, &ctx, small_screen());
        let nodes = &output
            .platform_output
            .accesskit_update
            .as_ref()
            .unwrap()
            .nodes;
        if nodes
            .iter()
            .any(|(_, n)| n.role() == egui::accesskit::Role::TextInput)
        {
            break;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    let tab = |app: &mut Viewer, mods| {
        render(app, &ctx, small_screen(), key(egui::Key::Tab, mods));
        let output = render(app, &ctx, small_screen(), vec![]);
        let tree = output.platform_output.accesskit_update.unwrap();
        let node = tree.nodes.iter().find(|(id, _)| *id == tree.focus).unwrap();
        assert!(!node.1.is_disabled());
        node.1.label().unwrap_or_default().to_owned()
    };
    let mut reached = false;
    for _ in 0..16 {
        let label = tab(&mut app, egui::Modifiers::NONE);
        assert_ne!(label, "Apply", "Disabled Apply must not be tab-focusable");
        if label == "Close" {
            reached = true;
            break;
        }
    }
    assert!(reached, "Tab should reach Close");
    assert_ne!(tab(&mut app, egui::Modifiers::SHIFT), "Close");
    assert_eq!(tab(&mut app, egui::Modifiers::NONE), "Close");
    render(
        &mut app,
        &ctx,
        small_screen(),
        key(egui::Key::Enter, egui::Modifiers::NONE),
    );
    assert!(app.document_properties.is_none());
    assert_eq!(app.tabs.len(), 1);
}
