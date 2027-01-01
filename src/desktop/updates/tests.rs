use super::*;
#[test]
fn windows_update_buttons_use_the_installed_channel() {
    use super::super::tests::{click_event, test_button_center};
    for (channel, available) in [
        (Channel::Store, true),
        (Channel::Store, false),
        (Channel::Windows, true),
        (Channel::WindowsArm, true),
    ] {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut state = State::default();
        state.preview_available(channel);
        if !available {
            state.accept(Ok(store_report(false)), 1000);
        }
        state.window_handle = Some(123);
        let store = channel == Channel::Store;
        let label = if !available {
            "Open Microsoft Store"
        } else if store {
            "Update through Microsoft Store"
        } else {
            "View Windows release"
        };
        let mut calls = 0;
        let mut urls = Vec::new();
        let mut frame = |events| {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(900., 900.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    state.window_with_store(ctx, false, "tutorials", |owner, uri| {
                        assert_eq!(uri, release::STORE_URL);
                        assert_eq!(owner, Some(123));
                        calls += 1;
                        Err("Store unavailable".into())
                    })
                },
            );
            for command in &output.platform_output.commands {
                if let egui::OutputCommand::OpenUrl(url) = command {
                    urls.push(url.url.clone());
                }
            }
            output
        };
        for _ in 0..4 {
            frame(vec![]);
        }
        let at = test_button_center(&frame(vec![]), label);
        for pressed in [true, false] {
            frame(click_event(at, pressed));
        }
        if store {
            assert_eq!(calls, 1);
            assert!(state.is_open());
            assert_eq!(urls, [release::STORE_WEB_URL]);
        } else {
            assert_eq!(calls, 0);
            let url = &state.prefs.cached.unwrap().available.unwrap().url;
            assert!(release::valid_destination(channel, url));
            assert_eq!(urls, [release::windows_release_page(channel, url).unwrap()]);
            assert!(!urls[0].contains("/download/"));
        }
    }
}
#[cfg(windows)]
#[test]
#[ignore = "Opens Ashina PDF Editor in the native Microsoft Store for manual verification"]
fn windows_live_store_product_page() {
    open_microsoft_store(None, release::STORE_URL).unwrap();
}

#[test]
fn close_button_dismisses_and_marks_notes_seen() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut state = State::default();
    state.show(View::Notes);
    let frame = |state: &mut State, events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1000., 850.))),
                events,
                ..Default::default()
            },
            |ctx| state.window_with_store(ctx, false, "tutorials", open_microsoft_store),
        )
    };
    for notes in [
        View::Notes,
        View::Update,
        View::About,
        View::Help,
        View::Privacy,
    ] {
        state.show(notes);
        // Release-note wrapping can change the initial window height; let
        // egui constrain it to the viewport before locating the button.
        for _ in 0..6 {
            frame(&mut state, vec![]);
        }
        let output = frame(&mut state, vec![]);
        let nodes = output.platform_output.accesskit_update.unwrap().nodes;
        let r = nodes
            .iter()
            .find(|(_, n)| n.label() == Some("Close"))
            .unwrap()
            .1
            .bounds()
            .unwrap();
        let pos = pos2(((r.x0 + r.x1) / 2.) as f32, ((r.y0 + r.y1) / 2.) as f32);
        for pressed in [true, false] {
            frame(
                &mut state,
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
        assert!(!state.is_open(), "Close must dismiss all information views");
        assert_eq!(state.prefs.seen_notes, release::VERSION);
    }
}
fn automatic_store() -> State {
    State {
        edition: Edition::MicrosoftStore,
        prefs: Preferences {
            automatic: true,
            ..Preferences::default()
        },
        ..State::default()
    }
}

fn store_report(available: bool) -> Report {
    Report {
        channel: Channel::Store,
        installed: concat!(env!("CARGO_PKG_VERSION"), ".0").into(),
        available: available.then(|| release::Available {
            version: None,
            notes: "Store update".into(),
            url: release::STORE_URL.into(),
        }),
    }
}

fn reload(prefs: &Preferences, channel: Channel) -> Preferences {
    let mut restored: Preferences =
        serde_json::from_slice(&serde_json::to_vec(prefs).unwrap()).unwrap();
    restored.restore_for(Some(channel));
    restored
}

#[test]
fn daily_attempt_limit_survives_failures_restarts_and_reenabling() {
    let mut state = automatic_store();
    assert!(state.prefs.check_due(1000));
    state.accept(Ok(store_report(false)), 1000);
    assert!(!state.prefs.check_due(1001));
    assert!(!state.prefs.check_due(900));
    let next = 1000 + DAY;
    assert!(state.prefs.check_due(next));
    state.accept(Err("Offline".into()), next);
    assert_eq!(state.prefs.last_check, 1000);
    assert!(state.prefs.cached.is_none());
    state.prefs = reload(&state.prefs, Channel::Store);
    state.prefs.automatic = false;
    assert!(!state.prefs.check_due(next + DAY));
    state.prefs.automatic = true;
    assert!(!state.prefs.check_due(next + DAY - 1));
    assert!(state.prefs.check_due(next + DAY));
    state.accept(Ok(store_report(true)), next + DAY);
    assert!(state.prefs.pending_notice);
    state.accept(Err("Offline".into()), next + 2 * DAY);
    assert!(!state.prefs.pending_notice && state.prefs.cached.is_none());
}

#[test]
fn an_update_arriving_with_the_dialog_closed_surfaces_a_clickable_notice() {
    use super::super::tests::{click_event, test_button_center};
    let mut state = automatic_store();
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let (tx, rx) = mpsc::channel();
    state.pending = Some(rx);
    tx.send(Ok(store_report(true))).unwrap();
    let mut frame = |events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(900., 800.))),
                events,
                ..Default::default()
            },
            |ctx| {
                state.poll(ctx, true);
                state.badge(ctx, false);
            },
        )
    };
    for _ in 0..4 {
        frame(vec![]);
    }
    let at = test_button_center(&frame(vec![]), "Later");
    for pressed in [true, false] {
        frame(click_event(at, pressed));
    }
    assert!(!state.is_open() && !state.prefs.pending_notice);
    assert!(state.prefs.cached.as_ref().unwrap().available.is_some());
    assert!(state.prefs.check_due(state.prefs.last_check + DAY));
}

#[test]
fn later_dismisses_just_one_store_check_and_unseen_notices_survive_restart() {
    let mut state = automatic_store();
    state.accept(Ok(store_report(true)), 1000);
    assert!(reload(&state.prefs, Channel::Store).pending_notice);
    state.acknowledge();
    state.prefs = reload(&state.prefs, Channel::Store);
    assert!(!state.prefs.pending_notice);
    assert!(!state.prefs.check_due(1000 + DAY - 1));
    state.accept(Ok(store_report(true)), 1000 + DAY);
    assert!(state.prefs.pending_notice);
    state.show(View::Update);
    assert!(!state.prefs.pending_notice);
    state.prefs.automatic = false;
    state.view = None;
    state.accept(Ok(store_report(true)), 1000 + 2 * DAY);
    assert!(!state.prefs.pending_notice);
    assert!(!state.prefs.check_due(1000 + 3 * DAY));
}

#[test]
fn ignore_legacy_incomplete_results_and_never_reuse_cross_channel_reports() {
    let mut legacy: Preferences = serde_json::from_str(
        r#"{"automatic":true,"last_check":1000,"dismissed":"Store:3.8.8.0:store-update"}"#,
    )
    .unwrap();
    legacy.restore_for(Some(Channel::Store));
    assert!(legacy.check_due(1010));
    let mut state = automatic_store();
    state.accept(Ok(store_report(true)), 1000);
    let other = reload(&state.prefs, Channel::Windows);
    assert!(other.cached.is_none() && !other.pending_notice);
    state.prefs.cached.as_mut().unwrap().installed = "1.0.0.0".into();
    let updated = reload(&state.prefs, Channel::Store);
    assert!(updated.cached.is_none() && !updated.pending_notice);
    state.prefs.cached = Some(Report {
        channel: Channel::Windows,
        installed: env!("CARGO_PKG_VERSION").into(),
        available: None,
    });
    assert!(reload(&state.prefs, Channel::Store).cached.is_none());
    state.prefs.cached = None;
    state.accept(Err("Unavailable".into()), 1020);
    let retry = reload(&state.prefs, Channel::Store);
    assert!(!retry.check_due(1021));
    assert!(retry.check_due(1020 + DAY));
}
#[test]
fn notes_and_store_update_controls_work_without_a_document() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut state = State::default();
    state.show(View::Notes);
    let labels = |state: &mut State, dirty: bool| {
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(900., 900.))),
                ..Default::default()
            },
            |ctx| state.window_with_store(ctx, dirty, "tutorials", open_microsoft_store),
        );
        output.platform_output.accesskit_update.unwrap().nodes
    };
    labels(&mut state, false);
    assert!(
        labels(&mut state, false)
            .iter()
            .any(|(_, n)| n.value() == Some(command::WHATS_NEW_LABEL))
    );
    state.edition = Edition::MicrosoftStore;
    state.show(View::Update);
    for (result, label) in [
        (Ok(store_report(false)), "Open Microsoft Store"),
        (
            Err("Service unavailable".to_owned()),
            "Open Microsoft Store",
        ),
        (Ok(store_report(true)), "Update through Microsoft Store"),
    ] {
        state.accept(result, 1000);
        for dirty in [true, false] {
            labels(&mut state, dirty);
            let nodes = labels(&mut state, dirty);
            let button = &nodes
                .iter()
                .find(|(_, n)| n.label() == Some(label))
                .unwrap()
                .1;
            assert_eq!(button.is_disabled(), dirty);
            assert!(
                !nodes
                    .iter()
                    .any(|(_, n)| n.label() == Some("View Windows release"))
            );
        }
    }
}

fn card_frame(
    state: &mut State,
    ctx: &egui::Context,
    size: egui::Vec2,
    events: Vec<egui::Event>,
    stores: &mut Vec<String>,
) -> egui::FullOutput {
    ctx.run(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), size)),
            events,
            ..Default::default()
        },
        |ctx| {
            state.window_with_store(ctx, false, "tutorials", |_, uri| {
                stores.push(uri.to_owned());
                Ok(())
            });
        },
    )
}

#[test]
fn about_copies_its_own_build_and_feedback_requires_a_click_in_the_right_edition() {
    use super::super::tests::{click_event, test_button_center};
    for edition in [
        Edition::Direct,
        Edition::MicrosoftStore,
        Edition::Sideloaded,
        Edition::MacAppStore,
    ] {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut state = State {
            edition,
            ..Default::default()
        };
        assert!(!state.is_open() && state.pending.is_none() && !state.prefs.automatic);
        let mut stores = Vec::new();
        for view in [View::About, View::Notes, View::Help, View::Update] {
            state.show(view);
            let mut frame =
                |events| card_frame(&mut state, &ctx, vec2(780., 780.), events, &mut stores);
            for _ in 0..5 {
                assert!(frame(vec![]).platform_output.commands.is_empty());
            }
            let output = frame(vec![]);
            let nodes = &output
                .platform_output
                .accesskit_update
                .as_ref()
                .unwrap()
                .nodes;
            let labels = |name: &str| {
                nodes
                    .iter()
                    .filter(|(_, n)| n.label() == Some(name))
                    .count()
            };
            if view == View::About {
                assert_eq!(labels(edition.check_label()), 1);
                assert_eq!(labels(command::WHATS_NEW_LABEL), 1);
                let at = test_button_center(&output, "Copy version and build");
                frame(click_event(at, true));
                let copied = frame(click_event(at, false));
                assert!(
                    matches!(&copied.platform_output.commands[..], [egui::OutputCommand::CopyText(t)] if *t==format!("Ashina · Version {} · Build {}", release::VERSION, release::BUILD))
                );
            }
            if view == View::Update {
                assert_eq!(
                    labels("Check daily while Ashina is open"),
                    usize::from(edition.can_check())
                );
            }
            let review =
                matches!(view, View::About | View::Notes) && edition.review_url().is_some();
            assert_eq!(
                labels("Star on GitHub")
                    + labels("Rate on Microsoft Store")
                    + labels("Rate on the Mac App Store"),
                usize::from(review)
            );
            if review {
                // Longer highlights and each additional release can put this row
                // below the fold. Scroll like a reader before clicking it.
                let mut at = test_button_center(&output, edition.review_label());
                if view == View::Notes {
                    let center = pos2(390., 390.);
                    frame(vec![egui::Event::PointerMoved(center)]);
                    frame(vec![egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: vec2(0., -1000.),
                        modifiers: egui::Modifiers::NONE,
                    }]);
                    for _ in 0..30 {
                        frame(vec![]);
                    }
                    at = test_button_center(&frame(vec![]), edition.review_label());
                }
                assert!(
                    at.y < test_button_center(&output, "Close").y,
                    "{view:?} {at}"
                );
                frame(click_event(at, true));
                let output = frame(click_event(at, false));
                if edition == Edition::Direct {
                    assert!(
                        matches!(&output.platform_output.commands[..], [egui::OutputCommand::OpenUrl(url)] if url.url==release::GITHUB_URL)
                    );
                } else {
                    assert!(output.platform_output.commands.is_empty());
                    assert_eq!(stores.pop().as_deref(), Some(release::STORE_REVIEW_URL));
                }
            }
            assert!(stores.is_empty() && state.pending.is_none());
        }
    }
}

#[test]
fn tab_and_enter_replace_about_with_offline_notes_and_the_footer_fits() {
    use super::super::tests::key;
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        let ctx = egui::Context::default();
        ctx.set_theme(theme);
        ctx.enable_accesskit();
        ctx.style_mut(|style| {
            for font in style.text_styles.values_mut() {
                font.size *= 1.35;
            }
        });
        let mut state = State::default();
        let mut stores = Vec::new();
        let size = vec2(340., 360.);
        let mut frame = |s: &mut State, events| {
            let output = card_frame(s, &ctx, size, events, &mut stores);
            assert!(output.platform_output.commands.is_empty());
            output.platform_output.accesskit_update.unwrap()
        };
        for view in [
            View::Notes,
            View::Privacy,
            View::Help,
            View::Update,
            View::About,
        ] {
            state.show(view);
            for _ in 0..5 {
                frame(&mut state, vec![]);
            }
            let tree = frame(&mut state, vec![]);
            for label in ["Close", "Close dialog"] {
                let rect = tree
                    .nodes
                    .iter()
                    .find(|(_, n)| n.label() == Some(label))
                    .unwrap()
                    .1
                    .bounds()
                    .unwrap();
                assert!(
                    rect.x0 >= 0.
                        && rect.x1 <= size.x as f64
                        && rect.y0 >= 0.
                        && rect.y1 <= size.y as f64,
                    "{label} {view:?} {rect:?}"
                );
            }
        }
        for _ in 0..10 {
            frame(&mut state, key(egui::Key::Tab, egui::Modifiers::NONE));
            let tree = frame(&mut state, vec![]);
            if tree
                .nodes
                .iter()
                .any(|(id, n)| *id == tree.focus && n.label() == Some(command::WHATS_NEW_LABEL))
            {
                frame(&mut state, key(egui::Key::Enter, egui::Modifiers::NONE));
                break;
            }
        }
        assert_eq!(state.view, Some(View::Notes));
        assert!(state.pending.is_none() && stores.is_empty());
    }
}

#[test]
fn manual_failure_retries_without_sharing_a_stale_success_or_starting_two_checks() {
    let ctx = egui::Context::default();
    let mut state = automatic_store();
    state.accept(Ok(store_report(false)), now());
    state.check(&ctx);
    let started = state.prefs.last_attempt;
    assert!(state.pending.is_some() && state.prefs.cached.is_none());
    let (tx, rx) = mpsc::channel();
    state.pending = Some(rx);
    state.check(&ctx);
    tx.send(Err("Offline".into())).unwrap();
    state.poll(&ctx, true);
    assert!(state.pending.is_none() && state.prefs.cached.is_none());
    assert_eq!(state.error.as_deref(), Some("Offline"));
    assert!(!state.prefs.check_due(started + DAY - 1));
    state.check(&ctx);
    assert!(state.pending.is_some() && state.error.is_none());
    for channel in [Channel::MacAppStore, Channel::Sideloaded] {
        let mut inactive = automatic_store();
        inactive.edition = channel.edition();
        inactive.prefs.restore_for(Some(channel));
        inactive.poll(&ctx, true);
        inactive.check(&ctx);
        assert!(inactive.pending.is_none() && !inactive.prefs.automatic);
        assert_eq!(inactive.prefs.last_attempt, 0);
    }
}

#[test]
fn startup_badge_is_passive_dismissible_and_suppressed_by_an_active_task() {
    use super::super::tests::{click_event, test_button_center};
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
    let frame = |app: &mut Viewer, events| {
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(800., 530.))),
                events,
                ..Default::default()
            },
            |ctx| app.updates_window(ctx),
        );
        assert!(out.platform_output.commands.is_empty());
        assert!(!app.updates.is_open() && app.updates.pending.is_none());
        out
    };
    app.home.visible = true;
    app.editor.voice.pending_permission = true;
    let has_badge = |out: egui::FullOutput| {
        out.platform_output
            .accesskit_update
            .unwrap()
            .nodes
            .into_iter()
            .any(|(_, n)| n.label() == Some(command::WHATS_NEW_LABEL))
    };
    assert!(!has_badge(frame(&mut app, vec![])));
    app.editor.voice.pending_permission = false;
    for _ in 0..4 {
        frame(&mut app, vec![]);
    }
    let at = test_button_center(&frame(&mut app, vec![]), "Later");
    for pressed in [true, false] {
        frame(&mut app, click_event(at, pressed));
    }
    assert_eq!(app.updates.prefs.seen_notes, release::VERSION);
    assert!(!has_badge(frame(&mut app, vec![])));
}
