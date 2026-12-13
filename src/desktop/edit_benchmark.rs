//! Opt-in CPU timing of the native editor. No window, GPU presentation or user documents.
use super::*;
use std::time::{Duration, Instant};
#[path = "../../tests/support/load_pdf.rs"]
mod load_pdf;

fn timings(label: &str, mut sample: impl FnMut(usize)) {
    let mut times = Vec::new();
    for i in 0..200 {
        let start = Instant::now();
        sample(i);
        times.push(start.elapsed().as_micros());
    }
    times.sort_unstable();
    println!(
        "{label} samples=200 p50_us={} p95_us={} max_us={}",
        times[99], times[189], times[199]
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
        let _ = ctx.tessellate(output.shapes, output.pixels_per_point);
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
