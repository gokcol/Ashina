//! Opt-in CPU timing of the native editor. No window, GPU presentation or user documents.
use super::*;
use std::time::{Duration, Instant};
#[path = "../../tests/support/load_pdf.rs"]
pub(in crate::desktop) mod load_pdf;

fn timings(label: &str, mut sample: impl FnMut(usize)) {
    // Five complete 200-event cycles. Keep every observation, including
    // stalls, so one short scheduling burst has less leverage on the p95.
    const EVENTS: usize = 1_000;
    let mut times = Vec::with_capacity(EVENTS);
    for i in 0..EVENTS {
        let start = Instant::now();
        sample(i);
        times.push(start.elapsed().as_micros());
    }
    times.sort_unstable();
    println!(
        "{label} samples={EVENTS} p50_us={} p95_us={} max_us={} over_100ms={}",
        times[EVENTS / 2 - 1],
        times[EVENTS * 95 / 100 - 1],
        times[EVENTS - 1],
        times.iter().filter(|&&us| us > 100_000).count()
    );
}

#[test]
#[ignore = "opt-in editor and multi-document timing, use --release --nocapture"]
fn editor_responsiveness() {
    use mypdf_milestone0::text_layer;
    let ctx = egui::Context::default();
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    let start = Instant::now();
    for i in 0..8 {
        let mut bytes = load_pdf::report(120, 2048);
        if i == 0 {
            bytes = text_layer::add(
                &bytes,
                1,
                "Added text",
                [50., 120., 240., 30.],
                16.,
                [0.; 3],
                &TextFormat::default(),
                &[],
            )
            .unwrap();
        }
        app.open_memory(PathBuf::from(format!("load-{i}.pdf")), bytes, &ctx);
    }
    assert_eq!(app.tabs.len(), 8);
    while app.tabs.iter().any(|tab| tab.session.is_none()) {
        app.events(&ctx);
        assert!(
            start.elapsed() < Duration::from_secs(90),
            "{:?}",
            app.status
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.tabs.iter().all(|tab| tab.pages.len() == 120));
    app.active = 0;
    app.editor.mode = editing::Mode::Edit;
    println!(
        "arch={} documents=8 pages_per_doc=120 ready_ms={}",
        std::env::consts::ARCH,
        start.elapsed().as_millis()
    );
    // Session readiness remains a cold measurement. Finish the font scan
    // and drain the bounded worker queues before timing warm interactions.
    mypdf_milestone0::render_fonts::warm_up();
    while app.tabs.iter().any(|tab| !tab.index_done) {
        app.events(&ctx);
        assert!(
            start.elapsed() < Duration::from_secs(90),
            "{:?}",
            app.status
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(
        app.tabs
            .iter()
            .all(|tab| tab.indexed == 120 && !tab.search_limited)
    );
    println!("editor_indexed_ms={}", start.elapsed().as_millis());
    let page = Rect::from_min_size(pos2(20., 20.), vec2(400., 500.));
    let frame = |app: &mut Viewer, events| {
        let output = ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let tab = &mut app.tabs[0];
                    let painted = editing::page_interaction(
                        &mut app.editor,
                        tab,
                        ui,
                        0,
                        page,
                        1.,
                        &mut app.status,
                    );
                    overlay(&mut app.content, app.editor.mode, tab, ui, 0, page, 1.);
                    painted.hide_original(ui, app.content.active_text_layer(tab, 0));
                });
            },
        );
        std::hint::black_box(ctx.tessellate(output.shapes, output.pixels_per_point));
        app.trim_cache();
    };
    let click = |pos, pressed| egui::Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: Default::default(),
    };
    let point = page.min + vec2(105., 132.);
    frame(&mut app, vec![]);
    frame(
        &mut app,
        vec![egui::Event::PointerMoved(point), click(point, true)],
    );
    frame(&mut app, vec![click(point, false)]);
    frame(&mut app, vec![egui::Event::Text("typed ".into())]);
    let typed = app.content.existing.as_ref().unwrap().text.clone();
    assert!(typed.contains("typed "));
    timings("type/backspace", |i| {
        let event = if i % 2 == 0 {
            egui::Event::Text("x".into())
        } else {
            egui::Event::Key {
                key: egui::Key::Backspace,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }
        };
        frame(&mut app, vec![event]);
        assert_eq!(
            app.content.existing.as_ref().unwrap().text.len(),
            typed.len() + 1 - i % 2
        );
    });
    frame(&mut app, vec![click(point, true)]);
    let mut end = point;
    timings("drag", |i| {
        end = point + vec2(25. + (i % 50) as f32, 40. + (i % 40) as f32);
        frame(&mut app, vec![egui::Event::PointerMoved(end)]);
    });
    frame(&mut app, vec![click(end, false)]);
    let start = Instant::now();
    app.finish_existing_text(&ctx);
    while app.content.busy {
        app.content_events(&ctx);
        assert!(start.elapsed() < Duration::from_secs(60));
        std::thread::sleep(Duration::from_millis(1));
    }
    let session = app.tabs[0].session.as_ref().unwrap();
    let mark = &session.annotations[0];
    assert_eq!(mark.kind.text(), Some(typed.as_str()));
    assert_eq!(&mark.rect[..2], &[124., 199.]);
    println!("commit_ms={}", start.elapsed().as_millis());
}

/// A magnified page only shows part of a dense table. Keep the original
/// operator ordinals when the pointer moves between visible fragments.
#[test]
#[ignore = "opt-in dense page timing, use --release --nocapture"]
fn dense_edit_overlay() {
    let ctx = egui::Context::default();
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    let bytes = load_pdf::report(1, 32);
    let run = mypdf_milestone0::text_geometry::runs(&bytes, 1)
        .unwrap()
        .remove(0);
    app.open_memory("table.pdf".into(), bytes, &ctx);
    let start = Instant::now();
    while app.tabs[0].session.is_none() {
        app.events(&ctx);
        assert!(start.elapsed() < Duration::from_secs(30));
        std::thread::sleep(Duration::from_millis(5));
    }
    let tab = &app.tabs[0];
    let key = (tab.id, tab.session.as_ref().unwrap().revision(), 0);
    let runs = (0..2000)
        .map(|i| {
            let x = (i % 20) as f32 * 20.;
            let y = (i / 20) as f32 * 5.;
            document::TextRun {
                operator_index: i,
                rect: Some([x, y, x + 17., y + 4.]),
                ..run.clone()
            }
        })
        .collect();
    app.content.inspection = Some(Inspection {
        key,
        guides: Default::default(),
        text: Ok(runs),
        images: Ok(vec![]),
        fields: Ok(vec![]),
        designed: Ok(vec![]),
    });
    let mut frame = |i| {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(800., 600.))),
            events: vec![egui::Event::PointerMoved(pos2(
                22. + (i % 9) as f32 * 80.,
                50.,
            ))],
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let page = Rect::from_min_size(pos2(10., -800.), vec2(1600., 2000.));
                existing_overlay(&mut app.content, tab, ui, 0, page, 4.);
            });
        });
        std::hint::black_box(ctx.tessellate(output.shapes, output.pixels_per_point));
    };
    frame(0);
    frame(1);
    timings("dense_hover", &mut frame);
    assert!(
        ctx.read_response(egui::Id::new((tab.id, 0_usize, "existing_text", 841_usize)))
            .unwrap()
            .hovered()
    );
}

/// Measure the complete desktop UI path independently of the inline editor.
/// Wait for background indexing and rasterization before timing warm navigation.
#[test]
#[ignore = "opt-in full desktop frame timings, use --release --nocapture"]
fn desktop_navigation() {
    let ctx = egui::Context::default();
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    let start = Instant::now();
    for i in 0..8 {
        let bytes = if i == 0 {
            load_pdf::report(1000, 2048)
        } else {
            load_pdf::report(12, 256)
        };
        app.open_memory(format!("benchmark-{i}.pdf").into(), bytes, &ctx);
    }
    let frame = |app: &mut Viewer| {
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1366., 768.))),
                ..Default::default()
            },
            |ctx| eframe::App::update(app, ctx, &mut eframe::Frame::_new_kittest()),
        );
        std::hint::black_box(ctx.tessellate(output.shapes, output.pixels_per_point));
    };
    let wait = |app: &mut Viewer| {
        loop {
            frame(app);
            assert!(
                start.elapsed() < Duration::from_secs(90),
                "{:?}",
                app.status
            );
            if app
                .tabs
                .iter()
                .all(|t| t.index_done && t.pending.is_empty())
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    app.active = 0;
    app.sidebar = false;
    app.inspector = false;
    wait(&mut app);
    assert_eq!(app.tabs[0].pages.len(), 1000);
    assert!(
        app.tabs[0].text[999]
            .as_ref()
            .unwrap()
            .text
            .contains("1000")
    );
    println!("indexed_ms={}", start.elapsed().as_millis());
    mypdf_milestone0::render_fonts::warm_up();
    for i in (0..8).rev() {
        app.active = i;
        app.tabs[i].set_zoom(Zoom::Scale(1.));
        app.tabs[i].jump(if i == 0 { 500 } else { 0 });
        wait(&mut app);
        assert!(!app.tabs[i].rasters.is_empty());
    }
    let layout = app.tabs[0].document_layout.clone().unwrap();
    // A single batch can take just 30 microseconds. Check every batch,
    // including the warm-up, then use the median to limit preemption noise.
    let lookups = || {
        let begin = Instant::now();
        let mut sum = 0usize;
        for i in 0..10_000 {
            let page = (i * 137) % 1000;
            let view = std::hint::black_box(layout.rects[page]);
            sum += layout.visible_page(view, 0, reading::PageLayout::Continuous);
        }
        let elapsed = begin.elapsed();
        assert_eq!(sum, 4_995_000);
        elapsed
    };
    lookups();
    let mut batches = [Duration::ZERO; 31];
    for time in &mut batches {
        *time = lookups();
    }
    batches.sort_unstable();
    println!(
        "viewport_10k_us={} batches={}",
        batches[batches.len() / 2].as_micros(),
        batches.len()
    );
    timings("warm_scroll", |i| {
        app.tabs[0].jump = Some((500, Some((i % 40) as f32)));
        frame(&mut app);
        assert_eq!(app.tabs[0].page, 500);
    });
    timings("switch_tab", |i| {
        app.active = i % 8;
        frame(&mut app);
        assert_eq!(app.active, i % 8);
    });
    assert!(app.tabs.iter().all(|t| t.render_errors.is_empty()));
}

/// Includes the work that a warm in-memory scroll test misses. Stop timing
/// when the expected texture is in the draw list, not on an earlier repaint
/// of the tab strip, a placeholder, or the previous page. This excludes the
/// display compositor; desktop_frames measures GPU completion separately.
#[test]
#[ignore = "disk-backed mixed session, use --release --nocapture"]
fn mixed_session_latency() {
    use mypdf_milestone0::home::ReadingState;
    let ctx = egui::Context::default();
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    let dir = tempfile::tempdir().unwrap();
    let mut paths = vec![];
    for i in 0..15 {
        let path = dir.path().join(format!("report-{i}.pdf"));
        let side = if i % 5 == 4 { 3456 } else { 1408 };
        std::fs::write(&path, load_pdf::report(40, side)).unwrap();
        paths.push(path.canonicalize().unwrap());
    }
    let positions: Vec<_> = (0..1024)
        .map(|i| {
            (
                dir.path().join(format!("older-{i}.pdf")),
                ReadingState::default(),
            )
        })
        .collect();
    app.home.save_reading(&positions).unwrap();
    let started = Instant::now();
    for path in &paths {
        app.open(path.clone(), &ctx);
    }
    let mut times = Vec::new();
    let mut frame_times = Vec::new();
    for index in (0..15).rev().chain(0..15) {
        let begin = if times.is_empty() {
            started
        } else {
            Instant::now()
        };
        app.active = index;
        loop {
            let frame = Instant::now();
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1200., 820.))),
                    ..Default::default()
                },
                |ctx| eframe::App::update(&mut app, ctx, &mut eframe::Frame::_new_kittest()),
            );
            let primitives = ctx.tessellate(output.shapes, output.pixels_per_point);
            frame_times.push(frame.elapsed().as_micros());
            let tab = &app.tabs[index];
            assert_eq!(tab.path, paths[index]);
            assert!(
                begin.elapsed() < Duration::from_secs(15),
                "{:?}",
                app.status
            );
            if let Some(&size) = tab.pages.first() {
                let full = viewer::raster_key(0, size, tab.scale * output.pixels_per_point, false);
                if let Some(raster) = tab.rasters.get(&full)
                    && primitives.iter().any(|p| {
                        matches!(&p.primitive,
                        epaint::Primitive::Mesh(mesh) if mesh.texture_id == raster.texture.id())
                    })
                {
                    assert_eq!(tab.page, 0);
                    times.push(begin.elapsed().as_micros());
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    assert_eq!(app.home.recent_paths().len(), paths.len());
    let mut saves = Vec::new();
    for page in 1..=20 {
        let state = ReadingState {
            page,
            ..Default::default()
        };
        let start = Instant::now();
        app.home
            .save_reading(&[(paths[0].clone(), state.clone())])
            .unwrap();
        saves.push(start.elapsed().as_micros());
        assert_eq!(app.home.reading(&paths[0]), Some(state));
    }
    println!("first_page_us={}", times[0]);
    for (metric, values) in [
        ("switch_to_full_page", &mut times[1..]),
        ("ui_frame", &mut frame_times[..]),
        ("reading_checkpoint", &mut saves[..]),
    ] {
        values.sort_unstable();
        let n = values.len();
        println!(
            "{metric} samples={n} p50_us={} p95_us={} max_us={} over_50ms={}",
            values[(n - 1) / 2],
            values[(95 * n).div_ceil(100) - 1],
            values[n - 1],
            values.iter().filter(|&&us| us > 50_000).count()
        );
    }
}

#[test]
#[ignore = "long session stress test, synthetic documents only"]
fn repeated_tab_lifetime() {
    use mypdf_milestone0::annotations::{Annotation, Kind};
    let ctx = egui::Context::default();
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    let bytes = load_pdf::report(6, 512);
    let mut sources = Vec::new();
    let cycles = std::env::var("ASHINA_TAB_CYCLES")
        .map(|s| s.parse::<usize>().expect("expected a cycle count"))
        .unwrap_or(25);
    assert!((1..=1000).contains(&cycles));
    for cycle in 0..cycles {
        for i in 0..8 {
            app.open_memory(
                format!("stress-{cycle}-{i}.pdf").into(),
                bytes.clone(),
                &ctx,
            );
        }
        let deadline = Instant::now() + Duration::from_secs(30);
        while app.tabs.iter().any(|t| !t.index_done) {
            app.events(&ctx);
            assert!(Instant::now() < deadline, "{:?}", app.status);
            std::thread::yield_now();
        }
        assert_eq!(app.tabs.len(), 8);
        for tab in &mut app.tabs {
            tab.request(viewer::raster_key(0, tab.pages[0], 1., false));
            tab.request(viewer::raster_key(0, tab.pages[0], 0.2, true));
        }
        while app.tabs.iter().any(|t| t.rasters.len() < 2) {
            app.events(&ctx);
            assert!(
                app.tabs.iter().all(|t| t.render_errors.is_empty()),
                "{:?}",
                app.status
            );
            assert!(Instant::now() < deadline, "raster timeout at cycle {cycle}");
            std::thread::sleep(Duration::from_millis(1));
        }
        let _ = ctx.run(Default::default(), |_| {});
        let textures: Vec<_> = app
            .tabs
            .iter()
            .flat_map(|tab| tab.rasters.values().map(|r| r.texture.id()))
            .collect();
        assert_eq!(textures.len(), 16);
        for tab in &mut app.tabs {
            let s = tab.session.as_mut().unwrap();
            sources.push(Arc::downgrade(&s.source));
            // In-memory PDFs start unsaved. Establish a saved revision so undo
            // is checked against a known checkpoint rather than a new document.
            assert!(s.dirty());
            s.mark_saved(s.revision());
            let mark =
                Annotation::new(0, [10., 20., 60., 70.], Kind::Rectangle, Default::default());
            s.commit(vec![mark.clone()]).unwrap();
            s.undo();
            assert!(s.annotations.is_empty());
            s.redo();
            assert_eq!(s.annotations, [mark]);
            s.undo();
            assert!(!s.dirty());
        }
        app.inspect_content(&ctx);
        assert!(app.content.key.is_some());
        while !app.tabs.is_empty() {
            app.close(app.active);
        }
        app.trim_cache();
        let delta = ctx.run(Default::default(), |_| {}).textures_delta;
        for id in textures {
            assert!(
                ctx.tex_manager().read().meta(id).is_none(),
                "retained texture {id:?}"
            );
            assert!(delta.free.contains(&id), "missing texture release {id:?}");
        }
        assert!(app.content.key.is_none() && app.content.inspection.is_none());
        assert_eq!(app.editor.image_cache_bytes(), 0);
        while sources.iter().any(|s| s.strong_count() != 0) {
            app.content_events(&ctx);
            assert!(
                Instant::now() < deadline,
                "retained PDF after cycle {cycle}"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        sources.clear();
    }
    println!(
        "documents_closed={} textures_released={} sources_retained=0",
        cycles * 8,
        cycles * 16
    );
}
