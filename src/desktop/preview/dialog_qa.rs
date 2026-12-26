//! Exercise real layouts with native fonts at fractional DPI. Pixel comparisons
//! use the same widgets with egui's bundled fonts to remove host font variance.
use super::*;
use egui::{Theme, ThemePreference, accesskit::Role};
use std::path::Path;

const SMALL: egui::Vec2 = vec2(720., 480.);

#[derive(Clone, Copy, Debug)]
enum Scene {
    Settings,
    Details,
    SaveChanges,
}

impl Scene {
    fn labels(self) -> &'static [&'static str] {
        match self {
            Self::Settings => &["Close window", "Appearance"],
            Self::Details => &["Close dialog", "Save", "Cancel"],
            Self::SaveChanges => &["Close dialog", "Save", "Don’t Save", "Cancel"],
        }
    }

    fn draw(self, app: &mut Viewer, ctx: &egui::Context) {
        theme::sync(ctx.theme());
        match self {
            Self::Settings => app.digital_window(ctx),
            Self::Details => app.details_dialogs(ctx),
            Self::SaveChanges => app.close_dialog(ctx),
        }
    }
}

fn check(style: theme::Style, dark: bool, scale: f32, scene: Scene, output_dir: Option<&Path>) {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    if output_dir.is_some() {
        let mut fonts = egui::FontDefinitions::default();
        for family in [ui::SANS, ui::STRONG, ui::BOLD] {
            fonts.families.insert(
                egui::FontFamily::Name(family.into()),
                fonts.families[&egui::FontFamily::Proportional].clone(),
            );
        }
        ctx.set_fonts(fonts);
    }
    ctx.set_theme(if dark {
        ThemePreference::Dark
    } else {
        ThemePreference::Light
    });
    ui::set_visual_style(&ctx, style).unwrap();
    match scene {
        Scene::Settings => {
            app.action("settings", &ctx);
            app.digital.panel = digital::Panel::Interface;
        }
        Scene::Details => app.edit_details(false),
        Scene::SaveChanges => {
            app.open_memory(
                "Report.pdf".into(),
                mypdf_milestone0::convert::blank(320., 400.).unwrap(),
                &ctx,
            );
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while app.tabs[0].session.is_none() {
                app.events(&ctx);
                assert!(std::time::Instant::now() < deadline);
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            app.home.visible = false;
            app.action("close", &ctx);
        }
    }
    let mut preview = Preview {
        size: Some(SMALL),
        ..Default::default()
    };
    let mut frame = |step: u32| {
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), SMALL)),
            time: Some(f64::from(step) * 0.5),
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(scale);
        let output = ctx.run(input, |ctx| scene.draw(&mut app, ctx));
        if output_dir.is_some() {
            preview.textures_for(&output);
        }
        output
    };
    for i in 0..5 {
        frame(i);
    }
    let output = frame(5);
    assert_eq!(output.pixels_per_point, scale);
    assert_eq!(ctx.theme(), if dark { Theme::Dark } else { Theme::Light });
    assert_eq!(theme::style(), style);
    let nodes = &output
        .platform_output
        .accesskit_update
        .as_ref()
        .unwrap()
        .nodes;
    let screen = Rect::from_min_size(pos2(0., 0.), SMALL);
    let mut used = vec![];
    for &label in scene.labels() {
        let bounds = nodes
            .iter()
            .rev()
            .find_map(|(_, node)| {
                (node.role() == Role::Button && node.label() == Some(label))
                    .then(|| node.bounds())
                    .flatten()
            })
            .unwrap_or_else(|| panic!("{style:?} {dark} {scale} {scene:?}: missing {label}"));
        let rect = Rect::from_min_max(
            pos2(bounds.x0 as f32, bounds.y0 as f32),
            pos2(bounds.x1 as f32, bounds.y1 as f32),
        );
        assert!(
            rect.is_positive() && screen.contains_rect(rect),
            "{scene:?} {style:?} {scale} {label} clipped: {rect:?}"
        );
        for (name, other) in &used {
            assert!(
                !rect.intersect(*other).is_positive(),
                "{scene:?} {scale} {label} overlaps {name}"
            );
        }
        used.push((label, rect));
    }
    if let Some(dir) = output_dir {
        let name = format!("{scene:?}-{}", if dark { "dark" } else { "light" }).to_lowercase();
        preview.save(&ctx, output, &dir.join(format!("{name}.png")));
    }
}

#[test]
fn dialogs_fit_all_themes_and_desktop_scales() {
    for style in theme::Style::ALL {
        for dark in [false, true] {
            for scale in [1., 1.25, 1.5, 2.] {
                for scene in [Scene::Settings, Scene::Details, Scene::SaveChanges] {
                    check(style, dark, scale, scene, None);
                }
            }
        }
    }
}

#[test]
#[ignore = "CI renders and retains screenshots for review"]
fn reviewed_dialog_screenshots() {
    let dir =
        PathBuf::from(std::env::var_os("ASHINA_UI_CAPTURES").expect("Set ASHINA_UI_CAPTURES"));
    let baselines = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/visual-baselines/dialogs");
    std::fs::create_dir_all(&dir).unwrap();
    assert_ne!(
        dir.canonicalize().unwrap(),
        baselines.canonicalize().unwrap()
    );
    for dark in [false, true] {
        for scene in [Scene::Details, Scene::SaveChanges] {
            check(theme::Style::Studio, dark, 1., scene, Some(&dir));
        }
    }
    for scene in [
        "details-light",
        "details-dark",
        "savechanges-light",
        "savechanges-dark",
    ] {
        compare_baseline(&dir, &baselines, scene);
    }
}
