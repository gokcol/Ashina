//! Manual visual QA of the actual egui layout, without a window server.
//! Run with MYPDF_PREVIEW_DIR and `cargo test --bin ashina native_visual_preview -- --ignored`.
use super::*;
use eframe::App;

mod dialog_qa;

#[test]
#[ignore = "Render the eraser inspector and verify the preview before release"]
fn eraser_modes_preview() {
    use super::tests::{click_event, test_button_center};
    use mypdf_milestone0::annotations::{Annotation, Kind, Style};
    let root = PathBuf::from(std::env::var_os("MYPDF_PREVIEW_DIR").expect("Set MYPDF_PREVIEW_DIR"));
    std::fs::create_dir_all(&root).unwrap();
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    ctx.set_theme(egui::ThemePreference::Light);
    let pdf = mypdf_milestone0::convert::blank(560., 365.).unwrap();
    let pdf = mypdf_milestone0::content::add_text(
        &pdf,
        1,
        "Review workflow",
        [46., 46., 360., 34.],
        22.,
        [0.11, 0.17, 0.28],
    )
    .unwrap();
    app.open_memory("Workflow.pdf".into(), pdf, &ctx);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while app.tabs[0].session.is_none() {
        app.events(&ctx);
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    app.home.visible = false;
    app.editor.mode = editing::Mode::Draw;
    app.editor.select_tool(editing::Tool::Eraser);
    app.inspector = true;
    let stroke = |color, fill| Style {
        color,
        fill,
        width: 2.6,
        ..Default::default()
    };
    let marks = vec![
        Annotation::new(
            0,
            [48., 116., 188., 218.],
            Kind::Rectangle,
            stroke([0.12, 0.32, 0.83], Some([0.86, 0.92, 1.])),
        ),
        Annotation::new(
            0,
            [224., 166., 336., 168.],
            Kind::Line {
                start: [0., 0.5],
                end: [1., 0.5],
                arrow: true,
            },
            stroke([0.17, 0.23, 0.37], None),
        ),
        Annotation::new(
            0,
            [370., 116., 510., 218.],
            Kind::Ellipse,
            stroke([0.06, 0.5, 0.4], Some([0.83, 0.97, 0.91])),
        ),
        Annotation::new(
            0,
            [47., 80., 203., 86.],
            Kind::Ink {
                strokes: vec![vec![[0., 0.9], [0.3, 0.35], [0.7, 0.2], [1., 0.35]]],
            },
            stroke([0.93, 0.52, 0.1], None),
        ),
    ];
    app.tabs[0].session.as_mut().unwrap().commit(marks).unwrap();
    let mut preview = Preview {
        size: Some(vec2(1120., 620.)),
        ..Default::default()
    };
    preview.settle(&mut app, &ctx);
    for _ in 0..10 {
        preview.capture(&mut app, &ctx);
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    let out = preview.capture(&mut app, &ctx);
    let toggle = test_button_center(&out, "Objects");
    preview.save(&ctx, out, &root.join("ink.png"));
    for pressed in [true, false] {
        preview.capture_with(&mut app, &ctx, click_event(toggle, pressed));
    }
    preview.settle(&mut app, &ctx);
    let tab = &app.tabs[0];
    let (view, offset, _) = tab.document_view.unwrap();
    let layout = tab.document_layout.as_ref().unwrap();
    let at = view.min - offset + layout.rects[0].min.to_vec2() + vec2(280., 167.) * layout.scale;
    preview.capture_with(&mut app, &ctx, vec![egui::Event::PointerMoved(at)]);
    preview.capture_with(&mut app, &ctx, click_event(at, true));
    let out = preview.capture(&mut app, &ctx);
    preview.save(&ctx, out, &root.join("objects.png"));
    assert!(app.editor.eraser.preview(app.tabs[0].id, 1));
    assert_eq!(app.tabs[0].session.as_ref().unwrap().annotations.len(), 4);
    preview.capture_with(&mut app, &ctx, click_event(at, false));
    let out = preview.capture(&mut app, &ctx);
    preview.save(&ctx, out, &root.join("released.png"));
    assert_eq!(app.tabs[0].session.as_ref().unwrap().annotations.len(), 3);
}

#[test]
#[ignore = "Check the live Corners control against the same drawings in a saved PDF"]
fn rounded_corners_preview() {
    use mypdf_milestone0::annotations::{Annotation, Kind, Shape, Style};
    let root = PathBuf::from(std::env::var_os("MYPDF_PREVIEW_DIR").expect("Set MYPDF_PREVIEW_DIR"));
    std::fs::create_dir_all(&root).unwrap();
    let ctx = egui::Context::default();
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    ctx.set_theme(egui::ThemePreference::Light);
    let pdf = mypdf_milestone0::convert::blank(570., 430.).unwrap();
    app.open_memory("Rounded shapes.pdf".into(), pdf, &ctx);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while app.tabs[0].session.is_none() {
        app.events(&ctx);
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    app.home.visible = false;
    app.editor.mode = editing::Mode::Draw;
    app.editor.select_tool(editing::Tool::Select);
    app.inspector = true;
    let shape = |shape| Kind::Shape { shape };
    let kinds = [
        Kind::Rectangle,
        shape(Shape::Diamond),
        shape(Shape::Triangle),
        shape(Shape::Hexagon),
        shape(Shape::Pentagon),
        shape(Shape::Square),
        shape(Shape::Semicircle),
        Kind::Polygon {
            closed: true,
            points: vec![
                [0., 0.],
                [0.65, 0.],
                [1., 0.5],
                [0.65, 1.],
                [0., 1.],
                [0.35, 0.5],
            ],
        },
        shape(Shape::Cloud),
    ];
    let palette = [
        [0.09, 0.43, 0.36],
        [0.14, 0.37, 0.83],
        [0.48, 0.29, 0.76],
        [0.80, 0.32, 0.12],
    ];
    let mut marks = Vec::new();
    for (i, kind) in kinds.into_iter().enumerate() {
        let x = 115. + 170. * (i % 3) as f32;
        let y = 91. + 124. * (i / 3) as f32;
        let w = if i == 5 { 43. } else { 60. };
        let color = palette[i % palette.len()];
        marks.push(Annotation::new(
            0,
            [x - w, y - 43., x + w, y + 43.],
            kind,
            Style {
                corner_rounding: [42, 36, 31, 50, 45, 55, 48, 45, 96][i],
                color,
                fill: Some(color.map(|v| 0.83 + v * 0.17)),
                width: 2.8,
                ..Default::default()
            },
        ));
    }
    app.tabs[0].selected_annotation = Some(marks[0].id.clone());
    let session = app.tabs[0].session.as_mut().unwrap();
    session.commit(marks).unwrap();
    std::fs::write(
        root.join("Rounded-Shapes.pdf"),
        session.snapshot_bytes().unwrap(),
    )
    .unwrap();
    let mut preview = Preview {
        size: Some(vec2(1120., 800.)),
        ..Default::default()
    };
    preview.settle(&mut app, &ctx);
    let output = preview.capture(&mut app, &ctx);
    preview.save(&ctx, output, &root.join("corners.png"));
}

#[test]
#[ignore = "Renders the drawing fill inspector with a live shape selection"]
fn drawing_fill_preview() {
    use mypdf_milestone0::annotations::{Annotation, FillPattern, Gradient, Kind, Shape, Style};
    use mypdf_milestone0::pages::{self, Operation};
    let root = PathBuf::from(std::env::var_os("MYPDF_PREVIEW_DIR").expect("Set MYPDF_PREVIEW_DIR"));
    std::fs::create_dir_all(&root).unwrap();
    let ctx = egui::Context::default();
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    let mut document = mypdf_milestone0::convert::blank(540., 540.).unwrap();
    for at in 1..3 {
        document = pages::apply(
            &document,
            &Operation::InsertBlank {
                at,
                width: 540.,
                height: 540.,
            },
        )
        .unwrap();
    }
    app.open_memory(PathBuf::from("Shape fills.pdf"), document, &ctx);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while app.tabs[0].session.is_none() {
        app.events(&ctx);
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    app.home.visible = false;
    app.editor.mode = editing::Mode::Draw;
    app.inspector = true;
    let mut preview = Preview {
        size: Some(vec2(1290., 850.)),
        ..Default::default()
    };
    let mut marks = vec![
        Annotation::new(
            1,
            [70., 70., 255., 255.],
            Kind::Shape {
                shape: Shape::Hexagon,
            },
            Style {
                color: [0.08, 0.24, 0.45],
                fill: Some([0.12, 0.35, 0.9]),
                fill_pattern: FillPattern::Gradient,
                gradient: Some(Gradient {
                    end: [1., 0.72, 0.22],
                    angle: 45.,
                    stops: vec![
                        mypdf_milestone0::fill::GradientStop {
                            percent: 32,
                            color: [0.47, 0.26, 0.91],
                        },
                        mypdf_milestone0::fill::GradientStop {
                            percent: 68,
                            color: [0.98, 0.27, 0.54],
                        },
                    ],
                }),
                ..Default::default()
            },
        ),
        Annotation::new(
            1,
            [285., 70., 470., 255.],
            Kind::Ellipse,
            Style {
                color: [0.11, 0.43, 0.35],
                fill: Some([0.11, 0.58, 0.49]),
                fill_pattern: FillPattern::Crosshatch,
                hatch_spacing: Some(12.),
                ..Default::default()
            },
        ),
    ];
    for (page, count) in [(0, 2), (2, 3)] {
        let mut style = marks[0].style.clone();
        let gradient = style.gradient.as_mut().unwrap();
        gradient.set_color_count(style.fill.unwrap(), count);
        gradient.angle = if page == 0 { 0. } else { 90. };
        marks.push(Annotation::new(
            page,
            [70., 70., 470., 255.],
            Kind::Rectangle,
            style,
        ));
    }
    let session = app.tabs[0].session.as_mut().unwrap();
    session.commit(marks.clone()).unwrap();
    std::fs::write(
        root.join("shape-fills.pdf"),
        session.snapshot_bytes().unwrap(),
    )
    .unwrap();
    preview.settle(&mut app, &ctx);
    for _ in 0..8 {
        preview.capture(&mut app, &ctx);
    }
    app.sidebar = true;
    app.tabs[0].jump(1);
    for (index, theme, name) in [
        (0, egui::ThemePreference::Light, "gradient"),
        (1, egui::ThemePreference::Dark, "hatching"),
    ] {
        ctx.set_theme(theme);
        app.tabs[0].selected_annotation = Some(marks[index].id.clone());
        preview.settle(&mut app, &ctx);
        let output = preview.capture(&mut app, &ctx);
        preview.save(&ctx, output, &root.join(format!("{name}.png")));
    }
}

#[test]
#[ignore = "Renders the finger-drawing ribbon and floating toolbar"]
fn touch_tools_preview() {
    let root = PathBuf::from(std::env::var_os("MYPDF_PREVIEW_DIR").expect("Set MYPDF_PREVIEW_DIR"));
    std::fs::create_dir_all(&root).unwrap();
    let ctx = egui::Context::default();
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    ctx.set_theme(egui::ThemePreference::Light);
    app.open_memory(
        PathBuf::from("Drawing.pdf"),
        mypdf_milestone0::convert::blank(595., 842.).unwrap(),
        &ctx,
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while app.tabs[0].session.is_none() {
        app.events(&ctx);
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    app.home.visible = false;
    app.editor.mode = editing::Mode::Draw;
    touch_tools::preview(&ctx);
    let mut preview = Preview {
        size: Some(vec2(1200., 960.)),
        ..Default::default()
    };
    preview.settle(&mut app, &ctx);
    for _ in 0..12 {
        preview.capture(&mut app, &ctx);
    }
    let output = preview.capture(&mut app, &ctx);
    preview.save(&ctx, output, &root.join("touch-tools.png"));
}

#[test]
fn manage_form_menu_respects_permissions_and_confirms_changes() {
    use super::tests::{click_event, tap, test_button_center};
    for (size, touch) in [(vec2(1024., 720.), false), (vec2(720., 520.), true)] {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        if touch {
            touch_tools::preview(&ctx);
        }
        app.new_blank(&ctx);
        app.editor.mode = editing::Mode::Forms;
        let mut preview = Preview {
            size: Some(size),
            ..Default::default()
        };
        let wait = |preview: &mut Preview, app: &mut Viewer| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while app.fresh_inspection().is_none() {
                preview.capture(app, &ctx);
                assert!(std::time::Instant::now() < deadline, "{:?}", app.status);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            preview.settle(app, &ctx);
        };
        let check = |output: &egui::FullOutput, name: &str, enabled: bool| {
            let nodes = &output
                .platform_output
                .accesskit_update
                .as_ref()
                .unwrap()
                .nodes;
            let (_, node) = nodes
                .iter()
                .find(|(_, n)| n.label() == Some(name))
                .unwrap_or_else(|| panic!("Missing {name}"));
            assert_eq!(!node.is_disabled(), enabled, "{name}");
            let r = node.bounds().unwrap();
            assert!(
                r.x0 >= 0. && r.x1 <= size.x as f64 && r.y0 >= 0. && r.y1 <= size.y as f64,
                "{name} clipped at {size:?}: {r:?}"
            );
        };
        let choose = |preview: &mut Preview, app: &mut Viewer, name: &str| {
            let at = test_button_center(&preview.capture(app, &ctx), name);
            if touch {
                tap(at, |events| {
                    preview.capture_with(app, &ctx, events);
                });
            } else {
                for pressed in [true, false] {
                    preview.capture_with(app, &ctx, click_event(at, pressed));
                }
            }
            preview.settle(app, &ctx);
        };
        wait(&mut preview, &mut app);
        check(&preview.capture(&mut app, &ctx), "Manage form", false);
        app.preview_form();
        wait(&mut preview, &mut app);
        let revision = app.tabs[0].session.as_ref().unwrap().revision();
        for editable in [true, false] {
            app.tabs[0].session.as_mut().unwrap().editable = editable;
            preview.settle(&mut app, &ctx);
            choose(&mut preview, &mut app, "Manage form");
            let output = preview.capture(&mut app, &ctx);
            check(&output, "Export data…", true);
            for label in [
                "Tab order by rows",
                "Tab order by columns",
                "Show tab order numbers",
                "Import data…",
                "Clear form…",
                "Flatten fields…",
            ] {
                check(&output, label, editable);
            }
            if editable {
                if let Some(dir) = std::env::var_os("ASHINA_FORM_PREVIEW_DIR") {
                    let file = PathBuf::from(dir).join(format!("manage-{}.png", size.x));
                    preview.save(&ctx, output, &file);
                }
                choose(&mut preview, &mut app, "Show tab order numbers");
                assert!(app.forms.show_order);
                for (action, confirm) in [("Clear form…", "Clear"), ("Flatten fields…", "Flatten")]
                {
                    choose(&mut preview, &mut app, "Manage form");
                    choose(&mut preview, &mut app, action);
                    check(&preview.capture(&mut app, &ctx), confirm, true);
                    choose(&mut preview, &mut app, "Cancel");
                    assert_eq!(app.tabs[0].session.as_ref().unwrap().revision(), revision);
                }
            }
        }
    }
}

#[test]
fn settings_title_close_stays_clickable_in_the_full_app() {
    use super::tests::{click_event, tap};
    for (size, touch, panel) in [
        (vec2(1200., 960.), false, digital::Panel::Interface),
        (vec2(720., 820.), false, digital::Panel::Interface),
        (vec2(720., 480.), false, digital::Panel::Interface),
        (vec2(1024., 640.), false, digital::Panel::Ink),
        (vec2(720., 480.), true, digital::Panel::Ink),
        (vec2(1024., 640.), true, digital::Panel::Touch),
        (vec2(1200., 820.), true, digital::Panel::Interface),
    ] {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("preview_portable_menu"), true));
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        if touch {
            touch_tools::preview(&ctx);
        }
        app.digital.open_settings(false);
        app.digital.panel = panel;
        let mut preview = Preview {
            size: Some(size),
            ..Default::default()
        };
        preview.settle(&mut app, &ctx);
        // Font measurement, window sizing, and viewport constraints settle
        // over several frames in the complete app.
        for _ in 0..8 {
            preview.capture(&mut app, &ctx);
        }
        let output = preview.capture(&mut app, &ctx);
        let r = output
            .platform_output
            .accesskit_update
            .unwrap()
            .nodes
            .into_iter()
            .find(|(_, n)| n.label() == Some("Close window"))
            .unwrap()
            .1
            .bounds()
            .unwrap();
        assert!(r.y0 >= 0. && r.y1 <= f64::from(size.y), "{size:?}: {r:?}");
        assert!(r.x0 >= 0. && r.x1 <= f64::from(size.x), "{size:?}: {r:?}");
        assert!(r.width() >= 32. && r.height() >= 32., "{r:?}");
        let center = pos2(((r.x0 + r.x1) / 2.) as f32, ((r.y0 + r.y1) / 2.) as f32);
        if touch {
            tap(center + vec2(12., -10.), |events| {
                preview.capture_with(&mut app, &ctx, events);
            });
        } else {
            for pressed in [true, false] {
                preview.capture_with(&mut app, &ctx, click_event(center, pressed));
            }
        }
        preview.capture(&mut app, &ctx);
        assert!(
            !app.digital.open,
            "Close must work at {size:?}, touch={touch}"
        );
    }
}

#[test]
#[ignore = "Renders the Settings redesign and new visual styles"]
fn settings_styles_preview() {
    let root = PathBuf::from(std::env::var_os("MYPDF_PREVIEW_DIR").expect("Set MYPDF_PREVIEW_DIR"));
    std::fs::create_dir_all(&root).unwrap();
    for (name, style, dark, size) in [
        ("studio", theme::Style::Studio, false, vec2(1200., 960.)),
        (
            "touch-settings",
            theme::Style::Studio,
            false,
            vec2(1200., 960.),
        ),
        (
            "ink-settings",
            theme::Style::Studio,
            false,
            vec2(1200., 960.),
        ),
        (
            "styles-settings",
            theme::Style::Studio,
            false,
            vec2(1200., 960.),
        ),
        (
            "identities-settings",
            theme::Style::Studio,
            false,
            vec2(1200., 960.),
        ),
        (
            "trusted-settings",
            theme::Style::Studio,
            false,
            vec2(1200., 960.),
        ),
        ("studio-dark", theme::Style::Studio, true, vec2(1200., 960.)),
        ("sage", theme::Style::Sage, false, vec2(1200., 960.)),
        ("sage-dark", theme::Style::Sage, true, vec2(1200., 960.)),
        (
            "studio-narrow",
            theme::Style::Studio,
            false,
            vec2(720., 820.),
        ),
    ] {
        if std::env::var("MYPDF_PREVIEW_STYLE").is_ok_and(|filter| filter != name) {
            continue;
        }
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        ctx.set_theme(if dark {
            egui::ThemePreference::Dark
        } else {
            egui::ThemePreference::Light
        });
        ui::set_visual_style(&ctx, style).unwrap();
        let mut preview = Preview {
            size: Some(size),
            ..Default::default()
        };
        if name == "studio" {
            preview.settle(&mut app, &ctx);
            let output = preview.capture(&mut app, &ctx);
            preview.save(&ctx, output, &root.join(format!("{name}-home.png")));
        }
        app.digital.open = true;
        if name == "touch-settings" {
            touch_tools::preview(&ctx);
        }
        app.digital.panel = match name {
            "touch-settings" => digital::Panel::Touch,
            "ink-settings" => digital::Panel::Ink,
            "styles-settings" => digital::Panel::Styles,
            "identities-settings" => digital::Panel::Identities,
            "trusted-settings" => digital::Panel::Trusted,
            _ => digital::Panel::Interface,
        };
        preview.settle(&mut app, &ctx);
        for _ in 0..8 {
            preview.capture(&mut app, &ctx);
        }
        let output = preview.capture(&mut app, &ctx);
        preview.save(&ctx, output, &root.join(format!("{name}-settings.png")));
    }
}

#[test]
#[ignore = "Renders update windows for visual review"]
fn update_windows_preview() {
    let root = PathBuf::from(std::env::var_os("MYPDF_PREVIEW_DIR").expect("Set MYPDF_PREVIEW_DIR"));
    std::fs::create_dir_all(&root).unwrap();
    let ctx = egui::Context::default();
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    let mut preview = Preview {
        size: Some(vec2(740., 660.)),
        ..Default::default()
    };
    for (name, action, theme) in [
        ("about", "about", egui::Theme::Light),
        ("whats-new", "whats_new", egui::Theme::Light),
        ("help", "help", egui::Theme::Dark),
        ("about-dark", "about", egui::Theme::Dark),
    ] {
        ctx.set_theme(theme);
        app.action(action, &ctx);
        preview.settle(&mut app, &ctx);
        let output = preview.capture(&mut app, &ctx);
        preview.save(&ctx, output, &root.join(format!("{name}.png")));
    }
    ctx.set_theme(egui::Theme::Light);
    preview.size = Some(vec2(720., 480.));
    for (name, channel) in [
        ("mac-update", mypdf_milestone0::updates::Channel::MacArm),
        ("store-update", mypdf_milestone0::updates::Channel::Store),
    ] {
        app.updates.preview_available(channel);
        preview.settle(&mut app, &ctx);
        let output = preview.capture(&mut app, &ctx);
        preview.save(&ctx, output, &root.join(format!("{name}.png")));
    }
}

#[test]
#[ignore = "Renders Home and its customization popup"]
fn home_layout_preview() {
    let root = PathBuf::from(std::env::var_os("MYPDF_PREVIEW_DIR").expect("Set MYPDF_PREVIEW_DIR"));
    std::fs::create_dir_all(&root).unwrap();
    for (name, size) in [
        ("home", vec2(1200., 960.)),
        ("home-narrow", vec2(720., 1000.)),
    ] {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        let mut preview = Preview {
            size: Some(size),
            ..Default::default()
        };
        preview.settle(&mut app, &ctx);
        let output = preview.capture(&mut app, &ctx);
        let nodes = output.platform_output.accesskit_update.as_ref().unwrap();
        let r = nodes
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some("Customize"))
            .unwrap()
            .1
            .bounds()
            .unwrap();
        let pos = pos2(((r.x0 + r.x1) / 2.) as f32, ((r.y0 + r.y1) / 2.) as f32);
        preview.save(&ctx, output, &root.join(format!("{name}.png")));
        for pressed in [true, false] {
            preview.capture_with(
                &mut app,
                &ctx,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        preview.settle(&mut app, &ctx);
        let output = preview.capture(&mut app, &ctx);
        preview.save(&ctx, output, &root.join(format!("{name}-customize.png")));
    }
}

#[derive(Default)]
struct Preview {
    textures: HashMap<egui::TextureId, egui::ColorImage>,
    time: f64,
    size: Option<egui::Vec2>,
}
impl Preview {
    fn capture(&mut self, app: &mut Viewer, ctx: &egui::Context) -> egui::FullOutput {
        self.capture_with(app, ctx, vec![])
    }
    fn capture_with(
        &mut self,
        app: &mut Viewer,
        ctx: &egui::Context,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        self.time += 1. / 60.;
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    pos2(0.0, 0.0),
                    self.size.unwrap_or(vec2(1200.0, 820.0)),
                )),
                max_texture_side: Some(8192),
                time: Some(self.time),
                events,
                ..Default::default()
            },
            |ctx| app.update(ctx, &mut eframe::Frame::_new_kittest()),
        );
        self.textures_for(&output);
        output
    }

    fn textures_for(&mut self, output: &egui::FullOutput) {
        for (id, delta) in &output.textures_delta.set {
            let egui::ImageData::Color(image) = &delta.image;
            if let Some([x, y]) = delta.pos {
                let target = self.textures.get_mut(id).unwrap();
                for row in 0..image.size[1] {
                    let offset = (y + row) * target.size[0] + x;
                    target.pixels[offset..offset + image.size[0]].copy_from_slice(
                        &image.pixels[row * image.size[0]..(row + 1) * image.size[0]],
                    );
                }
            } else {
                self.textures.insert(*id, (**image).clone());
            }
        }
    }

    /// Async document loading can finish on any frame. Give newly visible
    /// areas their first layout, then advance past fade/scroll animations and
    /// allow measured popup sizes to settle before taking a reference image.
    /// This uses virtual time, not a wall-clock sleep or disabled animations.
    fn settle(&mut self, app: &mut Viewer, ctx: &egui::Context) {
        self.capture(app, ctx);
        self.time = self.time.ceil() + f64::from(ctx.style().animation_time) + 1.;
        for _ in 0..4 {
            self.capture(app, ctx);
        }
    }
    fn save(&self, ctx: &egui::Context, output: egui::FullOutput, path: &std::path::Path) {
        let scale = output.pixels_per_point;
        let size = self.size.unwrap_or(vec2(1200.0, 820.0));
        let (w, h) = ((size.x * scale) as u32, (size.y * scale) as u32);
        let mut canvas = image::RgbaImage::from_pixel(w, h, image::Rgba([232, 237, 245, 255]));
        let cross = |a: egui::Vec2, b: egui::Vec2| a.x * b.y - a.y * b.x;
        for primitive in ctx.tessellate(output.shapes, scale) {
            let egui::epaint::Primitive::Mesh(mesh) = primitive.primitive else {
                continue;
            };
            let Some(texture) = self.textures.get(&mesh.texture_id) else {
                continue;
            };
            for triangle in mesh.indices.chunks_exact(3) {
                let v = triangle.map_vertices(&mesh.vertices);
                let points = v.map(|vertex| vertex.pos.to_vec2() * scale);
                let area = cross(points[1] - points[0], points[2] - points[0]);
                if area.abs() < 0.0001 {
                    continue;
                }
                // Adjacent triangles must not blend their shared diagonal twice.
                // Use half-open edges like a hardware rasterizer.
                let include = [(1, 2), (2, 0), (0, 1)].map(|(a, b)| {
                    let edge = (points[b] - points[a]) * area.signum();
                    edge.y < 0. || (edge.y == 0. && edge.x > 0.)
                });
                let minimum = points
                    .iter()
                    .fold(primitive.clip_rect.min.to_vec2() * scale, |a, p| {
                        a.max(p.min(points[0]).min(points[1]).min(points[2]))
                    });
                let maximum = points
                    .iter()
                    .fold(primitive.clip_rect.max.to_vec2() * scale, |a, p| {
                        a.min(p.max(points[0]).max(points[1]).max(points[2]))
                    });
                for y in (minimum.y.floor().max(0.0) as u32)
                    ..(maximum.y.ceil().min(h as f32).max(0.0) as u32)
                {
                    for x in (minimum.x.floor().max(0.0) as u32)
                        ..(maximum.x.ceil().min(w as f32).max(0.0) as u32)
                    {
                        let p = vec2(x as f32 + 0.5, y as f32 + 0.5);
                        let weights = [
                            cross(points[1] - p, points[2] - p) / area,
                            cross(points[2] - p, points[0] - p) / area,
                            cross(points[0] - p, points[1] - p) / area,
                        ];
                        if weights
                            .iter()
                            .zip(include)
                            .any(|(&v, inclusive)| v < 0. || (v == 0. && !inclusive))
                        {
                            continue;
                        }
                        let uv = (0..3).fold(egui::Vec2::ZERO, |sum, i| {
                            sum + v[i].uv.to_vec2() * weights[i]
                        });
                        let tx = (uv.x * texture.size[0] as f32)
                            .floor()
                            .clamp(0.0, (texture.size[0] - 1) as f32)
                            as usize;
                        let ty = (uv.y * texture.size[1] as f32)
                            .floor()
                            .clamp(0.0, (texture.size[1] - 1) as f32)
                            as usize;
                        let sampled = texture.pixels[ty * texture.size[0] + tx].to_array();
                        let mut src = [0.0; 4];
                        for c in 0..4 {
                            src[c] = (0..3)
                                .map(|i| v[i].color.to_array()[c] as f32 * weights[i])
                                .sum::<f32>()
                                * sampled[c] as f32
                                / 255.0;
                        }
                        let dst = canvas.get_pixel_mut(x, y);
                        for c in 0..3 {
                            dst[c] = (src[c] + dst[c] as f32 * (1.0 - src[3] / 255.0))
                                .clamp(0.0, 255.0) as u8;
                        }
                    }
                }
            }
        }
        canvas.save(path).unwrap();
    }
}
trait TriangleVertices {
    fn map_vertices(&self, vertices: &[egui::epaint::Vertex]) -> [egui::epaint::Vertex; 3];
}
impl TriangleVertices for [u32] {
    fn map_vertices(&self, vertices: &[egui::epaint::Vertex]) -> [egui::epaint::Vertex; 3] {
        [
            vertices[self[0] as usize],
            vertices[self[1] as usize],
            vertices[self[2] as usize],
        ]
    }
}

const PREVIEW_AGREEMENT: &str = "# Service Agreement\n\nThis agreement is made between Northwind Ltd and the Client.\n\n## 1. Services\n\nNorthwind delivers the monthly report by the fifth working day.\n\n## 2. Payment\n\nPayment is due within thirty days of the invoice date.\n\nLate payments carry a fee of 2% per month.\n\n## 3. Term\n\nThis agreement lasts for twelve months and renews automatically.\n\n## 4. Disputes\n\nDisputes are settled by the courts of Ankara.";

/// Capture the unmodified application UI with fictional, public sample documents.
/// Run on Windows for the Store listing; no window decorations or marketing overlays.
#[test]
#[ignore = "Manual Store artwork; requires explicit output, sample and isolated data folders"]
fn store_listing_preview() {
    let root = PathBuf::from(std::env::var_os("MYPDF_PREVIEW_DIR").expect("Set MYPDF_PREVIEW_DIR"));
    let samples =
        PathBuf::from(std::env::var_os("MYPDF_SAMPLE_DIR").expect("Set MYPDF_SAMPLE_DIR"));
    assert!(
        std::env::var_os("MYPDF_DATA_DIR").is_some(),
        "Use an isolated MYPDF_DATA_DIR"
    );
    std::fs::create_dir_all(&root).unwrap();
    for (scene, active) in [
        ("01-read", 0),
        ("02-stamps", 0),
        ("03-forms", 1),
        ("04-page-layout", 0),
    ] {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(2.0);
        ctx.set_theme(egui::Theme::Light);
        let mut app = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            [
                "Quarterly Report.pdf",
                "Supplier Registration.pdf",
                "Service Agreement v1.pdf",
            ]
            .map(|name| samples.join(name))
            .to_vec(),
        );
        ctx.set_theme(egui::Theme::Light);
        app.home.visible = false;
        app.active = active;
        for tab in &mut app.tabs {
            tab.zoom = Zoom::Page;
        }
        app.editor.mode = match scene {
            "02-stamps" => editing::Mode::Annotate,
            "03-forms" => editing::Mode::Forms,
            _ => editing::Mode::Read,
        };
        app.editor.library_open = scene == "02-stamps";
        app.editor.library_tab = "Stamps".into();
        let mut preview = Preview::default();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        loop {
            preview.capture(&mut app, &ctx);
            if app.tabs[active].index_done
                && app.tabs[active].rasters.keys().any(|key| !key.thumbnail)
                && app.tabs[active].pending.is_empty()
            {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "Scene {scene} did not load"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        if scene == "04-page-layout" {
            app.editor.mode = editing::Mode::Pages;
            app.preview_nup();
        }
        for _ in 0..16 {
            preview.capture(&mut app, &ctx);
        }
        while app.nup_preview_pending() || !app.tabs[active].pending.is_empty() {
            assert!(
                std::time::Instant::now() < deadline,
                "Scene {scene} did not settle"
            );
            preview.capture(&mut app, &ctx);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let output = preview.capture(&mut app, &ctx);
        preview.save(&ctx, output, &root.join(format!("{scene}.png")));
    }
}

const SCENES: &[&str] = &[
    "TabGroups",
    "DocumentChooser",
    "WorkflowSettings",
    "Appearance",
    "ReusableStyles",
    "ReusableTextStyle",
    "ReusableDrawingStyle",
    "ReusableColorPicker",
    "ReusableColorPickerMore",
    "Templates",
    "Batch",
    "ScriptRun",
    "ScriptLibrary",
    "FunctionBrowser",
    "Automations",
    "SharingCopy",
    "Home",
    "HomeEmpty",
    "Viewer",
    "DocumentSearch",
    "Arrows",
    "Symbols",
    "Stamps",
    "AnnotationMore",
    "Pages",
    "Crop",
    "Edit",
    "EditBlank",
    "InlineText",
    "BlockText",
    "Images",
    "Convert",
    "Draw",
    "Inspector",
    "SheetLayout",
    "SignatureImage",
    "TransparentImage",
    "ImageEffects",
    "CropImage",
    "ReviewComments",
    "ShareMenu",
    "SignFields",
    "BookmarkEditor",
    "Workspace",
    "Objects",
    "ToolSearch",
    "History",
    "RepeatArtwork",
    "ContextDrawing",
    "ContextImage",
    "ContextText",
    "ContextBlank",
    "RegionCopy",
    "AddText",
    "Prompt",
    "Confirmation",
    "Group",
    "Lasso",
    "DigitalIds",
    "ManageEmpty",
    "ManageInk",
    "ManageDigital",
    "ManageSetup",
    "MySignatures",
    "MySignaturesEditor",
    "MySignaturesPlacement",
    "NewDigitalId",
    "SignDocument",
    "QuickPrompt",
    "QuickSign",
    "SignaturePlacement",
    "HeaderFooter",
    "Trusted",
    "Redact",
    "Flatten",
    "FormEmpty",
    "FormDesign",
    "FormOrder",
    "FormLayout",
    "FormDrag",
    "Outline",
    "PasswordPrompt",
    "Protect",
    "ReduceSize",
    "LinkConfirm",
    "Watermark",
    "RecognizeText",
    "MyDetails",
    "FillDetails",
    "Zen",
    "CompareChoose",
    "Compare",
    "Signatures",
    "WindowsMenus",
    "Table",
    "DetectedTable",
];

#[test]
#[ignore = "Manual visual QA; writes only to the explicitly selected preview directory"]
fn native_visual_preview() {
    let root = PathBuf::from(std::env::var_os("MYPDF_PREVIEW_DIR").expect("Set MYPDF_PREVIEW_DIR"));
    std::fs::create_dir_all(&root).unwrap();
    let theme = if std::env::var("MYPDF_PREVIEW_THEME").as_deref() == Ok("dark") {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    };
    for &collection in SCENES {
        if let Ok(only) = std::env::var("MYPDF_PREVIEW_ONLY")
            && !only.split(',').any(|v| v.eq_ignore_ascii_case(collection))
        {
            continue;
        }
        let validate_only = std::env::var_os("MYPDF_PREVIEW_VALIDATE_ONLY").is_some();
        capture_scene(
            collection,
            theme,
            (!validate_only).then_some(root.as_path()),
        );
        if let Some(baselines) = std::env::var_os("MYPDF_PREVIEW_BASELINE") {
            assert!(!validate_only, "Baseline comparison needs rendered PNGs");
            compare_baseline(&root, std::path::Path::new(&baselines), collection);
        }
    }
}

/// Optional reviewed baselines. The harness never replaces these itself: a UI
/// change must be visually reviewed before its new captures become baselines.
fn compare_baseline(output: &std::path::Path, baselines: &std::path::Path, scene: &str) {
    let filename = format!("{}.png", scene.to_lowercase());
    let actual = image::open(output.join(&filename)).unwrap().into_rgba8();
    let expected = image::open(baselines.join(&filename))
        .unwrap_or_else(|e| panic!("{scene}: reviewed baseline missing or unreadable: {e}"))
        .into_rgba8();
    assert_eq!(
        actual.dimensions(),
        expected.dimensions(),
        "{scene}: baseline dimensions changed"
    );
    // Ignore small rasterization differences, but not shifted controls, covered
    // pages, missing text, or an unrelated modal hiding the intended screen.
    let changed = actual
        .pixels()
        .zip(expected.pixels())
        .filter(|(a, b)| a.0.iter().zip(b.0.iter()).any(|(a, b)| a.abs_diff(*b) > 16))
        .count();
    let fraction = changed as f64 / (actual.width() as f64 * actual.height() as f64);
    eprintln!(
        "{scene}: {:.4}% pixels differ from reviewed baseline",
        fraction * 100.
    );
    assert!(
        fraction <= 0.005,
        "{scene}: {:.2}% of pixels differ from the reviewed baseline (limit 0.5%); inspect {} before accepting a new baseline",
        fraction * 100.,
        output.join(filename).display()
    );
}

/// Each scene owns its document, Viewer, input context and texture cache. Test
/// constructors already use isolated temporary profile/library directories.
/// A scene must work alone as well as in the full gallery; never rely on the
/// preceding scene to dismiss a modal or create document content.
fn capture_scene(collection: &str, theme: egui::Theme, root: Option<&std::path::Path>) {
    let fixture = tempfile::tempdir().unwrap();
    let pdf = fixture.path().join("Document.pdf");
    let source =
        mypdf_milestone0::document::fixture(&mypdf_milestone0::document::default_font().unwrap())
            .unwrap();
    let source = if matches!(collection, "AddText" | "EditBlank") {
        mypdf_milestone0::convert::blank(595., 842.).unwrap()
    } else if matches!(collection, "Table" | "DetectedTable") {
        let source = mypdf_milestone0::content::add_text(
            &mypdf_milestone0::convert::blank(595., 842.).unwrap(),
            1,
            "Quarterly review",
            [50., 55., 540., 90.],
            22.,
            [0.1, 0.15, 0.2],
        )
        .unwrap();
        let mut table = mypdf_milestone0::tables::Table::new(4, 3, [50., 130., 545., 350.]);
        table.apply_template(1);
        table.cells = vec![
            "Item",
            "Owner",
            "Status",
            "Annual review",
            "Deniz",
            "In progress",
            "Supplier audit",
            "Orhan",
            "Approved",
            "Follow-up",
            "Selin",
            "",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let bytes = mypdf_milestone0::tables::write(&source, 1, &table).unwrap();
        if collection == "DetectedTable" {
            let mut doc = lopdf::Document::load_mem(&bytes).unwrap();
            let id = doc.get_pages()[&1];
            let mut ops = doc.get_and_decode_page_content(id).unwrap();
            for op in &mut ops.operations {
                if op.operator == "BDC"
                    && let Some(d) = op.operands.get_mut(1).and_then(|o| o.as_dict_mut().ok())
                {
                    d.remove(b"MyPDFTable");
                }
            }
            let stream = doc.add_object(lopdf::Stream::new(
                lopdf::Dictionary::new(),
                ops.encode().unwrap(),
            ));
            doc.get_dictionary_mut(id).unwrap().set("Contents", stream);
            mypdf_milestone0::content::serialize(&mut doc).unwrap()
        } else {
            bytes
        }
    } else if collection == "ReduceSize" {
        shrink::tests::sample_pdf()
    } else if collection == "SignFields" {
        use mypdf_milestone0::form_design::{self, FieldType, Properties};
        let mut pdf = source;
        for (name, y) in [("Reviewer", 570.), ("Approval", 660.)] {
            (pdf, _) = form_design::add(
                &pdf,
                0,
                [72., y, 270., y + 54.],
                FieldType::Signature,
                &Properties::new(FieldType::Signature, name),
            )
            .unwrap();
        }
        pdf
    } else if collection == "DocumentSearch" {
        mypdf_milestone0::convert::text_to_pdf(PREVIEW_AGREEMENT, true).unwrap()
    } else if collection == "RepeatArtwork" {
        let source = mypdf_milestone0::convert::text_to_pdf(PREVIEW_AGREEMENT, true).unwrap();
        let mut doc = lopdf::Document::load_mem(&source).unwrap();
        let page_id = *doc.get_pages().values().next().unwrap();
        let original = doc.get_dictionary(page_id).unwrap().clone();
        let parent = original.get(b"Parent").unwrap().as_reference().unwrap();
        let mut kids = Vec::new();
        for page in 0..52 {
            let mut dictionary = original.clone();
            if page % 3 == 1 {
                dictionary.set("MediaBox", vec![0.into(), 0.into(), 842.into(), 595.into()]);
            }
            kids.push(lopdf::Object::Reference(doc.add_object(dictionary)));
        }
        let pages = doc.get_dictionary_mut(parent).unwrap();
        pages.set("Kids", kids);
        pages.set("Count", 52);
        let mut bytes = Vec::new();
        doc.save_to(&mut bytes).unwrap();
        bytes
    } else {
        source
    };
    std::fs::write(&pdf, source).unwrap();
    let ctx = egui::Context::default();
    ctx.set_pixels_per_point(2.0);
    let mut app = Viewer::new(
        &eframe::CreationContext::_new_kittest(ctx.clone()),
        vec![pdf.clone()],
    );
    ctx.set_theme(theme);
    if std::env::var("MYPDF_PREVIEW_DENSITY").as_deref() == Ok("comfortable") {
        ui::set_density(&ctx, theme::Density::Comfortable).unwrap();
    }
    if let Ok(style) = std::env::var("MYPDF_PREVIEW_STYLE") {
        ui::set_visual_style(&ctx, theme::Style::from_key(&style)).unwrap();
    }
    if let Ok(style) = std::env::var("MYPDF_PREVIEW_ICONS") {
        ui::set_icon_style(&ctx, theme::IconStyle::from_key(&style)).unwrap();
    }
    if collection == "WindowsMenus" {
        theme::set_menu_bar(true).unwrap();
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("preview_portable_menu"), true));
    }
    app.editor.mode = editing::Mode::Annotate;
    app.tabs[0].zoom = Zoom::Page;
    let mut preview = Preview::default();
    if collection == "Home" {
        // Show the entire first row of Recents, including the resume label
        // below the two-line filename and the Windows menu bar above Home.
        preview.size = Some(vec2(1200., 960.));
    }
    if let Ok(size) = std::env::var("MYPDF_PREVIEW_SIZE") {
        let (w, h) = size.split_once('x').expect("Use WIDTHxHEIGHT");
        preview.size = Some(vec2(w.parse().unwrap(), h.parse().unwrap()));
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    while !app.tabs[0].index_done || !app.tabs[0].rasters.keys().any(|key| !key.thumbnail) {
        assert!(std::time::Instant::now() < deadline);
        preview.capture(&mut app, &ctx);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    app.home.visible = matches!(collection, "Home" | "HomeEmpty");
    if collection == "Home" {
        for (i, name) in [
            "Getting started",
            "Project notes",
            "Research paper",
            "Design review",
            "Meeting minutes",
            "Reading list — reference notes and follow-up reading",
        ]
        .iter()
        .enumerate()
        {
            let path = fixture.path().join(format!("{name}.pdf"));
            let mut text = format!(
                "# {name}\n\nAshina workspace\n\nA place for your documents and ideas.\n\n## Notes\n\nOpen a PDF to read, annotate, edit, or sign.\n\nKeep your important files in Favorites."
            );
            if i == 5 {
                for note in 1..=40 {
                    text.push_str(&format!("\n\nReading note {note}. Review the references and record the next steps for this document."));
                }
            }
            let bytes = mypdf_milestone0::convert::text_to_pdf(&text, true).unwrap();
            if i == 5 {
                assert!(lopdf::Document::load_mem(&bytes).unwrap().get_pages().len() >= 2);
            }
            std::fs::write(&path, bytes).unwrap();
            app.home.remember(&path);
            if i == 5 {
                let canonical = path.canonicalize().unwrap();
                app.home
                    .save_reading(&[(
                        canonical.clone(),
                        mypdf_milestone0::home::ReadingState {
                            page: 1,
                            ..Default::default()
                        },
                    )])
                    .unwrap();
                assert_eq!(app.home.reading(&canonical).unwrap().page, 1);
            }
            if i == 0 || i == 2 {
                app.home.preview_favorite(&path);
            }
        }
    }
    if collection == "HomeEmpty" {
        app.home.preview_clear();
    }
    app.editor.mode = if matches!(collection, "Pages" | "Crop") {
        editing::Mode::Pages
    } else {
        editing::Mode::Annotate
    };
    if matches!(
        collection,
        "Edit" | "EditBlank" | "Images" | "InlineText" | "BlockText" | "Table" | "DetectedTable"
    ) {
        app.editor.mode = editing::Mode::Edit;
        app.content.image_mode = collection == "Images";
    }
    if matches!(collection, "Table" | "DetectedTable") {
        super::table_tools::preview(&mut app, &ctx, collection == "DetectedTable");
    }
    if collection == "Viewer" {
        app.editor.mode = editing::Mode::Read;
    }
    if collection == "SignFields" {
        app.editor.mode = editing::Mode::Sign;
        while app.tabs[0].empty_signature_fields().count() < 2 {
            assert!(std::time::Instant::now() < deadline);
            preview.capture(&mut app, &ctx);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        preview.settle(&mut app, &ctx);
    }
    if matches!(collection, "ReviewComments" | "ShareMenu") {
        use mypdf_milestone0::annotations::{Annotation, Kind};
        let note = |author: &str, text: &str, y: f32| {
            let mut a = Annotation::new(
                0,
                [505., y, 529., y + 24.],
                Kind::Note { text: text.into() },
                Default::default(),
            );
            a.object.review.author = author.into();
            a.object.review.created = 1794655800;
            a
        };
        let mut approval = note(
            "Deniz Kaya",
            "Can we confirm the invoice total before signing?",
            150.,
        );
        approval
            .object
            .review
            .replies
            .push(mypdf_milestone0::review::Reply {
                author: "Alex Chen".into(),
                created: 1794656520,
                text: "I’ll check it against the approved quote.".into(),
            });
        let mut translation = note("Alex Chen", "The translation is approved.", 200.);
        translation.object.review.resolved = true;
        app.review.selected = Some(approval.id.clone());
        app.tabs[0]
            .session
            .as_mut()
            .unwrap()
            .commit(vec![approval, translation])
            .unwrap();
    }
    if collection == "DocumentSearch" {
        app.editor.mode = editing::Mode::Read;
        app.editor.annotation_sidebar = false;
        app.sidebar = true;
        app.search = true;
        app.outline = false;
        app.inspector = false;
        app.tabs[0].query = "agreement".into();
        app.tabs[0].search_dirty = true;
        app.tabs[0].search_at = None;
        app.tabs[0].search(&ctx);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while app.tabs[0].search_dirty || app.tabs[0].searching {
            assert!(
                std::time::Instant::now() < deadline,
                "DocumentSearch indexing timed out"
            );
            preview.capture(&mut app, &ctx);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(
            !app.tabs[0].hits.is_empty(),
            "DocumentSearch needs real search hits"
        );
    }
    if collection == "Convert" {
        app.editor.mode = editing::Mode::Convert;
    }
    if matches!(collection, "Draw" | "Inspector" | "Prompt") {
        app.editor.mode = editing::Mode::Draw;
    }
    if collection == "Inspector" {
        let a = mypdf_milestone0::annotations::Annotation::new(
            0,
            [250., 340., 430., 480.],
            mypdf_milestone0::annotations::Kind::Ellipse,
            mypdf_milestone0::annotations::Style {
                fill: Some([0.11, 0.43, 0.35]),
                opacity: 0.5,
                ..Default::default()
            },
        );
        app.tabs[0].selected_annotation = Some(a.id.clone());
        app.tabs[0]
            .session
            .as_mut()
            .unwrap()
            .commit(vec![a])
            .unwrap();
    }
    if matches!(
        collection,
        "ImageEffects" | "CropImage" | "Objects" | "ToolSearch" | "History" | "RepeatArtwork"
    ) {
        use mypdf_milestone0::annotations::{Annotation, Kind, StrokeStyle, Style};
        let image = image::RgbaImage::from_fn(320, 200, |x, y| {
            let inside = (x as f32 - 160.).powi(2) + (y as f32 - 100.).powi(2) < 70.0_f32.powi(2);
            if inside {
                image::Rgba([35, 130, 190, 255])
            } else {
                image::Rgba([0, 0, 0, 0])
            }
        });
        let mut png = std::io::Cursor::new(Vec::new());
        image.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let mark = Annotation::new(
            0,
            [150., 330., 470., 530.],
            Kind::Image {
                png: Arc::new(png.into_inner()),
            },
            Style {
                image_blur: 3.,
                image_border: true,
                width: 3.,
                stroke: StrokeStyle::Dashed,
                opacity: 0.85,
                ..Default::default()
            },
        );
        app.editor.mode = editing::Mode::Draw;
        app.tabs[0].selected_annotation = Some(mark.id.clone());
        app.tabs[0]
            .session
            .as_mut()
            .unwrap()
            .commit(vec![mark])
            .unwrap();
    }
    if matches!(collection, "Group" | "Lasso") {
        use mypdf_milestone0::annotations::{Annotation, Kind, Style};
        app.editor.mode = editing::Mode::Draw;
        let style = |rgb: [f32; 3]| Style {
            color: rgb,
            width: 3.,
            ..Default::default()
        };
        let marks = vec![
            Annotation::new(
                0,
                [90., 590., 230., 690.],
                Kind::Rectangle,
                style([0.16, 0.41, 0.96]),
            ),
            Annotation::new(
                0,
                [260., 580., 360., 690.],
                Kind::Ellipse,
                style([0.9, 0.29, 0.29]),
            ),
            Annotation::new(
                0,
                [380., 600., 520., 680.],
                Kind::Line {
                    start: [0., 1.],
                    end: [1., 0.],
                    arrow: true,
                },
                style([0.95, 0.68, 0.15]),
            ),
        ];
        let ids = marks.iter().map(|a| a.id.clone()).collect::<Vec<_>>();
        app.tabs[0].session.as_mut().unwrap().commit(marks).unwrap();
        if collection == "Group" {
            selection::set(&mut app.tabs[0], &mut app.editor, ids);
        } else {
            selection::set(&mut app.tabs[0], &mut app.editor, vec![]);
            app.editor.select_tool(editing::Tool::Lasso);
        }
    }
    if collection.starts_with("Context") {
        use mypdf_milestone0::annotations::{Annotation, Kind};
        app.editor.mode = if collection == "ContextImage" {
            editing::Mode::Edit
        } else {
            editing::Mode::Annotate
        };
        app.content = content::ContentState::new();
        let kind = if collection == "ContextImage" {
            Kind::Image {
                png: Arc::new(clipboard::png(2, 2, &[20, 110, 180, 255].repeat(4)).unwrap()),
            }
        } else {
            Kind::Rectangle
        };
        app.tabs[0]
            .session
            .as_mut()
            .unwrap()
            .commit(vec![Annotation::new(
                0,
                [150., 330., 400., 460.],
                kind,
                Default::default(),
            )])
            .unwrap();
        if collection == "ContextText" {
            app.content.text_preview(app.tabs[0].id);
        }
    }
    app.digital.open = false;
    if collection == "DigitalIds" {
        app.digital.preview_identities(digital::Panel::Identities);
    }
    if collection == "Trusted" {
        app.digital.preview_trusted();
    }
    if collection == "NewDigitalId" {
        app.digital.preview_new_id();
    }
    if collection == "Appearance" {
        app.digital.open = true;
        app.digital.panel = digital::Panel::Interface;
    }
    if collection.starts_with("Reusable") {
        app.digital.open = true;
        app.digital.panel = digital::Panel::Styles;
        if collection != "ReusableStyles" {
            styles::preview_edit(&ctx, collection == "ReusableTextStyle");
        }
    }
    if collection.starts_with("Manage") || collection.starts_with("MySignatures") {
        app.editor.mode = editing::Mode::Sign;
        app.sidebar = false;
        app.inspector = false;
    }
    if matches!(collection, "ManageEmpty" | "ManageDigital" | "ManageSetup") {
        app.digital.preview_manager(collection);
        preview.settle(&mut app, &ctx);
    }
    if collection.starts_with("MySignatures") || collection == "ManageInk" {
        use mypdf_milestone0::annotations::{Kind, Style};
        let strokes = vec![
            (0..=60)
                .map(|i| {
                    let t = i as f32 / 60.;
                    [t, 0.55 - (t * 18.).sin() * 0.3 * (1. - t * 0.5)]
                })
                .collect(),
            vec![[0.15, 0.85], [0.95, 0.78]],
        ];
        let library = app.editor.library.as_mut().unwrap();
        let mut ids = vec![];
        for (name, kind, aspect) in [
            (
                "Check mark",
                Kind::Symbol(mypdf_milestone0::annotations::Symbol::Check),
                1.,
            ),
            (
                "Initials",
                Kind::Text {
                    text: "J.A.".into(),
                },
                2.,
            ),
            ("My signature", Kind::Ink { strokes }, 3.),
        ] {
            let asset = mypdf_milestone0::assets::Asset::new(
                name,
                kind,
                Style {
                    color: [0.08, 0.18, 0.55],
                    width: 2.4,
                    font_size: 24.,
                    ..Default::default()
                },
                aspect,
            );
            ids.push(asset.id.clone());
            library.put(asset).unwrap();
        }
        ids.reverse();
        app.digital.preview_signatures(&ids);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        preview.capture(&mut app, &ctx);
        while !app.digital.previews_ready() {
            assert!(std::time::Instant::now() < deadline);
            preview.capture(&mut app, &ctx);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        if collection == "MySignaturesPlacement" {
            app.editor.mode = editing::Mode::Sign;
            app.editor.tool = editing::Tool::SignArea;
            app.editor.pending_sign_rect = Some((app.tabs[0].id, 0, [80., 310., 380., 410.]));
            app.digital_events(&ctx);
            app.editor.tool = editing::Tool::Select;
            app.digital.panel = digital::Panel::Signatures;
            app.sidebar = false;
            preview.capture(&mut app, &ctx);
            while !app.digital.previews_ready() {
                assert!(std::time::Instant::now() < deadline);
                preview.capture(&mut app, &ctx);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        if collection != "MySignaturesPlacement" {
            app.digital.preview_manager(collection);
            preview.settle(&mut app, &ctx);
        }
    }
    if collection == "SignDocument" {
        app.digital.preview_identities(digital::Panel::Sign);
        app.digital.use_document(app.tabs.first());
    }
    if collection == "QuickPrompt" {
        app.digital.preview_quick_prompt();
    }
    if matches!(collection, "QuickSign" | "SignaturePlacement") {
        app.digital.preview_identities(digital::Panel::Sign);
        app.quick_sign();
        if collection == "SignaturePlacement" {
            app.sidebar = false;
            app.editor.select_tool(editing::Tool::Select);
            app.editor.pending_sign_rect = Some((app.tabs[0].id, 0, [222., 382., 462., 454.]));
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
            while !app.digital.previews_ready() {
                assert!(std::time::Instant::now() < deadline);
                preview.capture(&mut app, &ctx);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
    }
    if collection == "Redact" {
        app.start_redaction();
        app.preview_redaction();
    }
    if collection == "Flatten" {
        app.redaction.active = false;
        app.editor.mode = editing::Mode::Convert;
        app.request_flatten();
    }
    if collection == "HeaderFooter" {
        app.editor.mode = editing::Mode::Edit;
        app.preview_header_footer();
    }
    if collection == "FormEmpty" {
        app.redaction.active = false;
        app.editor.mode = editing::Mode::Forms;
        app.inspector = true;
    }
    if matches!(collection, "FormDesign" | "FormOrder" | "FormDrag") {
        app.preview_form();
    }
    if collection == "FormDrag" {
        app.forms.layout_dialog = None;
        app.editor.mode = editing::Mode::Forms;
    }
    if collection == "Outline" {
        app.forms.layout_dialog = None;
        app.editor.mode = editing::Mode::Read;
        app.preview_outline();
    }
    if collection == "PasswordPrompt" {
        app.outline = false;
        app.preview_password_prompt();
    }
    if collection == "Protect" {
        app.preview_protect();
    }
    if collection == "ReduceSize" {
        app.protect = None;
        app.request_shrink();
        while !app.shrink.as_ref().unwrap().ready() {
            assert!(std::time::Instant::now() < deadline);
            preview.capture(&mut app, &ctx);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    if collection == "Watermark" {
        ctx.enable_accesskit();
        app.link_confirm = None;
        app.editor.mode = editing::Mode::Edit;
        app.preview_watermark();
    }
    if collection == "RecognizeText" {
        app.watermark = None;
        app.ocr_confirm = true;
    }
    if collection == "MyDetails" {
        app.ocr_confirm = false;
        app.editor.mode = editing::Mode::Forms;
        app.details.editor = Some(mypdf_milestone0::form_profile::Profile {
            full_name: "Ayşe Yılmaz".into(),
            email: "ayse@example.com".into(),
            phone: "+90 555 123 45 67".into(),
            company: "Northwind Ltd".into(),
            city: "İstanbul".into(),
            country: "Türkiye".into(),
            ..Default::default()
        });
    }
    if collection == "FillDetails" {
        use mypdf_milestone0::form_profile::{Detail, Suggestion};
        app.details.editor = None;
        app.details.review = Some(
            [
                ("Adi_Soyadi", Detail::FullName, "Ayşe Yılmaz"),
                ("E_posta", Detail::Email, "ayse@example.com"),
                ("Telefon", Detail::Phone, "+90 555 123 45 67"),
                ("Sirket", Detail::Company, "Northwind Ltd"),
                ("Tarih", Detail::Today, "15.10.2026"),
            ]
            .into_iter()
            .enumerate()
            .map(|(i, (name, detail, value))| {
                (
                    Suggestion {
                        field: (i as u32 + 1, 0),
                        name: name.into(),
                        detail,
                        value: value.into(),
                    },
                    i != 3,
                )
            })
            .collect(),
        );
    }
    if collection == "Zen" {
        app.details.review = None;
        app.ocr_confirm = false;
        app.editor.mode = editing::Mode::Read;
        app.toggle_zen(&ctx);
    }
    if collection == "CompareChoose" {
        if app.zen.is_some() {
            app.toggle_zen(&ctx);
        }
        app.request_compare();
    }
    if collection == "Compare" {
        app.compare_chooser = None;
        let versions = [
            ("Agreement v1.pdf", PREVIEW_AGREEMENT.to_owned()),
            (
                "Agreement v2.pdf",
                PREVIEW_AGREEMENT
                    .replace("fifth", "third")
                    .replace("thirty days", "sixty days")
                    .replace("Late payments carry a fee of 2% per month.\n\n", "")
                    .replace(
                        "renews automatically.",
                        "renews automatically.\n\nEither party may end it with sixty days' notice.",
                    ),
            ),
        ]
        .map(|(name, text)| {
            let path = fixture.path().join(name);
            std::fs::write(
                &path,
                mypdf_milestone0::convert::text_to_pdf(&text, true).unwrap(),
            )
            .unwrap();
            app.open(path.clone(), &ctx);
            let path = std::fs::canonicalize(&path).unwrap();
            app.tabs.iter().find(|t| t.path == path).unwrap().id
        });
        app.start_compare(
            comparison::Pick::Tab(versions[0]),
            comparison::Pick::Tab(versions[1]),
            &ctx,
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let drawn = |app: &Viewer| {
            app.comparison.as_ref().is_some_and(|c| c.result.is_some())
                && versions.iter().all(|id| {
                    app.tabs
                        .iter()
                        .find(|t| t.id == *id)
                        .is_some_and(|t| t.rasters.keys().any(|k| !k.thumbnail))
                })
        };
        while !drawn(&app) {
            assert!(std::time::Instant::now() < deadline);
            preview.capture(&mut app, &ctx);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        if let Some(c) = &mut app.comparison {
            c.select(1);
        }
        for _ in 0..3 {
            preview.capture(&mut app, &ctx);
        }
    }
    if collection == "LinkConfirm" {
        app.shrink = None;
        app.link_confirm = Some("https://www.example.com/privacy-policy".into());
    }
    if collection == "FormLayout" {
        app.editor.mode = editing::Mode::Forms;
        app.forms.show_order = false;
        app.forms.selected = None;
        app.forms.layout_dialog = Some(mypdf_milestone0::form_layout::Layout::table());
    }
    if collection == "FormOrder" {
        app.editor.mode = editing::Mode::Forms;
        app.forms.selected = None;
        app.forms.show_order = true;
    }
    // The last scene swaps in a signed copy of the document.
    if collection == "Signatures" {
        app.comparison = None;
        app.tabs.truncate(1);
        app.active = 0;
        // Let go of any drag from an earlier scene without changing anything.
        app.preview_cancel_drag();
        app.link_confirm = None;
        app.ocr_confirm = false;
        preview.capture_with(
            &mut app,
            &ctx,
            vec![egui::Event::PointerButton {
                pos: pos2(5., 5.),
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        let signed = fixture.path().join("Signed contract.pdf");
        let bytes = std::fs::read(&pdf).unwrap();
        std::fs::write(
            &signed,
            signatures::signed_fixture(&bytes, "Jane Appleseed"),
        )
        .unwrap();
        app.digital.open = false;
        app.close(0);
        app.open(signed, &ctx);
        app.editor.mode = editing::Mode::Read;
        app.tabs[0].zoom = Zoom::Page;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while app.tabs[0].signatures.views.is_none()
            || !app.tabs[0].rasters.keys().any(|key| !key.thumbnail)
        {
            assert!(std::time::Instant::now() < deadline);
            preview.capture(&mut app, &ctx);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        app.tabs[0].signatures.panel = true;
        app.tabs[0].signatures.selected = app.tabs[0]
            .signatures
            .views
            .as_ref()
            .and_then(|v| v.as_ref().ok())
            .and_then(|v| v.iter().find(|v| v.field.name == "Approval"))
            .map(|v| v.field.id);
    }
    if collection == "AddText" {
        app.editor.mode = editing::Mode::Edit;
        app.content.text_preview(app.tabs[0].id);
    }
    if collection == "Prompt" {
        app.editor.create_stamp_prompt();
    }
    if collection == "Confirmation" {
        app.editor.svg_preview_close();
        app.tabs[0].session.as_mut().unwrap().mark_unsaved();
        app.close_intent = Some(Some(app.tabs[0].id));
    }
    if collection == "SheetLayout" {
        app.preview_nup();
    }
    if collection == "SignatureImage" {
        app.preview_signature_image();
    }
    app.organizer.crop = collection == "Crop";
    app.editor.library_open = matches!(collection, "Arrows" | "Symbols" | "Stamps");
    app.editor.library_tab = collection.into();
    for _ in 0..16 {
        preview.capture(&mut app, &ctx);
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    while !app.tabs[0].pending.is_empty()
        || app.content.loading
        || app.nup_preview_pending()
        || app.watermark_preview_pending()
        || (app.home.visible && app.home.preview_pending())
    {
        assert!(std::time::Instant::now() < deadline);
        preview.capture(&mut app, &ctx);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    if collection == "FormDrag" {
        // Halfway through dragging the dropdown down and to the right.
        app.preview_form_select("Country");
        preview.capture(&mut app, &ctx);
        let page = ctx
            .read_response(egui::Id::new((app.tabs[0].id, 0_usize, "form_page")))
            .unwrap()
            .rect;
        let scale = app.tabs[0].scale;
        let from = page.min + vec2(160., 551.) * scale;
        let to = from + vec2(110., 70.) * scale;
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        preview.capture_with(&mut app, &ctx, vec![egui::Event::PointerMoved(from)]);
        preview.capture_with(&mut app, &ctx, vec![button(from, true)]);
        for i in 1..=8 {
            preview.capture_with(
                &mut app,
                &ctx,
                vec![egui::Event::PointerMoved(
                    from + (to - from) * i as f32 / 8.,
                )],
            );
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while !app.ghost_ready() {
            assert!(std::time::Instant::now() < deadline);
            preview.capture(&mut app, &ctx);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    if collection == "FormDesign" {
        app.preview_form_select("Country");
        for _ in 0..3 {
            preview.capture(&mut app, &ctx);
        }
    }
    if collection == "InlineText" {
        app.content.existing_preview(app.tabs[0].id);
        for _ in 0..3 {
            preview.capture(&mut app, &ctx);
        }
    }
    if collection == "BlockText" {
        app.content.block_preview(app.tabs[0].id);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        for _ in 0..3 {
            preview.capture(&mut app, &ctx);
        }
        while !app.content.erased_ready() {
            assert!(std::time::Instant::now() < deadline);
            preview.capture(&mut app, &ctx);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    if collection == "RegionCopy" {
        app.region_preview();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while !app.region_preview_ready() {
            assert!(std::time::Instant::now() < deadline);
            preview.capture(&mut app, &ctx);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    if collection == "TransparentImage" {
        app.background_preview();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !app.background_preview_ready() {
            assert!(std::time::Instant::now() < deadline);
            preview.capture(&mut app, &ctx);
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
    }
    // A lasso is drawn only while the mouse button is held, here on the gray canvas.
    let events = if collection == "Lasso" {
        let lasso = (0..=40)
            .map(|i| {
                let a = i as f32 / 40. * std::f32::consts::TAU * 0.92 + 2.6;
                [
                    300. + a.cos() * 230. + (a * 3.).sin() * 14.,
                    640. + a.sin() * 95.,
                ]
            })
            .collect();
        selection::preview_lasso(&mut app.editor, app.tabs[0].id, lasso);
        let p = pos2(240., 420.);
        vec![
            egui::Event::PointerMoved(p),
            egui::Event::PointerButton {
                pos: p,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    } else {
        vec![]
    };
    if let Some(action) = match collection {
        "WorkflowSettings" => Some("workflow_settings"),
        "Templates" => Some("templates"),
        "Batch" => Some("batch"),
        "ScriptLibrary" => Some("scripts"),
        "ScriptRun" => Some("run_script:1"),
        "FunctionBrowser" | "Automations" => Some("preview_editor"),
        "SharingCopy" => Some("sharing_copy"),
        _ => None,
    } {
        app.productivity_action(action, &ctx);
        if collection == "FunctionBrowser" {
            app.productivity.show_browser_for_preview();
        }
        for _ in 0..4 {
            preview.capture(&mut app, &ctx);
        }
        if matches!(
            collection,
            "SharingCopy"
                | "Batch"
                | "ScriptRun"
                | "Automations"
                | "ScriptLibrary"
                | "FunctionBrowser"
        ) {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while app.productivity.is_busy() {
                assert!(std::time::Instant::now() < deadline);
                preview.capture(&mut app, &ctx);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            for _ in 0..5 {
                preview.capture(&mut app, &ctx);
            }
        }
    }
    if let Some(action) = match collection {
        "CropImage" => Some("crop_object"),
        "Objects" => Some("objects"),
        "ToolSearch" => Some("tool_search"),
        "History" => Some("history"),
        "RepeatArtwork" => Some("repeat_objects"),
        "ReviewComments" => Some("review_comments"),
        "BookmarkEditor" => Some("edit_navigation"),
        "Workspace" => Some("workspace"),
        _ => None,
    } {
        app.workbench_action(action, &ctx);
        preview.settle(&mut app, &ctx);
    }
    if collection.starts_with("Context") {
        // The inspector changes the viewport after its async content arrives.
        // Production preserves reading position across that resize; screenshots
        // need a deliberate, repeatable initial page position instead of an
        // anchor inherited from however many loading frames happened to run.
        preview.settle(&mut app, &ctx);
        app.tabs[0].jump(0);
        preview.settle(&mut app, &ctx);
        let t = &app.tabs[0];
        let (view, offset, _) = t.document_view.unwrap();
        assert!(
            offset.y.abs() < 0.01,
            "{collection}: page 1 must start at the top"
        );
        let layout = t.document_layout.as_ref().unwrap();
        let point = if collection == "ContextText" {
            vec2(120., 190.)
        } else if collection == "ContextBlank" {
            vec2(450., 600.)
        } else if collection == "ContextImage" {
            // Target the interior of the image. Only the unfilled drawing
            // requires a click on the left edge.
            vec2(275., 395.)
        } else {
            vec2(150., 380.)
        };
        let p = view.min - offset + layout.rects[0].min.to_vec2() + point * layout.scale;
        for pressed in [true, false] {
            preview.capture_with(
                &mut app,
                &ctx,
                vec![
                    egui::Event::PointerMoved(p),
                    egui::Event::PointerButton {
                        pos: p,
                        button: egui::PointerButton::Secondary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        preview.settle(&mut app, &ctx);
    }
    if matches!(collection, "TabGroups" | "DocumentChooser") {
        ctx.enable_accesskit();
        app.tab_controls.groups.push(tabs::Group {
            id: 1,
            name: "Work".into(),
            active: None,
        });
        for name in [
            "Annual report 2026",
            "Audit checklist",
            "Project proposal",
            "Meeting notes",
            "Supplier agreement",
            "Budget review",
        ] {
            let path = fixture.path().join(format!("{name}.pdf"));
            std::fs::copy(&pdf, &path).unwrap();
            app.open(path, &ctx);
        }
        for tab in &mut app.tabs {
            tab.document_group = 1;
        }
        app.active = 0;
        app.home.visible = false;
        preview.settle(&mut app, &ctx);
        if collection == "DocumentChooser" {
            let snapshot = preview.capture(&mut app, &ctx);
            let nodes = snapshot.platform_output.accesskit_update.unwrap().nodes;
            let bounds = nodes
                .iter()
                .find(|(_, n)| n.label() == Some("Open documents (7)"))
                .unwrap()
                .1
                .bounds()
                .unwrap();
            let at = pos2(
                (bounds.x0 + bounds.x1) as f32 / 2.,
                (bounds.y0 + bounds.y1) as f32 / 2.,
            );
            for pressed in [true, false] {
                preview.capture_with(
                    &mut app,
                    &ctx,
                    vec![
                        egui::Event::PointerMoved(at),
                        egui::Event::PointerButton {
                            pos: at,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                );
            }
            preview.settle(&mut app, &ctx);
        }
    }
    if matches!(collection, "AnnotationMore" | "ShareMenu") {
        ctx.enable_accesskit();
        preview.settle(&mut app, &ctx);
        let output = preview.capture(&mut app, &ctx);
        let nodes = output.platform_output.accesskit_update.unwrap().nodes;
        let rect = nodes
            .iter()
            .find(|(_, node)| {
                if collection == "ShareMenu" {
                    node.label() == Some("Share")
                } else {
                    node.label() == Some("More") && node.has_popup().is_some()
                }
            })
            .expect("Toolbar menu trigger")
            .1
            .bounds()
            .unwrap();
        let at = pos2(
            ((rect.x0 + rect.x1) / 2.) as f32,
            ((rect.y0 + rect.y1) / 2.) as f32,
        );
        for pressed in [true, false] {
            preview.capture_with(
                &mut app,
                &ctx,
                vec![
                    egui::Event::PointerMoved(at),
                    egui::Event::PointerButton {
                        pos: at,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        preview.settle(&mut app, &ctx);
    }
    if collection.starts_with("ReusableColorPicker") {
        ctx.enable_accesskit();
        for label in if collection == "ReusableColorPickerMore" {
            vec!["Custom color", "More colors…"]
        } else {
            vec!["Custom color"]
        } {
            preview.settle(&mut app, &ctx);
            let output = preview.capture(&mut app, &ctx);
            let rect = output
                .platform_output
                .accesskit_update
                .unwrap()
                .nodes
                .into_iter()
                .find(|(_, n)| n.label() == Some(label))
                .unwrap()
                .1
                .bounds()
                .unwrap();
            let pos = pos2(
                ((rect.x0 + rect.x1) / 2.) as f32,
                ((rect.y0 + rect.y1) / 2.) as f32,
            );
            for pressed in [true, false] {
                preview.capture_with(
                    &mut app,
                    &ctx,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                );
            }
        }
        preview.settle(&mut app, &ctx);
    }
    if collection == "RepeatArtwork" {
        preview.settle(&mut app, &ctx);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while !app.tabs[0].pending.is_empty() {
            assert!(std::time::Instant::now() < deadline);
            preview.capture(&mut app, &ctx);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    if collection == "WindowsMenus" {
        for pressed in [true, false] {
            preview.capture_with(
                &mut app,
                &ctx,
                vec![
                    egui::Event::PointerMoved(pos2(24., 13.)),
                    egui::Event::PointerButton {
                        pos: pos2(24., 13.),
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        preview.settle(&mut app, &ctx);
    }
    let output = preview.capture_with(&mut app, &ctx, events);
    assert_scene(collection, &app, &output);
    if let Some(root) = root {
        preview.save(
            &ctx,
            output,
            &root.join(format!("{}.png", collection.to_lowercase())),
        );
        if collection == "Watermark" {
            use super::tests::{click_event, test_button_center};
            let out = preview.capture(&mut app, &ctx);
            let at = test_button_center(&out, "Behind the page");
            for pressed in [true, false] {
                preview.capture_with(&mut app, &ctx, click_event(at, pressed));
            }
            preview.settle(&mut app, &ctx);
            let behind = preview.capture(&mut app, &ctx);
            assert_eq!(test_button_center(&behind, "Behind the page"), at);
            preview.save(&ctx, behind, &root.join("watermark-behind.png"));
        }
    }
}

pub(super) fn rendered_text(output: &egui::FullOutput) -> Vec<String> {
    fn visit(shape: &egui::Shape, text: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(shape) => text.push(shape.galley.job.text.clone()),
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| visit(s, text)),
            _ => {}
        }
    }
    let mut text = vec![];
    output
        .shapes
        .iter()
        .for_each(|s| visit(&s.shape, &mut text));
    text
}

/// Validate what the screenshot claims to show, not just that a PNG was written.
fn assert_scene(scene: &str, app: &Viewer, output: &egui::FullOutput) {
    assert_eq!(
        app.home.visible,
        matches!(scene, "Home" | "HomeEmpty"),
        "{scene}: Home visibility"
    );
    let text = rendered_text(output);
    if matches!(scene, "ScriptRun" | "Batch" | "ScriptLibrary") {
        for label in [
            "Rhai source",
            "Check syntax",
            "Function Browser",
            "Custom script",
            "Debug…",
        ] {
            assert!(
                !text.iter().any(|s| s == label),
                "Unexpected {label} in {scene}"
            );
        }
    }
    if scene == "ScriptRun" {
        for label in ["Review copy", "Save copy…", "Edit script"] {
            assert!(
                text.iter().any(|s| s == label),
                "Missing {label} in {text:?}"
            );
        }
    }
    if scene == "ScriptLibrary" {
        for label in [
            "Script Library",
            "Review copy",
            "Searchable archive",
            "Run preview",
        ] {
            assert!(
                text.iter().any(|s| s == label),
                "Missing {label} in {text:?}"
            );
        }
    }
    if scene == "FunctionBrowser" {
        for label in ["Function Browser", "All categories", "Insert at cursor"] {
            assert!(
                text.iter().any(|s| s == label),
                "Missing {label} in {text:?}"
            );
        }
    }
    if scene == "Automations" {
        for label in ["Script Editor", "Custom script", "Watermark", "Run preview"] {
            assert!(
                text.iter().any(|s| s == label),
                "Missing {label} in {text:?}"
            );
        }
    }
    if scene == "ShareMenu" {
        assert!(text.iter().any(|s| s.contains("Review comments (2)")));
    }
    if scene == "SignaturePlacement" {
        assert!(app.digital.quick_review && !app.digital.busy);
        assert!(text.iter().any(|s| s == "Review your digital signature"));
    }
    if scene == "SignFields" {
        assert!(text.iter().any(|s| s.contains("2 empty signature fields")));
    }
    if scene == "AnnotationMore" {
        for label in [
            "More",
            "Underline",
            "Squiggly",
            "Strikeout",
            "Table",
            "Area Highlight",
        ] {
            assert!(
                text.iter().any(|value| value == label),
                "More menu must show {label}"
            );
        }
    }
    if scene == "Home" {
        assert!(
            text.iter().any(|value| value == "Resume · page 2"),
            "Home must show the saved reading position. Visible text: {text:?}"
        );
    }
    if scene == "DocumentSearch" {
        let tab = &app.tabs[app.active];
        assert!(app.search && app.sidebar && !tab.hits.is_empty());
        assert_eq!(tab.query, "agreement");
        fn has_highlight(shape: &egui::Shape, query: &str) -> bool {
            match shape {
                egui::Shape::Text(shape) => {
                    let job = &shape.galley.job;
                    job.text.starts_with("Page ")
                        && job.sections.iter().any(|section| {
                            section.format.underline.width > 0.
                                && job.text[section.byte_range.clone()].eq_ignore_ascii_case(query)
                        })
                }
                egui::Shape::Vec(shapes) => shapes.iter().any(|s| has_highlight(s, query)),
                _ => false,
            }
        }
        assert!(
            output
                .shapes
                .iter()
                .any(|s| has_highlight(&s.shape, &tab.query)),
            "DocumentSearch must show a highlighted matching word in a result row"
        );
    }
    if scene == "WindowsMenus" {
        for label in [
            "File",
            "Edit",
            "View",
            "Annotate",
            "Edit PDF",
            "Scan & OCR",
            "Sign",
            "Tools",
            "Window",
            "Help",
            "Save",
            "Save As…",
        ] {
            assert!(
                text.iter().any(|t| t == label),
                "Missing menu command {label}: {text:?}"
            );
        }
        assert!(!text.iter().any(|t| t == "Save a Copy…"));
    }

    for (owner, title) in [
        ("TransparentImage", "Remove background"),
        ("Prompt", "Edit stamp artwork"),
        ("SheetLayout", "Multiple pages per sheet"),
        ("SignatureImage", "Handwritten signature"),
        ("CropImage", "Crop image"),
        ("History", "Document history"),
        ("ToolSearch", "Find a tool"),
        ("RepeatArtwork", "Repeat on pages"),
    ] {
        assert_eq!(
            text.iter().any(|t| t == title),
            scene == owner,
            "{scene}: {title:?} belongs only to {owner}. Visible text: {text:?}"
        );
    }
    if matches!(scene, "FormDesign" | "FormOrder" | "FormDrag") {
        let fields = app
            .fresh_inspection()
            .expect("form scene inspected")
            .designed
            .as_ref()
            .expect("form fixture valid");
        assert!(
            fields.iter().any(|f| f.name == "Country"),
            "{scene}: its own field fixture is present"
        );
        assert_eq!(app.forms.show_order, scene == "FormOrder");
        if scene == "FormDrag" {
            assert!(
                app.ghost_ready(),
                "FormDrag must show the field being dragged"
            );
        }
    }
    if scene == "ContextDrawing" || scene == "ContextImage" {
        assert!(
            text.iter().any(|t| t == "Duplicate"),
            "{scene}: context menu must be open. Visible text: {text:?}"
        );
    }
    if scene == "EditBlank" {
        assert!(
            text.iter().any(|t| t == "No editable text on this page."),
            "blank Edit must offer its own empty state"
        );
        assert!(
            text.iter().any(|t| t == "Text"),
            "blank Edit must offer text insertion"
        );
    }
    if scene == "Viewer" {
        assert!(app.editor.mode == editing::Mode::Read);
        assert!(app.close_intent.is_none() && !app.digital.open && !app.ocr_confirm);
    }
    if scene.starts_with("Reusable") {
        assert!(app.digital.panel == digital::Panel::Styles && app.digital.open);
        if scene == "ReusableStyles" {
            for label in ["Review outline", "Document heading", "New style"] {
                assert!(
                    text.iter().any(|t| t == label),
                    "Missing {label} in {scene}"
                );
            }
        } else {
            assert!(text.iter().any(|t| t == "Save style"));
            assert!(text.iter().any(|t| t == "Cancel"));
            assert!(text.iter().any(|t| t
                == if scene == "ReusableTextStyle" {
                    "Font size"
                } else {
                    "Line width"
                }));
        }
        if scene == "ReusableColorPicker" {
            assert!(text.iter().any(|t| t == "More colors…"));
        }
        if scene == "ReusableColorPickerMore" {
            assert!(text.iter().any(|t| t == "Standard colors"));
            assert!(text.iter().any(|t| t == "Hex"));
        }
    }
}

#[test]
fn visual_scenes_are_independent_and_check_expected_content() {
    // Previously the first scene leaked its modal into every later capture;
    // FormOrder/FormDrag also silently depended on running FormDesign first.
    for scene in [
        "TransparentImage",
        "Viewer",
        "Home",
        "EditBlank",
        "FormOrder",
        "FormDrag",
        "ContextDrawing",
        "ContextImage",
        "Prompt",
    ] {
        capture_scene(scene, egui::Theme::Light, None);
    }
}

#[test]
#[ignore = "Manual OCR visual QA; explicit preview output and isolated data required"]
fn ocr_visual_preview() {
    let root = PathBuf::from(std::env::var_os("MYPDF_PREVIEW_DIR").expect("preview output"));
    assert!(std::env::var_os("MYPDF_DATA_DIR").is_some());
    std::fs::create_dir_all(&root).unwrap();
    let ctx = egui::Context::default();
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    let font = mypdf_milestone0::document::default_font().unwrap();
    app.open_memory(
        PathBuf::from("OCR example.pdf"),
        mypdf_milestone0::document::fixture(&font).unwrap(),
        &ctx,
    );
    app.home.visible = false;
    let mut preview = Preview::default();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while app.tabs[0].session.as_ref().is_none_or(|s| !s.editable) {
        preview.capture(&mut app, &ctx);
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    app.request_ocr();
    preview.settle(&mut app, &ctx);
    let output = preview.capture(&mut app, &ctx);
    let labels = rendered_text(&output).join("\n");
    assert!(
        labels.contains("Current page")
            && labels.contains("Page range")
            && labels.contains("Recognize selected pages"),
        "{labels}"
    );
    preview.save(&ctx, output, &root.join("ocr-pages.png"));
    app.ocr_confirm = false;
    app.ocr_draft = None;
    app.ocr_result = Some(super::recognize::Results::new(
        app.tabs[0].id,
        "OCR example.pdf".into(),
        mypdf_milestone0::ocr::Report {
            pages: 1,
            skipped: 0,
            lines: 3,
            text: vec![(
                1,
                "Invoice total: 1250.00 EUR\nTürkçe belge ve fatura\nDeutsche Rechnung".into(),
            )],
        },
    ));
    preview.settle(&mut app, &ctx);
    let output = preview.capture(&mut app, &ctx);
    let labels = rendered_text(&output).join("\n");
    assert!(
        labels.contains("Recognized text")
            && labels.contains("Copy page text")
            && labels.contains("Show page in PDF"),
        "{labels}"
    );
    preview.save(&ctx, output, &root.join("ocr-results.png"));
}

#[test]
#[ignore = "Manual document properties visual QA; isolated data and preview output required"]
fn properties_visual_preview() {
    let root = PathBuf::from(std::env::var_os("MYPDF_PREVIEW_DIR").expect("preview output"));
    assert!(std::env::var_os("MYPDF_DATA_DIR").is_some());
    std::fs::create_dir_all(&root).unwrap();
    let ctx = egui::Context::default();
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    let font = mypdf_milestone0::document::default_font().unwrap();
    let bytes = mypdf_milestone0::document::fixture(&font).unwrap();
    let metadata = mypdf_milestone0::properties::Metadata {
        fields: [
            "Project report",
            "Çağrı Öztürk",
            "Review copy",
            "report; review",
            "Ashina",
            "Ashina",
        ]
        .map(str::to_string),
    };
    let bytes = mypdf_milestone0::properties::update(&bytes, &metadata).unwrap();
    app.open_memory(PathBuf::from("Project report.pdf"), bytes, &ctx);
    app.home.visible = false;
    let mut preview = Preview::default();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while app.tabs[0].session.as_ref().is_none_or(|s| !s.editable) {
        preview.capture(&mut app, &ctx);
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    app.open_document_properties(&ctx);
    loop {
        let output = preview.capture(&mut app, &ctx);
        if rendered_text(&output).join("\n").contains("Producer") {
            break;
        }
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    preview.settle(&mut app, &ctx);
    let output = preview.capture(&mut app, &ctx);
    let labels = rendered_text(&output).join("\n");
    for text in [
        "Document Properties",
        "Description",
        "Title",
        "Author",
        "Subject",
        "Keywords",
        "Creator",
        "Producer",
        "PDF version",
        "Protection",
        "Apply",
    ] {
        assert!(labels.contains(text), "Missing {text}: {labels}");
    }
    preview.save(&ctx, output, &root.join("document-properties.png"));
    preview.size = Some(vec2(760., 640.));
    preview.settle(&mut app, &ctx);
    let output = preview.capture(&mut app, &ctx);
    assert!(rendered_text(&output).join("\n").contains("Apply"));
    preview.save(&ctx, output, &root.join("document-properties-small.png"));
}

#[test]
#[ignore = "Manual file insertion visual QA; isolated data and preview output required"]
fn file_insert_visual_preview() {
    let root = PathBuf::from(std::env::var_os("MYPDF_PREVIEW_DIR").expect("preview output"));
    assert!(std::env::var_os("MYPDF_DATA_DIR").is_some());
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("Project notes.rtf");
    std::fs::write(&path, br"{\rtf1 Project notes}").unwrap();
    let ctx = egui::Context::default();
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    let mut preview = Preview {
        size: Some(vec2(820., 650.)),
        ..Default::default()
    };
    preview.settle(&mut app, &ctx);
    app.prepare_file_insert(vec![path], None, &ctx);
    app.file_insert.draft.as_mut().unwrap().error =
        Some(mypdf_milestone0::import_files::CONVERTER_WARNING.into());
    preview.settle(&mut app, &ctx);
    let output = preview.capture(&mut app, &ctx);
    let labels = rendered_text(&output).join("\n");
    assert!(
        labels.contains("DOCX and RTF import requires Microsoft Word or LibreOffice."),
        "{labels}"
    );
    assert!(labels.contains("Cancel"));
    preview.save(
        &ctx,
        output,
        &root.join("insert-files-converter-warning.png"),
    );
}

#[test]
#[ignore = "Manual text layer visual QA; isolated data and preview output required"]
fn text_layer_visual_preview() {
    use mypdf_milestone0::{
        annotations::{self, Annotation, Kind, Style},
        text_layer,
        text_style::TextFormat,
    };
    let root = PathBuf::from(std::env::var_os("MYPDF_PREVIEW_DIR").unwrap());
    assert!(std::env::var_os("MYPDF_DATA_DIR").is_some());
    std::fs::create_dir_all(&root).unwrap();
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(80, 80, image::Rgb([120, 190, 245]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let image = Annotation::new(
        0,
        [60., 80., 535., 500.],
        Kind::Image {
            png: png.into_inner().into(),
        },
        Style::default(),
    );
    let pdf = annotations::export(
        &mypdf_milestone0::convert::blank(595., 842.).unwrap(),
        &[image],
    )
    .unwrap();
    let pdf = text_layer::add(
        &pdf,
        1,
        "Text above image",
        [90., 110., 400., 80.],
        28.,
        [0.05, 0.05, 0.05],
        &TextFormat::default(),
        &[],
    )
    .unwrap();
    let transformed = std::env::var_os("MYPDF_PREVIEW_TRANSFORM_TEXT").is_some();
    let pdf = if transformed {
        let mut marks = annotations::load(&lopdf::Document::load_mem(&pdf).unwrap());
        marks
            .iter_mut()
            .find(|a| a.object.text.is_some())
            .unwrap()
            .rotation = 27.8;
        annotations::export(&pdf, &marks).unwrap()
    } else {
        pdf
    };
    std::fs::write(root.join("layer-regression.pdf"), &pdf).unwrap();
    let ctx = egui::Context::default();
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    app.open_memory(PathBuf::from("Text above image.pdf"), pdf, &ctx);
    app.editor.mode = editing::Mode::Edit;
    let mut preview = Preview::default();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        let output = preview.capture(&mut app, &ctx);
        if rendered_text(&output)
            .iter()
            .any(|s| s == "Text above image")
        {
            break;
        }
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    preview.settle(&mut app, &ctx);
    if transformed {
        let id = egui::Id::new((app.tabs[0].id, 0_usize, "existing_text", 0_usize));
        let pos = ctx
            .read_response(id)
            .expect("document text is selectable")
            .rect
            .center();
        for pressed in [true, false] {
            preview.capture_with(
                &mut app,
                &ctx,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        for _ in 0..30 {
            preview.capture(&mut app, &ctx);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        preview.settle(&mut app, &ctx);
    }
    let output = preview.capture(&mut app, &ctx);
    preview.save(&ctx, output, &root.join("text-above-image.png"));
}

#[test]
#[ignore = "Renders the compact collection manager"]
fn collection_manager_preview() {
    let root = PathBuf::from(std::env::var_os("MYPDF_PREVIEW_DIR").expect("Set MYPDF_PREVIEW_DIR"));
    std::fs::create_dir_all(&root).unwrap();
    for (name, dark, size) in [
        ("collections-light", false, vec2(1000., 820.)),
        ("collections-dark", true, vec2(1000., 820.)),
        ("collections-compact", false, vec2(720., 540.)),
    ] {
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        ctx.set_theme(if dark {
            egui::ThemePreference::Dark
        } else {
            egui::ThemePreference::Light
        });
        app.editor.collections.open("Stamps");
        let mut preview = Preview {
            size: Some(size),
            ..Default::default()
        };
        preview.settle(&mut app, &ctx);
        for _ in 0..5 {
            preview.capture(&mut app, &ctx);
        }
        let output = preview.capture(&mut app, &ctx);
        preview.save(&ctx, output, &root.join(format!("{name}.png")));
    }
}

#[test]
#[ignore = "Renders voice comments and sharing-copy controls without opening audio devices"]
fn voice_and_sharing_preview() {
    let root = PathBuf::from(std::env::var_os("MYPDF_PREVIEW_DIR").expect("Set MYPDF_PREVIEW_DIR"));
    std::fs::create_dir_all(&root).unwrap();
    let ctx = egui::Context::default();
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    ctx.set_theme(egui::ThemePreference::Light);
    app.open_memory(
        PathBuf::from("Review.pdf"),
        mypdf_milestone0::convert::blank(595., 842.).unwrap(),
        &ctx,
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while app.tabs[0].session.is_none() {
        app.events(&ctx);
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let mut note = mypdf_milestone0::annotations::Annotation::new(
        0,
        [60., 70., 88., 98.],
        mypdf_milestone0::annotations::Kind::Note {
            text: "Inspection feedback".into(),
        },
        mypdf_milestone0::annotations::Style::default(),
    );
    note.voice = Some(mypdf_milestone0::voice::Clip::from_samples(&vec![0; 16000]).unwrap());
    app.tabs[0]
        .session
        .as_mut()
        .unwrap()
        .commit(vec![note.clone()])
        .unwrap();
    let id = app.tabs[0].id;
    app.open_note_reader(id, &note.id);
    app.home.visible = false;
    let mut preview = Preview {
        size: Some(vec2(1000., 760.)),
        ..Default::default()
    };
    preview.settle(&mut app, &ctx);
    let output = preview.capture(&mut app, &ctx);
    preview.save(&ctx, output, &root.join("voice-note.png"));
    app.request_sharing();
    preview.settle(&mut app, &ctx);
    let output = preview.capture(&mut app, &ctx);
    preview.save(&ctx, output, &root.join("prepare-sharing.png"));
    for (name, dark, size) in [
        ("sharing-dark", true, vec2(1000., 760.)),
        ("sharing-compact", false, vec2(720., 540.)),
    ] {
        ctx.set_theme(if dark {
            egui::ThemePreference::Dark
        } else {
            egui::ThemePreference::Light
        });
        preview.size = Some(size);
        for _ in 0..5 {
            preview.capture(&mut app, &ctx);
        }
        let output = preview.capture(&mut app, &ctx);
        preview.save(&ctx, output, &root.join(format!("{name}.png")));
    }
}

#[test]
#[ignore = "Renders the Note popover and a PDF review summary"]
fn review_tools_preview() {
    let root = PathBuf::from(std::env::var_os("MYPDF_PREVIEW_DIR").unwrap());
    std::fs::create_dir_all(&root).unwrap();
    assert!(std::env::var_os("MYPDF_DATA_DIR").is_some());
    let ctx = egui::Context::default();
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    ctx.set_theme(egui::ThemePreference::Light);
    app.open_memory(
        PathBuf::from("Review.pdf"),
        mypdf_milestone0::convert::text_to_pdf(
            "Design review\nPlease review the highlighted section.",
            false,
        )
        .unwrap(),
        &ctx,
    );
    let mut preview = Preview {
        size: Some(vec2(1100., 800.)),
        ..Default::default()
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    while app.tabs[0].session.is_none() {
        app.events(&ctx);
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    use mypdf_milestone0::annotations::{Annotation, Kind, Shape, Style};
    let mut note=Annotation::new(0,[75.,130.,99.,154.],Kind::Note{text:"Could we clarify this section before approval?\n\nPlease keep the original document wording for now.".into()},Style::default());
    note.object.review.author = "Orhan Gökçöl".into();
    note.object.review.created = 1794655800;
    note.object.review.replies = vec![
        mypdf_milestone0::review::Reply {
            author: "Ayşe Yılmaz".into(),
            created: 1794656520,
            text: "Checked; the correct value is 125. I have also reviewed the references.".into(),
        },
        mypdf_milestone0::review::Reply {
            author: "Orhan Gökçöl".into(),
            created: 1794656700,
            text: "Thanks, updated. Ready for the next review.".into(),
        },
    ];
    app.editor.comment_thread.author = "Orhan Gökçöl".into();
    let cloud = Annotation::new(
        0,
        [110., 110., 350., 220.],
        Kind::Shape {
            shape: Shape::Cloud,
        },
        Style::default(),
    );
    app.tabs[0]
        .session
        .as_mut()
        .unwrap()
        .commit(vec![note.clone(), cloud])
        .unwrap();
    app.home.visible = false;
    app.editor.mode = editing::Mode::Annotate;
    preview.settle(&mut app, &ctx);
    preview.capture_with(
        &mut app,
        &ctx,
        vec![egui::Event::PointerMoved(pos2(300., 300.))],
    );
    app.inspector = false;
    app.editor.note_requested = Some((app.tabs[0].id, note.id.clone()));
    for _ in 0..5 {
        preview.capture(&mut app, &ctx);
    }
    let output = preview.capture(&mut app, &ctx);
    preview.save(&ctx, output, &root.join("note-popover.png"));
    app.open_note_reader(app.tabs[0].id, &note.id);
    for (name, theme, size) in [
        (
            "note-thread-light",
            egui::ThemePreference::Light,
            vec2(1100., 800.),
        ),
        (
            "note-thread-dark",
            egui::ThemePreference::Dark,
            vec2(1100., 800.),
        ),
        (
            "note-thread-compact",
            egui::ThemePreference::Light,
            vec2(900., 620.),
        ),
    ] {
        ctx.set_theme(theme);
        preview.size = Some(size);
        for _ in 0..5 {
            preview.capture(&mut app, &ctx);
        }
        let output = preview.capture(&mut app, &ctx);
        preview.save(&ctx, output, &root.join(format!("{name}.png")));
    }
    let session = app.tabs[0].session.as_ref().unwrap();
    let bytes = mypdf_milestone0::review_tools::pdf_summary(
        &session.source,
        &session.annotations,
        |_, _| true,
    )
    .unwrap();
    let (size, pixels) = mypdf_milestone0::viewer::render_page(&bytes, 0, 1.4).unwrap();
    image::RgbaImage::from_raw(size[0] as u32, size[1] as u32, pixels)
        .unwrap()
        .save(root.join("review-summary.png"))
        .unwrap();
}

#[test]
fn floating_panels_move_resize_and_dock_independently() {
    use super::tests::{click_event, test_button_center};
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    ctx.set_theme(egui::Theme::Light);
    app.open_memory(
        PathBuf::from("Service Agreement.pdf"),
        mypdf_milestone0::convert::text_to_pdf(PREVIEW_AGREEMENT, true).unwrap(),
        &ctx,
    );
    let mut preview = Preview::default();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while app.tabs[0].session.is_none() || app.tabs[0].document_view.is_none() {
        assert!(std::time::Instant::now() < deadline);
        preview.capture(&mut app, &ctx);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    app.sidebar = true;
    app.inspector = true;
    app.editor.mode = editing::Mode::Draw;
    app.editor.tool = editing::Tool::Rectangle;
    app.action("fit_page", &ctx);
    preview.settle(&mut app, &ctx);
    let click = |preview: &mut Preview, app: &mut Viewer, label: &str| {
        let pos = test_button_center(&preview.capture(app, &ctx), label);
        for pressed in [true, false] {
            preview.capture_with(app, &ctx, click_event(pos, pressed));
        }
        preview.settle(app, &ctx);
    };
    let drag = |preview: &mut Preview, app: &mut Viewer, from: egui::Pos2, delta: egui::Vec2| {
        preview.capture_with(app, &ctx, click_event(from, true));
        preview.capture_with(app, &ctx, vec![egui::Event::PointerMoved(from + delta)]);
        preview.capture_with(app, &ctx, click_event(from + delta, false));
        preview.settle(app, &ctx);
    };
    let rect = |preview: &mut Preview, app: &mut Viewer, label: &str| {
        let at = test_button_center(&preview.capture(app, &ctx), label);
        let layer = ctx.layer_id_at(at).unwrap();
        assert_eq!(layer.order, egui::Order::Middle);
        egui::AreaState::load(&ctx, layer.id).unwrap().rect()
    };
    let snapshot = |preview: &mut Preview, app: &mut Viewer, name: &str| {
        if let Some(root) = std::env::var_os("ASHINA_PANEL_PREVIEW") {
            std::fs::create_dir_all(&root).unwrap();
            let output = preview.capture(app, &ctx);
            preview.save(
                &ctx,
                output,
                &PathBuf::from(root).join(format!("{name}.png")),
            );
        }
    };
    let visible = || panels::docked_visibility(&ctx, true, true);
    assert_eq!(visible(), (true, true));
    if std::env::var_os("ASHINA_PANEL_PREVIEW").is_some() {
        while !app.tabs[0].rasters.keys().any(|k| k.thumbnail)
            || !app.tabs[0].rasters.keys().any(|k| !k.thumbnail)
        {
            assert!(std::time::Instant::now() < deadline);
            preview.capture(&mut app, &ctx);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    snapshot(&mut preview, &mut app, "docked");
    click(&mut preview, &mut app, "Float left panel");
    assert_eq!(visible(), (false, true));
    click(&mut preview, &mut app, "Float right panel");
    assert_eq!(visible(), (false, false));
    snapshot(&mut preview, &mut app, "floating");
    let left = rect(&mut preview, &mut app, "Dock left panel");
    let right = rect(&mut preview, &mut app, "Dock right panel");
    let check_outline = |output: &egui::FullOutput, panel: Rect, expected: Color32| {
        assert!(
            output.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Rect(r) if r.rect == panel && r.stroke.color == expected
            )),
            "missing panel outline at {panel:?} in {expected:?}"
        );
    };
    let initial_tint = theme::panel_tint();
    for tint in theme::PanelTint::ALL {
        theme::set_panel_tint(tint).unwrap();
        let colors = tint.colors(false);
        let frame = preview.capture(&mut app, &ctx);
        check_outline(&frame, left, colors.border);
        check_outline(&frame, right, colors.active);
        if tint != initial_tint {
            snapshot(&mut preview, &mut app, tint.name());
        }
    }
    theme::set_panel_tint(initial_tint).unwrap();
    let grip = left.min + vec2(42., 18.);
    preview.capture_with(&mut app, &ctx, vec![egui::Event::PointerMoved(grip)]);
    preview.time += 0.45;
    let early = preview.capture(&mut app, &ctx);
    assert!(
        !rendered_text(&early)
            .iter()
            .any(|s| s.contains("Drag to move"))
    );
    preview.settle(&mut app, &ctx);
    let rested = preview.capture(&mut app, &ctx);
    assert!(rendered_text(&rested).iter().any(|s| s == "Drag to move"));
    check_outline(&rested, right, initial_tint.colors(false).active);
    // Temporarily smaller viewports must not overwrite preferred geometry.
    preview.size = Some(vec2(720., 480.));
    ctx.set_theme(egui::Theme::Dark);
    preview.settle(&mut app, &ctx);
    let window = Rect::from_min_size(pos2(0., 0.), preview.size.unwrap());
    for control in ["Dock left panel", "Dock right panel"] {
        let floating = rect(&mut preview, &mut app, control);
        assert!(window.contains_rect(floating), "{floating:?}");
    }
    snapshot(&mut preview, &mut app, "small-dark");
    preview.size = None;
    ctx.set_theme(egui::Theme::Light);
    preview.settle(&mut app, &ctx);
    assert_eq!(rect(&mut preview, &mut app, "Dock left panel"), left);
    assert_eq!(rect(&mut preview, &mut app, "Dock right panel"), right);
    let view = app.tabs[0].document_view.unwrap();
    let scale = app.tabs[0].scale;
    // The in-window menu on Windows leaves just the 16-point inset below
    // this panel. Test an unconstrained drag within that shared margin.
    let movement = vec2(220., 10.);
    drag(&mut preview, &mut app, left.min + vec2(42., 18.), movement);
    let moved = preview.capture(&mut app, &ctx);
    check_outline(
        &moved,
        left.translate(movement),
        initial_tint.colors(false).active,
    );
    check_outline(&moved, right, initial_tint.colors(false).border);
    assert_eq!(
        rect(&mut preview, &mut app, "Dock left panel"),
        left.translate(movement)
    );
    assert_eq!(rect(&mut preview, &mut app, "Dock right panel"), right);
    let resize = vec2(50., -92.);
    drag(
        &mut preview,
        &mut app,
        left.max + movement - vec2(9., 9.),
        resize,
    );
    let new_left = rect(&mut preview, &mut app, "Dock left panel");
    assert_eq!(new_left.size(), left.size() + resize);
    drag(
        &mut preview,
        &mut app,
        right.left_bottom() + vec2(9., -9.),
        vec2(-36., -58.),
    );
    let new_right = rect(&mut preview, &mut app, "Dock right panel");
    assert_eq!(new_right.size(), right.size() + vec2(36., -58.));
    assert_eq!(rect(&mut preview, &mut app, "Dock left panel"), new_left);
    let check_toggle = |preview: &mut Preview, app: &mut Viewer, label: &str, on: bool| {
        let output = preview.capture(app, &ctx);
        let nodes = &output
            .platform_output
            .accesskit_update
            .as_ref()
            .unwrap()
            .nodes;
        let matches: Vec<_> = nodes
            .iter()
            .filter(|(_, n)| n.label() == Some(label))
            .collect();
        assert_eq!(matches.len(), 1, "{label}");
        assert_eq!(matches[0].1.toggled(), Some(on.into()), "{label}");
        for (side, visible, dock, float) in [
            (
                panels::Side::Left,
                app.sidebar,
                "Dock left panel",
                "Float left panel",
            ),
            (
                panels::Side::Right,
                app.inspector,
                "Dock right panel",
                "Float right panel",
            ),
        ] {
            let floating = side.floating(&ctx);
            for (control, expected) in [(dock, visible && floating), (float, visible && !floating)]
            {
                assert_eq!(
                    nodes.iter().any(|(_, n)| n.label() == Some(control)),
                    expected,
                    "{label}: {control}"
                );
            }
        }
    };
    check_toggle(&mut preview, &mut app, "Hide Navigation · Pages", true);
    check_toggle(&mut preview, &mut app, "Hide Inspector · Rectangle", true);
    click(&mut preview, &mut app, "Minimize Navigation to toolbar");
    assert!(!app.sidebar && app.inspector);
    check_toggle(&mut preview, &mut app, "Show Navigation · Pages", false);
    assert_eq!(rect(&mut preview, &mut app, "Dock right panel"), new_right);
    click(&mut preview, &mut app, "Minimize Inspector to toolbar");
    assert!(!app.sidebar && !app.inspector);
    check_toggle(&mut preview, &mut app, "Show Inspector · Rectangle", false);
    snapshot(&mut preview, &mut app, "minimized");
    assert_eq!(app.tabs[0].document_view.unwrap(), view);
    assert_eq!(app.tabs[0].scale, scale);
    click(&mut preview, &mut app, "Pen");
    check_toggle(&mut preview, &mut app, "Show Inspector · Pen", false);
    click(&mut preview, &mut app, "Edit");
    check_toggle(&mut preview, &mut app, "Show Inspector · Edit PDF", false);
    click(&mut preview, &mut app, "Insert");
    click(&mut preview, &mut app, "Text");
    check_toggle(&mut preview, &mut app, "Show Inspector · Text", false);
    click(&mut preview, &mut app, "Insert");
    click(&mut preview, &mut app, "Text");
    click(&mut preview, &mut app, "Show Navigation · Pages");
    assert!(app.sidebar && !app.inspector);
    assert_eq!(rect(&mut preview, &mut app, "Dock left panel"), new_left);
    click(&mut preview, &mut app, "Outline");
    check_toggle(&mut preview, &mut app, "Hide Navigation · Outline", true);
    click(&mut preview, &mut app, "Hide Navigation · Outline");
    check_toggle(&mut preview, &mut app, "Show Navigation · Outline", false);
    app.action("sidebar", &ctx);
    click(&mut preview, &mut app, "Forms");
    check_toggle(&mut preview, &mut app, "Show Inspector · Forms", false);
    click(&mut preview, &mut app, "Fields");
    click(&mut preview, &mut app, "Check box");
    check_toggle(&mut preview, &mut app, "Show Inspector · Check box", false);
    click(&mut preview, &mut app, "Fields");
    click(&mut preview, &mut app, "Check box");
    click(&mut preview, &mut app, "Show Inspector · Forms");
    check_toggle(&mut preview, &mut app, "Hide Inspector · Forms", true);
    snapshot(&mut preview, &mut app, "restored");
    click(&mut preview, &mut app, "Hide Inspector · Forms");
    assert!(app.sidebar && !app.inspector);
    app.action("inspector", &ctx);
    preview.settle(&mut app, &ctx);
    assert_eq!(rect(&mut preview, &mut app, "Dock right panel"), new_right);
    assert_eq!(rect(&mut preview, &mut app, "Dock left panel"), new_left);
    assert!(app.tabs[0].session.as_ref().unwrap().annotations.is_empty());
    app.workspace.invalidate();
    app.remember_workspace(&ctx);
    let saved: serde_json::Value =
        preferences::load(&app.workspace.root, "workspace.json").unwrap();
    let layout: panels::Layout = serde_json::from_value(saved["panels"].clone()).unwrap();
    let reopened = egui::Context::default();
    layout.restore(&reopened);
    assert!(panels::Layout::capture(&reopened) == panels::Layout::capture(&ctx));
    click(&mut preview, &mut app, "Dock right panel");
    assert_eq!(visible(), (false, true));
    click(&mut preview, &mut app, "Float right panel");
    assert_eq!(rect(&mut preview, &mut app, "Dock right panel"), new_right);
    drag(
        &mut preview,
        &mut app,
        new_left.min + vec2(48., 18.),
        vec2(-new_left.left(), 0.),
    );
    assert_eq!(visible(), (true, false));
    assert_eq!(rect(&mut preview, &mut app, "Dock right panel"), new_right);
    app.editor.mode = editing::Mode::Edit;
    let before_touch = panels::Layout::capture(&ctx);
    // Leave room for the full 32-point drag below the taller touch toolbar
    // and Windows menu. The small-window case above tests edge constraints.
    preview.size = Some(vec2(1200., 920.));
    touch_tools::preview(&ctx);
    preview.settle(&mut app, &ctx);
    snapshot(&mut preview, &mut app, "touch-edit");
    // The taller ribbon may temporarily push the overlay down.
    let touch = rect(&mut preview, &mut app, "Dock right panel");
    assert_eq!(touch.size(), new_right.size());
    assert!(touch.top() >= app.tabs[0].document_view.unwrap().0.top());
    assert!(panels::Layout::capture(&ctx) == before_touch);
    let before = app.tabs[0].document_view.unwrap();
    let from = touch.min + vec2(50., 26.);
    let to = from + vec2(-110., 32.);
    for (phase, pos) in [
        (egui::TouchPhase::Start, from),
        (egui::TouchPhase::Move, to),
        (egui::TouchPhase::End, to),
    ] {
        let mut events = vec![egui::Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(1),
            phase,
            pos,
            force: None,
        }];
        if phase == egui::TouchPhase::Move {
            events.push(egui::Event::PointerMoved(pos));
        } else {
            events.extend(click_event(pos, phase == egui::TouchPhase::Start));
        }
        preview.capture_with(&mut app, &ctx, events);
    }
    preview.settle(&mut app, &ctx);
    assert_eq!(
        rect(&mut preview, &mut app, "Dock right panel"),
        touch.translate(to - from)
    );
    assert_eq!(app.tabs[0].document_view.unwrap(), before);
    assert!(app.content.pending_text().is_none());
    let tap = |preview: &mut Preview, app: &mut Viewer, label: &str| {
        let pos = test_button_center(&preview.capture(app, &ctx), label);
        for phase in [egui::TouchPhase::Start, egui::TouchPhase::End] {
            let mut events = vec![egui::Event::Touch {
                device_id: egui::TouchDeviceId(1),
                id: egui::TouchId(2),
                phase,
                pos,
                force: None,
            }];
            events.extend(click_event(pos, phase == egui::TouchPhase::Start));
            preview.capture_with(app, &ctx, events);
        }
        preview.settle(app, &ctx);
    };
    tap(&mut preview, &mut app, "Minimize Inspector to toolbar");
    check_toggle(&mut preview, &mut app, "Show Inspector · Edit PDF", false);
    snapshot(&mut preview, &mut app, "touch-minimized");
    tap(&mut preview, &mut app, "Show Inspector · Edit PDF");
    assert_eq!(
        rect(&mut preview, &mut app, "Dock right panel"),
        touch.translate(to - from)
    );
    tap(&mut preview, &mut app, "Annotate");
    tap(&mut preview, &mut app, "Touch settings");
    check_toggle(
        &mut preview,
        &mut app,
        "Hide Inspector · Touch settings",
        true,
    );
    tap(&mut preview, &mut app, "Minimize Inspector to toolbar");
    check_toggle(
        &mut preview,
        &mut app,
        "Show Inspector · Touch settings",
        false,
    );
    tap(&mut preview, &mut app, "Stamps");
    check_toggle(&mut preview, &mut app, "Hide Inspector · Stamps", true);
    assert!(app.tabs[0].session.as_ref().unwrap().annotations.is_empty());
}

#[test]
#[ignore = "Save desktop reading layouts and comparison to MYPDF_PREVIEW_DIR"]
fn reading_layout_preview() {
    use mypdf_milestone0::convert;
    use reading::PageLayout;
    let root = PathBuf::from(std::env::var_os("MYPDF_PREVIEW_DIR").unwrap());
    std::fs::create_dir_all(&root).unwrap();
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    ctx.set_theme(egui::ThemePreference::Light);
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    let mut preview = Preview {
        size: Some(vec2(1150., 800.)),
        ..Default::default()
    };
    let text=(1..=38).map(|i|format!("# Field notes   /   {i:02}\n\nThe spring survey took place along the coast. Observers worked in pairs, recording each sighting and its location. The first birds arrived soon after sunrise.\n\n## Morning observations\n\nAt low tide the water receded beyond the old pier. The team counted 24 nests along the western bank and checked their positions against the map.\n\n")).collect::<String>();
    app.open_memory(
        "Field notes.pdf".into(),
        convert::text_to_pdf(&text, true).unwrap(),
        &ctx,
    );
    let wait = |app: &mut Viewer, preview: &mut Preview| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        loop {
            preview.capture(app, &ctx);
            if app
                .tabs
                .iter()
                .all(|t| t.index_done && t.pending.is_empty())
                && app.comparison.as_ref().is_none_or(|c| c.result.is_some())
            {
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        preview.settle(app, &ctx);
    };
    let save = |app: &mut Viewer, preview: &mut Preview, name: &str| {
        let out = preview.capture(app, &ctx);
        preview.save(&ctx, out, &root.join(format!("{name}.png")));
    };
    let click = |app: &mut Viewer, preview: &mut Preview, name: &str| {
        let out = preview.capture(app, &ctx);
        let update = out.platform_output.accesskit_update.unwrap();
        let r = update
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some(name))
            .unwrap_or_else(|| panic!("missing {name}"))
            .1
            .bounds()
            .unwrap();
        let pos = pos2(((r.x0 + r.x1) / 2.) as f32, ((r.y0 + r.y1) / 2.) as f32);
        for pressed in [true, false] {
            preview.capture_with(
                app,
                &ctx,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        preview.settle(app, &ctx);
    };
    wait(&mut app, &mut preview);
    click(&mut app, &mut preview, "Page layout");
    click(&mut app, &mut preview, "Grid");
    wait(&mut app, &mut preview);
    assert_eq!(app.tabs[0].page_layout, PageLayout::Grid);
    save(&mut app, &mut preview, "grid");
    click(&mut app, &mut preview, "Book");
    wait(&mut app, &mut preview);
    assert_eq!(app.tabs[0].page_layout, PageLayout::Book);
    save(&mut app, &mut preview, "book-picker");
    egui::Popup::close_all(&ctx);
    app.tabs[0].turn(true);
    wait(&mut app, &mut preview);
    save(&mut app, &mut preview, "book");
    theme::set_page_curl(true).unwrap();
    for (mode, prefix) in [
        (PageLayout::Book, "sheet"),
        (PageLayout::Single, "single"),
        (PageLayout::Horizontal, "horizontal"),
    ] {
        app.tabs[0].choose_layout(mode);
        wait(&mut app, &mut preview);
        if mode == PageLayout::Horizontal {
            save(&mut app, &mut preview, "strip");
        }
        app.tabs[0].turn(true);
        for frame in 0..=30 {
            let out = preview.capture(&mut app, &ctx);
            if std::env::var_os("ASHINA_TURN_FRAMES").is_some() || frame == 12 {
                preview.save(&ctx, out, &root.join(format!("{prefix}-{frame:02}.png")));
            }
            if frame == 12 {
                assert!(app.tabs[0].turn_animation.is_some());
            }
        }
        assert!(app.tabs[0].turn_animation.is_none());
    }
    theme::set_page_curl(false).unwrap();
    let first = &text[..text.find("# Field notes   /   02").unwrap()];
    for (name, n) in [("Original.pdf", "24"), ("Revision.pdf", "37")] {
        app.open_memory(
            name.into(),
            convert::text_to_pdf(&first.replace("24", n), true).unwrap(),
            &ctx,
        );
    }
    wait(&mut app, &mut preview);
    app.request_compare();
    use mypdf_milestone0::annotations;
    let shape = annotations::Annotation::new(
        0,
        [47., 173., 222., 192.],
        annotations::Kind::Rectangle,
        annotations::Style::default(),
    );
    app.tabs[2]
        .session
        .as_mut()
        .unwrap()
        .commit(vec![shape])
        .unwrap();
    app.compare_chooser.as_mut().unwrap().older = Some(comparison::Pick::Tab(app.tabs[1].id));
    preview.settle(&mut app, &ctx);
    save(&mut app, &mut preview, "compare-choose");
    app.compare_chooser = None;
    app.start_compare(
        comparison::Pick::Tab(app.tabs[1].id),
        comparison::Pick::Tab(app.tabs[2].id),
        &ctx,
    );
    app.comparison.as_mut().unwrap().mode = comparison::Mode::Combined;
    app.inspector = true;
    wait(&mut app, &mut preview);
    save(&mut app, &mut preview, "compare");
}

#[test]
fn automation_preview_opens_an_independent_unsaved_tab() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    let original = mypdf_milestone0::convert::blank(595., 842.).unwrap();
    app.open_memory("Original.pdf".into(), original.clone(), &ctx);
    let mut preview = Preview::default();
    let wait = |app: &mut Viewer, preview: &mut Preview| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while app.productivity.is_busy() || app.tabs[app.active].session.is_none() {
            preview.capture(app, &ctx);
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        preview.settle(app, &ctx);
    };
    wait(&mut app, &mut preview);
    for (i, size) in [vec2(1200., 820.), vec2(800., 560.)]
        .into_iter()
        .enumerate()
    {
        preview.size = Some(size);
        app.active = 0;
        app.home.visible = false;
        app.action(if i == 0 { "automations" } else { "scripts" }, &ctx);
        assert!(app.productivity.owns_input());
        for label in ["Run preview", "Open in tab"] {
            wait(&mut app, &mut preview);
            let frame = preview.capture(&mut app, &ctx);
            let text = rendered_text(&frame);
            if label == "Open in tab" {
                assert!(text.iter().any(|s| s == "Applied watermark"), "{text:?}");
                assert!(text.iter().any(|s| s == "Save copy…"));
                if let Some(path) = std::env::var_os("MYPDF_PREVIEW_DIR") {
                    let frame = preview.capture(&mut app, &ctx);
                    preview.save(
                        &ctx,
                        frame,
                        &PathBuf::from(path).join(format!("automation-result-{i}.png")),
                    );
                }
            }
            let r = frame
                .platform_output
                .accesskit_update
                .unwrap()
                .nodes
                .into_iter()
                .find(|(_, n)| n.label() == Some(label))
                .unwrap_or_else(|| panic!("{label} missing at {size:?} with {text:?}"))
                .1
                .bounds()
                .unwrap();
            assert!(
                r.y0 >= 0. && r.y1 <= f64::from(size.y) && r.x0 >= 0. && r.x1 <= f64::from(size.x),
                "{label}: {size:?}: {r:?}"
            );
            let pos = pos2(((r.x0 + r.x1) / 2.) as f32, ((r.y0 + r.y1) / 2.) as f32);
            for pressed in [true, false] {
                preview.capture_with(
                    &mut app,
                    &ctx,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                );
            }
        }
        assert!(!app.productivity.owns_input());
        assert_eq!(app.tabs.len(), i + 2);
        wait(&mut app, &mut preview);
        assert_eq!(
            app.tabs[0].session.as_ref().unwrap().source.as_ref(),
            original.as_slice()
        );
        let copy = &app.tabs[app.active];
        assert!(!copy.has_destination);
        assert_ne!(
            copy.session.as_ref().unwrap().source.as_ref(),
            original.as_slice()
        );
        assert!(app.tabs[..app.active].iter().all(|t| t.path != copy.path));
    }
}

#[test]
#[ignore = "Renders Home performance with synthetic documents"]
fn home_performance_preview() {
    let root = PathBuf::from(std::env::var_os("MYPDF_PREVIEW_DIR").expect("Set MYPDF_PREVIEW_DIR"));
    std::fs::create_dir_all(&root).unwrap();
    for (name, size) in [
        ("performance", vec2(1200., 820.)),
        ("performance-small", vec2(720., 480.)),
        ("performance-dark", vec2(960., 740.)),
    ] {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        ctx.set_theme(if name.ends_with("-dark") {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        });
        let mut preview = Preview {
            size: Some(size),
            ..Default::default()
        };
        for (i, name) in [
            "Project brief",
            "Site plans",
            "Annual review of operating expenses and revenue projections",
            "Research notes",
            "Appendix",
            "Field survey",
            "Proposal",
            "Schedule",
        ]
        .iter()
        .enumerate()
        {
            app.open_memory(
                format!("{name}.pdf").into(),
                content::edit_benchmark::load_pdf::report(6, (i as u32 + 1) * 280),
                &ctx,
            );
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        loop {
            preview.capture(&mut app, &ctx);
            if app
                .tabs
                .iter()
                .all(|tab| tab.index_done && tab.pending.is_empty())
            {
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        app.show_home();
        preview.settle(&mut app, &ctx);
        for (button, suffix) in [("Performance", ""), ("Shared & other", "-shared")] {
            let output = preview.capture(&mut app, &ctx);
            let r = output
                .platform_output
                .accesskit_update
                .as_ref()
                .unwrap()
                .nodes
                .iter()
                .find(|(_, n)| n.label() == Some(button))
                .unwrap()
                .1
                .bounds()
                .unwrap();
            let pos = pos2(((r.x0 + r.x1) / 2.) as f32, ((r.y0 + r.y1) / 2.) as f32);
            for pressed in [true, false] {
                preview.capture_with(
                    &mut app,
                    &ctx,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                );
            }
            preview.settle(&mut app, &ctx);
            assert!(app.memory.performance.is_some());
            if suffix.is_empty() {
                let first = preview.capture(&mut app, &ctx);
                preview.save(&ctx, first, &root.join(format!("{name}-first.png")));
                app.memory
                    .performance
                    .as_mut()
                    .unwrap()
                    .seed_preview_trend(&[
                        70, 74, 77, 77, 75, 85, 87, 89, 101, 100, 94, 89, 93, 95, 96, 107, 108,
                        102, 97, 98,
                    ]);
            }
            let output = preview.capture(&mut app, &ctx);
            preview.save(&ctx, output, &root.join(format!("{name}{suffix}.png")));
        }
    }
}
