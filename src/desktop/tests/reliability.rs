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
fn document_view_wins_over_earlier_sidebar_and_skipped_page_requests() {
    let ctx = egui::Context::default();
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    app.open_memory(
        "queue.pdf".into(),
        content::edit_benchmark::load_pdf::report(12, 20),
        &ctx,
    );
    app.sidebar = false;
    until(&mut app, &ctx, |a| {
        a.tabs[0].index_done && a.tabs[0].pending.is_empty()
    });
    let tab = &mut app.tabs[0];
    tab.rasters.clear();
    let key = |page, thumbnail| RasterKey {
        page,
        scale: 20,
        thumbnail,
    };
    tab.want_raster(key(1, false), RasterPriority::Nearby);
    tab.want_raster(key(2, false), RasterPriority::Nearby);
    tab.submit_rasters();
    assert_eq!(tab.pending, HashSet::from([key(1, false)]));
    tab.want_raster(key(3, false), RasterPriority::Visible);
    tab.submit_rasters();
    assert_eq!(tab.pending, HashSet::from([key(1, false), key(3, false)]));
    until(&mut app, &ctx, |a| a.tabs[0].pending.is_empty());
    let tab = &mut app.tabs[0];
    for page in 0..8 {
        tab.want_raster(key(page, true), RasterPriority::Thumbnail);
    }
    tab.want_raster(key(8, false), RasterPriority::Nearby);
    tab.want_raster(key(9, false), RasterPriority::Visible);
    tab.submit_rasters();
    assert_eq!(tab.pending, HashSet::from([key(9, false), key(0, true)]));
    assert!(tab.frame_rasters.is_empty());
    // While the worker is busy, discard intermediate requests. Only the
    // final page will be resubmitted on its next repaint.
    tab.want_raster(key(10, false), RasterPriority::Visible);
    tab.submit_rasters();
    until(&mut app, &ctx, |a| a.tabs[0].pending.is_empty());
    let tab = &mut app.tabs[0];
    tab.want_raster(key(11, false), RasterPriority::Visible);
    tab.submit_rasters();
    until(&mut app, &ctx, |a| a.tabs[0].pending.is_empty());
    assert!(app.tabs[0].rasters.contains_key(&key(11, false)));
    assert!(!app.tabs[0].rasters.contains_key(&key(10, false)));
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
    tab.raster_bytes = None;
    assert_eq!(tab.raster_storage(), 0);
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
    let initial = app.tabs[0].raster_storage();
    assert!(initial > 0);
    app.tabs[0].request(key(140, false));
    until(&mut app, &ctx, |a| {
        a.tabs[0].rasters.contains_key(&key(140, false))
    });
    let tab = &mut app.tabs[0];
    assert!(tab.rasters.contains_key(&key(20, true)));
    assert!(tab.raster_storage() > initial);
    assert_eq!(
        tab.raster_storage(),
        tab.rasters.values().map(|r| r.bytes).sum::<usize>()
    );
}

/// Exercise a user-selected 50-tab limit in a single viewer. Only the
/// egui clock is accelerated. Worker deadlines and lifetimes use real time.
#[test]
#[ignore = "accelerated two-hour desktop stress test, use --release"]
fn fifty_documents_over_two_hours_of_ui_time() {
    run_tab_stress(50);
}

#[test]
#[ignore = "accelerated default and expanded tab stress test, use --release"]
fn default_and_expanded_sessions_over_two_hours_of_ui_time() {
    for count in [32, 64] {
        run_tab_stress(count);
    }
}

fn run_tab_stress(count: usize) {
    use mypdf_milestone0::annotations::{Annotation, Kind};
    let input = content::edit_benchmark::load_pdf::report(20, 512);
    let ctx = egui::Context::default();
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    app.workspace.set_tab_limit(count);
    app.sidebar = true;
    app.inspector = false;
    for index in 0..count {
        app.open_memory(format!("session-{index}.pdf").into(), input.clone(), &ctx);
    }
    assert_eq!(app.tabs.len(), count);
    let deadline = Instant::now() + Duration::from_secs(180);
    let mut sources = Vec::new();
    while app.tabs.iter().any(|t| !t.index_done) {
        app.events(&ctx);
        assert!(Instant::now() < deadline, "index timeout");
        std::thread::sleep(Duration::from_millis(1));
    }
    for tab in &app.tabs {
        sources.push(Arc::downgrade(&tab.session.as_ref().unwrap().source));
    }
    assert_eq!(sources.len(), count);
    // A successful render can leave the shared cache long before the last
    // frame. Track every tab's work and both early and final texture releases.
    let mut rendered = vec![false; count];
    let mut textures = HashSet::new();
    let mut freed = HashSet::new();
    let mut observe = |tabs: &[Tab]| {
        assert_eq!(tabs.len(), count);
        for (i, tab) in tabs.iter().enumerate() {
            assert!(tab.render_errors.is_empty() && tab.pending.len() <= 2);
            for (key, raster) in &tab.rasters {
                rendered[i] |= !key.thumbnail;
                textures.insert(raster.texture.id());
            }
        }
    };
    let paint = |app: &mut Viewer, time| {
        ctx.run(
            egui::RawInput {
                time: Some(time),
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1280., 760.))),
                ..Default::default()
            },
            |ctx| app.update(ctx, &mut eframe::Frame::_new_kittest()),
        )
    };
    for minute in 0..=120 {
        app.active = minute % app.tabs.len();
        let tab = &mut app.tabs[app.active];
        tab.set_zoom(Zoom::Scale(if (minute / count).is_multiple_of(2) {
            0.9
        } else {
            1.2
        }));
        tab.jump(minute % tab.pages.len());
        let session = tab.session.as_mut().unwrap();
        let mark = Annotation::new(
            tab.page,
            [10., 20., 60., 70.],
            Kind::Rectangle,
            Default::default(),
        );
        session.commit(vec![mark.clone()]).unwrap();
        session.undo();
        session.redo();
        assert_eq!(session.annotations, [mark]);
        session.undo();
        assert!(session.annotations.is_empty());
        let frame = paint(&mut app, (minute * 60) as f64);
        freed.extend(frame.textures_delta.free);
        observe(&app.tabs);
        assert!(Instant::now() < deadline, "navigation timeout");
    }
    // If both render slots held earlier work on the last jump, want_raster
    // defers that page until the worker wakes the UI. events() alone cannot
    // submit it. Allow just that repaint, never a retry of an evicted page.
    let last_tab = app.active;
    let active = &app.tabs[last_tab];
    let page = active.page;
    let target = |k: &RasterKey| !k.thumbnail && k.page == page;
    let deferred = active.pending.len() == 2
        && !active.pending.iter().any(target)
        && !active.rasters.keys().any(target);
    let mut drain = |app: &mut Viewer| {
        while app.tabs.iter().any(|t| !t.pending.is_empty()) {
            app.events(&ctx);
            observe(&app.tabs);
            assert!(Instant::now() < deadline, "render timeout");
            std::thread::sleep(Duration::from_millis(1));
        }
    };
    drain(&mut app);
    if deferred {
        assert!(ctx.has_requested_repaint(), "worker did not wake the UI");
        let frame = paint(&mut app, 120. * 60. + 1. / 60.);
        freed.extend(frame.textures_delta.free);
        assert_eq!(app.active, last_tab);
        assert_eq!(app.tabs[last_tab].page, page);
        drain(&mut app);
    }
    observe(&app.tabs);
    for (i, seen) in rendered.into_iter().enumerate() {
        assert!(seen, "tab {i} of {count} never rendered a page");
    }
    // The final worker results arrived outside update's normal eviction pass.
    app.trim_cache();
    let bytes: usize = app
        .tabs
        .iter()
        .flat_map(|t| t.rasters.values().chain(t.stale.values()))
        .map(|r| r.bytes)
        .sum();
    assert!(
        bytes <= CACHE_BUDGET,
        "retained {bytes} bytes for {count} tabs"
    );
    let active = &app.tabs[app.active];
    assert!(
        active.rasters.keys().any(target),
        "active page {page} was not retained for {count} tabs (deferred={deferred})"
    );
    while !app.tabs.is_empty() {
        app.close(app.active);
    }
    app.trim_cache();
    freed.extend(ctx.run(Default::default(), |_| {}).textures_delta.free);
    let manager = ctx.tex_manager();
    let released = textures.len();
    for id in textures {
        assert!(
            manager.read().meta(id).is_none() && freed.contains(&id),
            "texture {id:?} leaked"
        );
    }
    assert_eq!(app.editor.image_cache_bytes(), 0);
    while sources.iter().any(|s| s.strong_count() > 0) {
        assert!(Instant::now() < deadline, "source retained after close");
        std::thread::sleep(Duration::from_millis(1));
    }
    println!(
        "documents_closed={count} minutes_simulated=120 textures_released={released} sources_retained=0"
    );
}

#[test]
fn memory_sleep_protects_current_and_compared_tabs_and_keeps_edits() {
    use mypdf_milestone0::annotations::{Annotation, Kind};
    let ctx = egui::Context::default();
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    for i in 0..3 {
        app.open_memory(
            format!("tab-{i}.pdf").into(),
            content::edit_benchmark::load_pdf::report(2, 80),
            &ctx,
        );
    }
    until(&mut app, &ctx, |a| {
        a.tabs.iter().all(|t| t.index_done && t.pending.is_empty())
    });
    let now = Instant::now();
    let tab = &mut app.tabs[0];
    tab.page = 1;
    tab.scale = 1.45;
    tab.query = "Synthetic".into();
    let text = tab.text[0].clone().unwrap();
    let session = tab.session.as_mut().unwrap();
    session
        .commit(vec![Annotation::new(
            1,
            [10., 20., 60., 70.],
            Kind::Rectangle,
            Default::default(),
        )])
        .unwrap();
    let source = session.source.clone();
    let revision = session.revision();
    let key = RasterKey {
        page: 1,
        scale: 145,
        thumbnail: false,
    };
    tab.pending.insert(key);
    let pick = |i: usize| comparison::Pick::Tab(app.tabs[i].id);
    app.start_compare(pick(1), pick(2), &ctx);
    app.prepare_memory(&ctx, now);
    let later = now + Duration::from_secs(30);
    app.prepare_memory(&ctx, later);
    assert!(matches!(
        app.tabs[0].visibility,
        memory::Visibility::Hidden(_)
    ));
    app.tabs[0].pending.remove(&key);
    app.prepare_memory(&ctx, later);
    assert!(matches!(
        app.tabs[0].visibility,
        memory::Visibility::Sleeping
    ));
    assert!(
        app.tabs[1..]
            .iter()
            .all(|t| matches!(t.visibility, memory::Visibility::Visible))
    );
    app.comparison = None;
    app.active = 0;
    app.prepare_memory(&ctx, later);
    let tab = &mut app.tabs[0];
    assert!(matches!(tab.visibility, memory::Visibility::Visible));
    assert!(Arc::ptr_eq(tab.text[0].as_ref().unwrap(), &text));
    assert_eq!(
        (tab.page, tab.scale, tab.query.as_str()),
        (1, 1.45, "Synthetic")
    );
    let session = tab.session.as_mut().unwrap();
    assert!(Arc::ptr_eq(&session.source, &source));
    assert!(session.dirty() && session.can_undo());
    assert_eq!(session.revision(), revision);
    session.undo();
    assert!(session.annotations.is_empty());
    session.redo();
    assert_eq!(session.annotations.len(), 1);
}

#[test]
fn zoom_keeps_two_recent_scales_without_evicting_other_pages_or_thumbnails() {
    let ctx = egui::Context::default();
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    app.new_blank(&ctx);
    until(&mut app, &ctx, |a| {
        a.tabs[0].index_done && a.tabs[0].pending.is_empty()
    });
    let tab = &mut app.tabs[0];
    tab.rasters.clear();
    tab.raster_bytes = None;
    let key = |page, scale, thumbnail| RasterKey {
        page,
        scale,
        thumbnail,
    };
    for k in [key(1, 60, false), key(0, 20, true)]
        .into_iter()
        .chain((30..=160).map(|s| key(0, s, false)))
    {
        tab.retire_old_scales(k);
        let texture = ctx.load_texture(
            "test",
            egui::ColorImage::filled([2, 2], Color32::WHITE),
            Default::default(),
        );
        tab.rasters.insert(
            k,
            Raster {
                used: k.scale as u64,
                bytes: 16,
                texture,
            },
        );
    }
    assert_eq!(tab.rasters.len(), 4);
    for k in [
        key(1, 60, false),
        key(0, 20, true),
        key(0, 159, false),
        key(0, 160, false),
    ] {
        assert!(tab.rasters.contains_key(&k));
    }
    tab.pending.extend([key(0, 200, false), key(0, 30, true)]);
    for i in 0..100 {
        tab.want_raster(key(i, 200, false), RasterPriority::Visible);
    }
    assert!(tab.frame_rasters.is_empty());
}
