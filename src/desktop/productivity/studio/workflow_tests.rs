use super::super::tests::fixture;
use super::*;
use mypdf_milestone0::{
    automation::{Reply, Request, Target},
    pages::{A4, Operation},
    properties,
};
use std::time::{Duration, Instant};

fn settle(app: &mut Viewer, ctx: &egui::Context) {
    let deadline = Instant::now() + Duration::from_secs(15);
    for i in 0.. {
        assert!(Instant::now() < deadline, "{}", app.productivity.message);
        app.events(ctx);
        app.content_events(ctx);
        app.page_events(ctx);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            app.productivity_windows(ctx)
        });
        // A page operation finishes before the renderer reopens the changed PDF.
        // Wait for the same editability gate as content_change, even under load.
        if i >= 3
            && !app.organizer.busy
            && !app.content.busy
            && !app.productivity.busy
            && app.tabs[0].session.as_ref().is_some_and(|s| s.editable)
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(6));
    }
}

#[test]
fn record_committed_actions_undo_and_replay_from_original() -> anyhow::Result<()> {
    let (mut app, ctx) = fixture();
    let original = app.tabs[0].session.as_ref().unwrap().source.clone();
    app.action("record_workflow", &ctx);
    assert!(app.productivity.recording());
    let id = app.tabs[0].id;
    app.productivity
        .record_commit(id + 1, 1, Some(Step::RemoveMetadata));
    app.page_change(
        &ctx,
        Operation::InsertBlank {
            at: 1,
            width: A4[0],
            height: A4[1],
        },
    );
    settle(&mut app, &ctx);
    app.page_change(
        &ctx,
        Operation::Rotate {
            pages: vec![0],
            clockwise: true,
        },
    );
    settle(&mut app, &ctx);
    assert_eq!(app.productivity.record.as_ref().unwrap().active, 2);
    app.editor_undo(false);
    assert_eq!(app.productivity.record.as_ref().unwrap().active, 1);
    app.editor_undo(true);
    assert_eq!(app.productivity.record.as_ref().unwrap().active, 2);
    app.editor_undo(false);
    settle(&mut app, &ctx);
    let mut metadata = properties::read(&app.tabs[0].session.as_ref().unwrap().source)?.metadata;
    let value = r#"A "quoted" title + Türkçe"#;
    metadata.fields[0] = value.into();
    app.content_change(&ctx, crate::desktop::content::Edit::Metadata(metadata));
    settle(&mut app, &ctx);
    assert_eq!(
        properties::read(&app.tabs[0].session.as_ref().unwrap().source)?
            .metadata
            .fields[0],
        value
    );
    app.page_change(&ctx, Operation::Delete(vec![0, 1]));
    settle(&mut app, &ctx);
    let current = app.tabs[0].session.as_ref().unwrap().source.clone();
    app.action("record_workflow", &ctx);
    settle(&mut app, &ctx);
    let state = &mut app.productivity;
    assert!(state.studio.screen == Screen::Recorded);
    assert_eq!(&**state.source.as_ref().unwrap(), original.as_ref());
    assert_eq!(
        state.studio.flow.steps.len(),
        2,
        "{}",
        state.studio.flow.source()
    );
    state.automation_preview(&ctx, false);
    settle(&mut app, &ctx);
    let preview = app
        .productivity
        .preview
        .as_ref()
        .unwrap_or_else(|| panic!("{}", app.productivity.message));
    assert_eq!(properties::read(&preview.bytes)?.metadata.fields[0], value);
    assert_eq!(
        lopdf::Document::load_mem(&preview.bytes)?.get_pages().len(),
        2
    );
    assert!(Arc::ptr_eq(
        &current,
        &app.tabs[0].session.as_ref().unwrap().source
    ));
    Ok(())
}

#[test]
fn recorded_geometry_keeps_fractional_points_and_reorder_direction() -> anyhow::Result<()> {
    let mut bytes = mypdf_milestone0::convert::blank(590., 840.)?;
    let mut flow = Flow {
        steps: vec![],
        ..Default::default()
    };
    for op in [
        Operation::InsertBlank {
            at: 1,
            width: A4[0],
            height: A4[1],
        },
        Operation::Resize {
            pages: vec![0],
            width: 612.5,
            height: 775.25,
        },
        Operation::Crop {
            pages: vec![0],
            margins: [2.5, 4., 8.25, 9.],
        },
        Operation::Reorder(vec![1, 0]),
    ] {
        flow.steps.push(recorder::page_step(&op).unwrap());
    }
    let out = flow.run(std::mem::take(&mut bytes), Arc::default())?;
    let pdf = lopdf::Document::load_mem(&out.bytes)?;
    let page = pdf.get_dictionary(pdf.get_pages()[&2])?;
    assert_eq!(page.get(b"MediaBox")?.as_array()?[2].as_float()?, 612.5);
    assert!(page.has(b"CropBox"));
    assert!(
        recorder::page_step(&Operation::InsertPdf {
            at: 0,
            bytes: vec![1, 2]
        })
        .is_none()
    );
    Ok(())
}

#[test]
fn named_menu_runs_on_a_copy_and_quick_batch_can_be_edited() {
    let (mut app, ctx) = fixture();
    app.action("run_script:7:rotate_script", &ctx);
    settle(&mut app, &ctx);
    assert!(app.productivity.studio.screen == Screen::Run);
    assert!(
        app.productivity.preview.is_some(),
        "{}",
        app.productivity.message
    );
    assert_eq!(app.tabs[0].session.as_ref().unwrap().revision(), 0);
    app.productivity.navigate(Destination::Close);
    app.productivity.prefs.recipe = BatchOptions {
        ocr: true,
        numbers: true,
        watermark: "Review".into(),
        compression: Some(1),
        opacity: 0.2,
    };
    app.action("batch", &ctx);
    settle(&mut app, &ctx);
    let studio = &mut app.productivity.studio;
    assert!(studio.screen == Screen::Batch);
    assert!(!studio.dirty());
    assert_eq!(
        studio.flow.steps,
        [
            Step::Ocr,
            Step::PageNumbers,
            Step::Watermark {
                text: "Review".into(),
                percent: 20
            },
            Step::Compress {
                quality: Quality::Balanced
            }
        ]
    );
    studio.screen = Screen::Editor;
    assert!(studio.dirty());
}

#[test]
fn menu_runs_only_enabled_scripts_and_waits_for_resources() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let mut studio = Studio::default();
    studio.library.catalog = catalog::Catalog::load(dir.path().into())?;
    let ids: Vec<_> = studio
        .library
        .catalog
        .shortcuts
        .iter()
        .map(|e| e.id)
        .collect();
    for id in ids {
        studio.prepare_run(id);
        assert!(!studio.resources_visible());
        assert!(studio.enabled());
    }
    let flow = Flow {
        name: "Use artwork".into(),
        steps: vec![Step::Script {
            code: "doc.add_image (1, 20, 20, 42, 42);".into(),
        }],
        ..Default::default()
    };
    let id = studio.library.catalog.save(None, flow, true)?;
    studio.prepare_run(id);
    assert!(studio.resources_visible());
    studio.library.catalog.toggle(id)?;
    assert!(!studio.enabled());
    assert!(!studio.library.catalog.shortcuts.iter().any(|e| e.id == id));
    studio.prepare_run(1);
    assert!(!studio.resources_visible());
    Ok(())
}

#[test]
fn favorites_follow_edits_and_disabled_scripts_leave_the_menu() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let load = || catalog::Catalog::load(dir.path().into());
    let mut scripts = load()?;
    scripts.favorite(7)?;
    scripts.rename(7, "My rotation")?;
    let mut scripts = load()?;
    assert_eq!(scripts.shortcuts[0].name, "My rotation");
    assert_eq!(scripts.shortcuts[0].symbol, "rotate_script");
    assert!(scripts.shortcuts[0].favorite);
    scripts.toggle(7)?;
    assert!(!load()?.shortcuts.iter().any(|r| r.id == 7));
    scripts.toggle(7)?;
    assert_eq!(load()?.shortcuts[0].id, 7);
    Ok(())
}

#[test]
fn pause_and_input_travel_through_the_preview_worker_and_cancel_unblocks_it() -> anyhow::Result<()>
{
    let (_, ctx) = fixture();
    let mut state = State::default();
    state.source = Some(Arc::new(mypdf_milestone0::convert::blank(200., 300.)?));
    state.studio.flow.steps = vec![Step::Ask {
        target: Target::Author,
        label: "Name".into(),
    }];
    state.studio.inspector.open(state.studio.flow.source());
    state.automation_preview(&ctx, false);
    let mut saw_pause = false;
    let mut saw_prompt = false;
    loop {
        match state.rx.recv_timeout(Duration::from_secs(5))? {
            Event::Interact(Request::Paused(p), tx) => {
                assert_eq!(p.line, 1);
                saw_pause = true;
                tx.send(Reply::Continue(Default::default())).unwrap();
            }
            Event::Interact(Request::Ask(q, 1), tx) => {
                assert_eq!(q.label, "Name");
                saw_prompt = true;
                tx.send(Reply::Answer("Test".into())).unwrap();
            }
            Event::Preview(Ok(p)) => {
                assert_eq!(properties::read(&p.bytes)?.metadata.fields[1], "Test");
                break;
            }
            Event::Row(_) => {}
            Event::Failure(e) => panic!("{e}"),
            _ => panic!("Unexpected event"),
        }
    }
    assert!(saw_prompt && saw_pause);
    state.automation_preview(&ctx, false);
    let _waiting = state.rx.recv_timeout(Duration::from_secs(5))?;
    assert!(matches!(_waiting, Event::Interact(..)));
    state.cancel.cancel();
    assert!(matches!(
        state.rx.recv_timeout(Duration::from_secs(5))?,
        Event::Failure(_)
    ));
    Ok(())
}
