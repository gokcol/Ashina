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
