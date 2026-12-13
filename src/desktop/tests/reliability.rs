use super::*;
use crate::desktop::test_config as config;
use editing::Mode;
use proptest::prelude::*;

proptest! {
    #![proptest_config(config::cases(10))]
    #[test]
    fn switching_tools_is_not_a_document_edit(
        width in 900..1450u16, start in 0..8usize, touch in any::<bool>(), backwards in any::<bool>()
    ) {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.new_blank(&ctx);
        until(&mut app, &ctx, |a| a.tabs[0].session.is_some());
        let frame = |app: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(width as f32, 780.))),
                    events,
                    ..Default::default()
                },
                |ctx| app.update(ctx, &mut eframe::Frame::_new_kittest()),
            )
        };
        let modes = [
            ("Read", Mode::Read), ("Annotate", Mode::Annotate), ("Edit", Mode::Edit),
            ("Draw", Mode::Draw), ("Forms", Mode::Forms), ("Sign", Mode::Sign),
            ("Pages", Mode::Pages), ("Export", Mode::Convert),
        ];
        let revision = app.tabs[0].session.as_ref().unwrap().revision();
        let bytes = app.tabs[0].bytes.clone();
        for step in 0..modes.len() {
            let offset = if backwards { modes.len() - step } else { step };
            let (name, expected) = modes[(start + offset) % modes.len()];
            frame(&mut app, vec![]);
            let at = test_button_center(&frame(&mut app, vec![]), name);
            if touch {
                #[cfg(target_os = "macos")]
                frame(&mut app, mac_touch::tap_events(at, egui::Modifiers::NONE));
                #[cfg(not(target_os = "macos"))]
                tap(at, |events| { frame(&mut app, events); });
            } else {
                frame(&mut app, click_event(at, true));
                frame(&mut app, click_event(at, false));
            }
            prop_assert_eq!(app.editor.mode, expected);
            prop_assert_eq!(app.tabs[0].session.as_ref().unwrap().revision(), revision);
            prop_assert!(app.tabs[0].bytes == bytes);
        }
    }
}

#[allow(dead_code)]
#[path = "../../../tests/reliability/fixture.rs"]
mod fixture;

#[test]
fn restricted_documents_stay_read_only_across_mode_changes() {
    use mypdf_milestone0::security;
    let encrypted = fixture::encrypted(
        fixture::CASES[5],
        lopdf::Permissions::PRINTABLE,
        fixture::USER,
    );
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("restricted.pdf");
    std::fs::write(&path, &encrypted).unwrap();
    let ctx = egui::Context::default();
    let mut app = Viewer::new(
        &eframe::CreationContext::_new_kittest(ctx.clone()),
        vec![path.clone()],
    );
    until(&mut app, &ctx, |a| a.tabs[0].locked.is_some());
    let opened = security::open(encrypted.clone().into(), fixture::USER).unwrap();
    let (worker, policy) = opened.into_worker(|| {});
    let tab = &mut app.tabs[0];
    tab.locked = None;
    tab.worker = worker;
    tab.protection = Some(policy);
    until(&mut app, &ctx, |a| {
        !a.tabs[0].pages.is_empty() && a.tabs[0].index_done
    });
    for mode in [
        Mode::Edit,
        Mode::Annotate,
        Mode::Forms,
        Mode::Draw,
        Mode::Sign,
        Mode::Pages,
        Mode::Convert,
        Mode::Read,
    ] {
        app.editor.mode = mode;
        frame(&mut app, &ctx, vec![]);
        let tab = &app.tabs[0];
        assert!(tab.session.is_none());
        assert!(!tab.capabilities.as_ref().unwrap().rewritable());
        assert!(tab.text.iter().all(Option::is_none));
        assert_eq!(tab.bytes.as_deref(), Some(encrypted.as_slice()));
    }
    app.request_protect();
    assert!(app.protect.is_none());
    assert_eq!(std::fs::read(path).unwrap(), encrypted);
}

#[test]
fn repaired_source_has_no_automatic_overwrite_destination() {
    let mut bytes = fixture::write(fixture::make_pdf(fixture::OPS));
    bytes.truncate(bytes.windows(5).position(|w| w == b"xref\n").unwrap());
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("truncated.pdf");
    std::fs::write(&path, &bytes).unwrap();
    let ctx = egui::Context::default();
    let mut app = Viewer::new(
        &eframe::CreationContext::_new_kittest(ctx.clone()),
        vec![path.clone()],
    );
    until(&mut app, &ctx, |a| a.tabs[0].session.is_some());
    assert_eq!(save::Intent::Automatic.destination(&app.tabs[0]), None);
    assert_eq!(std::fs::read(path).unwrap(), bytes);
}

#[test]
fn pointer_touch_and_keyboard_toggle_each_panel_without_moving_the_document() {
    use mypdf_milestone0::{convert, pages};
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    let mut bytes = convert::blank(595., 842.).unwrap();
    for at in 1..=2 {
        bytes = pages::apply(
            &bytes,
            &pages::Operation::InsertBlank {
                at,
                width: 595.,
                height: 842.,
            },
        )
        .unwrap();
    }
    app.open_memory("panels.pdf".into(), bytes, &ctx);
    until(&mut app, &ctx, |a| {
        a.tabs[0].session.is_some() && a.tabs[0].pages.len() == 3
    });
    app.editor.mode = Mode::Edit;
    app.sidebar = false;
    app.inspector = false;
    app.tabs[0].set_zoom(Zoom::Scale(1.25));
    app.tabs[0].jump(1);
    let source = app.tabs[0].session.as_ref().unwrap().source.clone();
    let frame = |app: &mut Viewer, events: Vec<egui::Event>| {
        let modifiers = events
            .iter()
            .find_map(|e| match e {
                egui::Event::Key { modifiers, .. } => Some(*modifiers),
                _ => None,
            })
            .unwrap_or_default();
        ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1366., 800.))),
                events,
                modifiers,
                ..Default::default()
            },
            |ctx| app.update(ctx, &mut eframe::Frame::_new_kittest()),
        )
    };
    for (name, action, visible) in [
        ("Toggle left panel", "sidebar", (true, false)),
        ("Toggle right panel", "inspector", (false, true)),
    ] {
        for touch in [false, true] {
            for _ in 0..3 {
                frame(&mut app, vec![]);
            }
            let at = test_button_center(&frame(&mut app, vec![]), name);
            if touch {
                tap(at, |events| {
                    frame(&mut app, events);
                });
            } else {
                for down in [true, false] {
                    frame(&mut app, click_event(at, down));
                }
            }
            assert_eq!(
                (app.sidebar, app.inspector),
                visible,
                "{name} touch={touch}"
            );
            frame(&mut app, vec![]);
            assert_eq!(app.tabs[0].page, 1);
            assert!(app.tabs[0].zoom == Zoom::Scale(1.25));
            let key = command::shortcut(action).unwrap();
            for pressed in [true, false] {
                frame(
                    &mut app,
                    vec![egui::Event::Key {
                        key: key.logical_key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: key.modifiers,
                    }],
                );
            }
            assert!(!app.sidebar && !app.inspector);
            let tab = &app.tabs[0];
            assert_eq!(tab.page, 1);
            assert!(tab.zoom == Zoom::Scale(1.25));
            let session = tab.session.as_ref().unwrap();
            assert_eq!(session.revision(), 0);
            assert!(Arc::ptr_eq(&session.source, &source));
        }
    }
}

#[test]
fn rapid_zoom_coalesces_pending_renders_but_keeps_thumbnail_and_final_scale() {
    let ctx = egui::Context::default();
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    app.new_blank(&ctx);
    until(&mut app, &ctx, |a| {
        !a.tabs[0].pages.is_empty() && a.tabs[0].pending.is_empty()
    });
    let tab = &mut app.tabs[0];
    tab.rasters.clear();
    let key = |scale, thumbnail| RasterKey {
        page: 0,
        scale,
        thumbnail,
    };
    for s in 30..=140 {
        tab.request(key(s, false));
    }
    tab.request(key(20, true));
    assert_eq!(tab.pending, HashSet::from([key(30, false), key(20, true)]));
    until(&mut app, &ctx, |a| a.tabs[0].pending.is_empty());
    app.tabs[0].request(key(140, false));
    until(&mut app, &ctx, |a| {
        a.tabs[0].rasters.contains_key(&key(140, false))
    });
    assert!(app.tabs[0].rasters.contains_key(&key(20, true)));
}
