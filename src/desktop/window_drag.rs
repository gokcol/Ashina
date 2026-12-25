//! The compact tab strip occupies the transparent macOS title bar.
//! AppKit must not turn a document-tab gesture into a native window drag.

/// The padding above and below the controls is still part of the title bar.
pub(super) fn margins(ui: &eframe::egui::Ui, row: eframe::egui::Rect) -> bool {
    use eframe::egui::{Rect, Sense, pos2};
    let bar = ui.clip_rect();
    let mut requested = false;
    for (id, top, bottom) in [
        ("above_tabs", bar.top(), row.top()),
        ("below_tabs", row.bottom(), bar.bottom()),
    ] {
        let strip = Rect::from_min_max(
            pos2(ui.next_widget_position().x, top),
            pos2(bar.right(), bottom),
        );
        let response = ui.interact(strip, ui.id().with(id), Sense::click_and_drag());
        requested |= handle(&response, |p| strip.contains(p));
    }
    requested
}

fn can_move(response: &eframe::egui::Response) -> bool {
    response.enabled()
        && !eframe::egui::Popup::is_any_open(&response.ctx)
        && !response
            .ctx
            .input(|i| i.viewport().fullscreen.unwrap_or(false))
}

/// A button still needs its release for clicks, taps and keyboard activation.
/// Wait for a drag even on macOS, where native movement consumes the release.
pub(super) fn from_button(response: &eframe::egui::Response) -> bool {
    use eframe::egui::{PointerButton, Sense};
    let handle = response.interact(Sense::drag());
    handle.drag_started_by(PointerButton::Primary) && can_move(&handle)
}

/// Shared pointer feedback and ownership for the divider and empty chrome.
/// Child controls retain their gestures; entering chrome during another drag
/// cannot turn that gesture into a window move.
pub(super) fn handle(
    response: &eframe::egui::Response,
    eligible: impl Fn(eframe::egui::Pos2) -> bool,
) -> bool {
    use eframe::egui::{CursorIcon, PointerButton};
    let ctx = &response.ctx;
    if !can_move(response) {
        return false;
    }
    let pressed_here = ctx
        .input(|i| i.pointer.primary_down() && i.pointer.press_origin().is_some_and(&eligible))
        && (response.is_pointer_button_down_on() || response.dragged_by(PointerButton::Primary));
    if pressed_here || response.hovered() && response.hover_pos().is_some_and(&eligible) {
        // Window movement keeps the normal arrow.
        ctx.set_cursor_icon(CursorIcon::Default);
    }
    // On macOS, arm window movement at mouse-down so AppKit sees the press
    // before the first delta. A click alone never changes the window origin.
    // The other platforms retain their existing native drag threshold.
    if cfg!(target_os = "macos") {
        pressed_here && ctx.input(|i| i.pointer.primary_pressed())
    } else {
        pressed_here && response.drag_started_by(PointerButton::Primary)
    }
}

/// AppKit can consume the release after we hand off a drag. Rebuild only
/// the pointer state as released, preserving its hover position without a
/// synthetic click; all keyboard and other input state stays untouched.
#[cfg(any(target_os = "macos", test))]
fn finish_native_drag(ctx: &eframe::egui::Context) {
    use eframe::egui::{CursorIcon, Event, InputState, RawInput};
    let options = ctx.options(|o| o.input_options);
    ctx.input_mut(|input| {
        let events = input
            .pointer
            .latest_pos()
            .map(Event::PointerMoved)
            .into_iter()
            .collect();
        input.pointer = InputState::default()
            .begin_pass(
                RawInput {
                    time: Some(input.time),
                    events,
                    ..Default::default()
                },
                false,
                input.pixels_per_point(),
                options,
            )
            .pointer;
    });
    ctx.stop_dragging();
    ctx.set_cursor_icon(CursorIcon::Default);
    ctx.request_repaint();
}

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
pub(super) use mac::MacDrag;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::*;

    fn button(pos: egui::Pos2, button: egui::PointerButton, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }
    }

    fn toolbar_frame(
        app: &mut Viewer,
        ctx: &egui::Context,
        events: Vec<egui::Event>,
    ) -> (egui::FullOutput, bool) {
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1400., 800.))),
                events,
                ..Default::default()
            },
            |ctx| {
                let _ = app.toolbar(ctx);
            },
        );
        (output, app.tab_controls.take_window_drag())
    }

    fn fixture() -> (Viewer, egui::Context, Rect, Rect) {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        for _ in 0..3 {
            toolbar_frame(&mut app, &ctx, vec![]);
        }
        let (output, _) = toolbar_frame(&mut app, &ctx, vec![]);
        let nodes = output.platform_output.accesskit_update.unwrap().nodes;
        let bounds = |name: &str| {
            let rect = nodes
                .iter()
                .find(|(_, n)| {
                    n.label().or_else(|| n.value()) == Some(name) && n.bounds().is_some()
                })
                .unwrap_or_else(|| panic!("missing toolbar label {name}"))
                .1
                .bounds()
                .unwrap();
            Rect::from_min_max(
                pos2(rect.x0 as f32, rect.y0 as f32),
                pos2(rect.x1 as f32, rect.y1 as f32),
            )
        };
        assert!(
            !nodes
                .iter()
                .any(|(_, n)| n.label().or_else(|| n.value()) == Some("Ashina"))
        );
        let home = bounds("Home");
        let divider = Rect::from_center_size(home.right_center() + vec2(14., 0.), vec2(20., 32.));
        (app, ctx, divider, home)
    }

    #[test]
    fn window_drag_divider_margins_and_empty_strip_use_the_same_platform_gesture() {
        for region in ["divider", "above", "below", "empty strip"] {
            let (mut app, ctx, divider, _) = fixture();
            let at = match region {
                "divider" => divider.center(),
                "above" => pos2(700., divider.top() - 3.),
                "below" => pos2(700., divider.bottom() + 3.),
                _ => pos2(700., divider.center().y),
            };
            let (hover, requested) =
                toolbar_frame(&mut app, &ctx, vec![egui::Event::PointerMoved(at)]);
            assert_eq!(
                hover.platform_output.cursor_icon,
                egui::CursorIcon::Default,
                "{region} hover"
            );
            assert!(!requested);
            let (press, requested) = toolbar_frame(
                &mut app,
                &ctx,
                vec![button(at, egui::PointerButton::Primary, true)],
            );
            assert_eq!(
                press.platform_output.cursor_icon,
                egui::CursorIcon::Default,
                "{region} held press"
            );
            assert_eq!(requested, cfg!(target_os = "macos"), "{region} press");
            let (_, small) = toolbar_frame(
                &mut app,
                &ctx,
                vec![egui::Event::PointerMoved(at + vec2(1., 0.))],
            );
            assert!(!small, "{region} tiny motion remains a click");
            let (drag, requested) = toolbar_frame(
                &mut app,
                &ctx,
                vec![egui::Event::PointerMoved(at + vec2(24., 0.))],
            );
            assert_eq!(
                requested,
                !cfg!(target_os = "macos"),
                "{region} must request movement exactly once"
            );
            assert_eq!(drag.platform_output.cursor_icon, egui::CursorIcon::Default);
            let (outside, requested) = toolbar_frame(
                &mut app,
                &ctx,
                vec![egui::Event::PointerMoved(pos2(700., 200.))],
            );
            assert!(!requested, "native drag is requested only once");
            assert_eq!(
                outside.platform_output.cursor_icon,
                egui::CursorIcon::Default,
                "owned drag keeps feedback outside the handle"
            );
            let (release, requested) = toolbar_frame(
                &mut app,
                &ctx,
                vec![button(
                    pos2(700., 200.),
                    egui::PointerButton::Primary,
                    false,
                )],
            );
            assert!(!requested);
            assert_eq!(
                release.platform_output.cursor_icon,
                egui::CursorIcon::Default,
                "release keeps the normal arrow"
            );
            let (hover, _) = toolbar_frame(&mut app, &ctx, vec![egui::Event::PointerMoved(at)]);
            assert_eq!(hover.platform_output.cursor_icon, egui::CursorIcon::Default);
        }
    }

    #[test]
    fn home_drag_moves_the_window_once_without_opening_home() {
        use crate::desktop::tests::click_event;
        for on_home in [false, true] {
            let (mut app, ctx, divider, home) = fixture();
            app.new_blank(&ctx);
            app.home.visible = on_home;
            toolbar_frame(&mut app, &ctx, vec![]);
            let at = home.center();
            let mut gesture = |events| {
                let (_, requested) = toolbar_frame(&mut app, &ctx, events);
                assert_eq!(app.home.visible, on_home);
                assert_eq!(app.tabs.len(), 1);
                requested
            };
            assert!(!gesture(click_event(at, true)));
            assert!(!gesture(vec![egui::Event::PointerMoved(at + vec2(1., 0.))]));
            assert!(gesture(vec![egui::Event::PointerMoved(divider.center())]));
            // The window can follow the pointer back under the original press.
            assert!(!gesture(vec![egui::Event::PointerMoved(at)]));
            assert!(!gesture(click_event(at, false)));
        }
    }

    #[test]
    fn home_click_and_tap_still_navigate_without_moving_the_window() {
        use crate::desktop::tests::{click_event, tap};
        for touch in [false, true] {
            let (mut app, ctx, _, home) = fixture();
            app.new_blank(&ctx);
            assert!(!app.home.visible);
            let at = home.center();
            let mut send = |events| assert!(!toolbar_frame(&mut app, &ctx, events).1);
            if touch {
                tap(at, send);
            } else {
                send(click_event(at, true));
                send(click_event(at + vec2(1., 0.), false));
            }
            assert!(app.home.visible);
            assert_eq!(app.tabs.len(), 1);
        }
    }

    #[test]
    fn window_drag_does_not_capture_buttons_clicks_or_secondary_gestures() {
        let (mut app, ctx, title, _) = fixture();
        let (output, _) = toolbar_frame(&mut app, &ctx, vec![]);
        let chooser = crate::desktop::tests::test_button_center(&output, "Open documents (0)");
        let (_, requested) = toolbar_frame(
            &mut app,
            &ctx,
            vec![
                egui::Event::PointerMoved(chooser),
                button(chooser, egui::PointerButton::Primary, true),
            ],
        );
        assert!(!requested);
        let (_, requested) = toolbar_frame(
            &mut app,
            &ctx,
            vec![egui::Event::PointerMoved(title.center())],
        );
        assert!(
            !requested,
            "moving from a button onto the title must retain button ownership"
        );
        toolbar_frame(
            &mut app,
            &ctx,
            vec![button(title.center(), egui::PointerButton::Primary, false)],
        );
        for _ in 0..2 {
            let (_, requested) = toolbar_frame(
                &mut app,
                &ctx,
                vec![
                    egui::Event::PointerMoved(title.center()),
                    button(title.center(), egui::PointerButton::Primary, true),
                ],
            );
            assert_eq!(requested, cfg!(target_os = "macos"));
            let (_, requested) = toolbar_frame(
                &mut app,
                &ctx,
                vec![button(title.center(), egui::PointerButton::Primary, false)],
            );
            assert!(
                !requested,
                "single/double clicks must not initiate native drag"
            );
        }
        let (_, requested) = toolbar_frame(
            &mut app,
            &ctx,
            vec![button(title.center(), egui::PointerButton::Secondary, true)],
        );
        assert!(!requested);
        let (drag, requested) = toolbar_frame(
            &mut app,
            &ctx,
            vec![egui::Event::PointerMoved(title.center() + vec2(30., 0.))],
        );
        assert!(!requested);
        assert_ne!(drag.platform_output.cursor_icon, egui::CursorIcon::Grabbing);
    }

    #[test]
    fn window_drag_fullscreen_and_popup_have_no_window_move_affordance() {
        for popup in [false, true] {
            let ctx = egui::Context::default();
            let rect = Rect::from_min_size(pos2(20., 20.), vec2(150., 32.));
            for frame in 0..4 {
                let events = match frame {
                    1 => vec![egui::Event::PointerMoved(rect.center())],
                    2 => vec![button(rect.center(), egui::PointerButton::Primary, true)],
                    3 => vec![egui::Event::PointerMoved(rect.center() + vec2(25., 0.))],
                    _ => vec![],
                };
                let mut input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(400., 300.))),
                    events,
                    ..Default::default()
                };
                input
                    .viewports
                    .get_mut(&egui::ViewportId::ROOT)
                    .unwrap()
                    .fullscreen = Some(!popup);
                let output = ctx.run(input, |ctx| {
                    if popup {
                        egui::Popup::open_id(ctx, egui::Id::new("window_drag_popup"));
                    }
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let response = ui.interact(
                            rect,
                            egui::Id::new("window_drag_test"),
                            egui::Sense::click_and_drag(),
                        );
                        assert!(!handle(&response, |_| true));
                        assert!(!from_button(&response));
                    });
                });
                assert!(!matches!(
                    output.platform_output.cursor_icon,
                    egui::CursorIcon::Grab | egui::CursorIcon::Grabbing
                ));
            }
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn title_bar_reclaims_window_button_space_in_fullscreen() {
        let (mut app, ctx, _, windowed_home) = fixture();
        for fullscreen in [true, false] {
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1400., 800.))),
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .fullscreen = Some(fullscreen);
            let output = ctx.run(input, |ctx| {
                let _ = app.toolbar(ctx);
            });
            let home_left = output
                .platform_output
                .accesskit_update
                .unwrap()
                .nodes
                .iter()
                .find(|(_, node)| node.label() == Some("Home"))
                .and_then(|(_, node)| node.bounds())
                .unwrap()
                .x0 as f32;
            if fullscreen {
                assert!(windowed_home.left() - home_left >= 70.);
            } else {
                assert_eq!(home_left, windowed_home.left());
            }
        }
    }

    #[test]
    fn window_drag_native_completion_clears_consumed_release_and_keeps_hover() {
        let (mut app, ctx, title, _) = fixture();
        let start = title.center();
        toolbar_frame(
            &mut app,
            &ctx,
            vec![
                egui::Event::PointerMoved(start),
                button(start, egui::PointerButton::Primary, true),
            ],
        );
        let point = start + vec2(8., 0.);
        let (_, requested) = toolbar_frame(&mut app, &ctx, vec![egui::Event::PointerMoved(point)]);
        assert_eq!(requested, !cfg!(target_os = "macos"));
        assert!(ctx.input(|i| i.pointer.primary_down()));
        // The OS consumes mouse-up, so no PointerButton(false) reaches egui.
        finish_native_drag(&ctx);
        assert!(!ctx.input(|i| i.pointer.any_down() || i.pointer.any_click()));
        assert_eq!(ctx.pointer_hover_pos(), Some(point));
        assert!(ctx.dragged_id().is_none());
        let (next, requested) = toolbar_frame(&mut app, &ctx, vec![]);
        assert!(!requested);
        assert_eq!(next.platform_output.cursor_icon, egui::CursorIcon::Default);
        let (press, requested) = toolbar_frame(
            &mut app,
            &ctx,
            vec![button(point, egui::PointerButton::Primary, true)],
        );
        assert_eq!(requested, cfg!(target_os = "macos"));
        assert_eq!(press.platform_output.cursor_icon, egui::CursorIcon::Default);
        let (_, requested) = toolbar_frame(
            &mut app,
            &ctx,
            vec![egui::Event::PointerMoved(point + vec2(25., 0.))],
        );
        assert_eq!(
            requested,
            !cfg!(target_os = "macos"),
            "the next gesture starts exactly once"
        );
    }
}
