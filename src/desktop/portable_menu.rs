//! Compact application menus for Windows/Linux; tested on every platform.
use super::command::{icon, shortcut};
use super::*;

#[derive(Clone, Copy)]
enum Entry {
    Command(&'static str, &'static str),
    Submenu(&'static str, &'static [Entry]),
    Separator,
    Recent,
    Scripts,
}
use Entry::{Command as C, Recent as R, Separator as S, Submenu as M};
const MENUS: &[(&str, &[Entry])] = &[
    (
        "File",
        &[
            C("new", "New Blank PDF"),
            C("open", "Open…"),
            C("insert_files", "Insert Files…"),
            R,
            C("reopen_closed", "Reopen Closed Tab"),
            C("workspace", "Workspace…"),
            S,
            C("save", "Save"),
            C("save_as", "Save As…"),
            C("save_all", "Save All"),
            C("document_properties", "Document Properties…"),
            S,
            C("print", "Print…"),
            C("nup", "Multiple Pages per Sheet…"),
            C("merge_files", "Merge PDFs…"),
            S,
            C("protect", "Protect with Password…"),
            C("unprotect", "Remove Password…"),
            C("shrink", "Reduce File Size…"),
            S,
            C("settings", "Settings…"),
            C("close", "Close Tab"),
            C("quit", "Exit"),
        ],
    ),
    (
        "Edit",
        &[
            C("edit_undo", "Undo"),
            C("edit_redo", "Redo"),
            S,
            C("cut", "Cut"),
            C("copy", "Copy"),
            C("paste", "Paste"),
            C("paste_original", "Paste in Original Position"),
            C("select_all", "Select All"),
            S,
            C("context_copy_format", "Copy Object Style"),
            C("context_paste_format", "Paste Object Style"),
            S,
            C("undo", "Undo Document Change"),
            C("redo", "Redo Document Change"),
            C("find", "Find…"),
            M(
                "Translation",
                &[
                    C("translate_selection", "Translate Selected Text…"),
                    C("translate_page", "Translate Page…"),
                    C("translation_languages", "Translation Languages…"),
                ],
            ),
        ],
    ),
    (
        "View",
        &[
            C("home", "Home"),
            C("zen", "Zen Mode"),
            M(
                "Appearance",
                &[
                    C("theme_system", "Match System"),
                    C("theme_light", "Light"),
                    C("theme_dark", "Dark"),
                ],
            ),
            S,
            C("zoom_in", "Zoom In"),
            C("zoom_out", "Zoom Out"),
            C("actual", "Actual Size"),
            C("fit_width", "Fit Width"),
            C("fit_page", "Fit Page"),
            S,
            C("sidebar", "Show / Hide Left Panel"),
            C("inspector", "Show / Hide Right Panel"),
            C("guides", "Show / Hide Editing Guides"),
            C("history", "Document History…"),
            C("edit_navigation", "Bookmarks and Page Labels…"),
            C("review_comments", "Review Comments…"),
            C("recovery", "Document Recovery…"),
            C("page_text", "Accessible Page Text…"),
        ],
    ),
    (
        "Annotate",
        &[
            C("annotate_highlight", "Highlight"),
            C("annotate_underline", "Underline"),
            C("annotate_squiggly", "Squiggly underline"),
            C("annotate_strikeout", "Strikeout"),
            C("annotate_note", "Note"),
            C("annotate_callout", "Callout"),
            C("annotate_text", "Text Box"),
            S,
            C("annotate_pen", "Pen"),
            C("annotate_rectangle", "Rectangle"),
            C("annotate_ellipse", "Ellipse"),
            C("annotate_arrow", "Arrow"),
            C("objects", "Objects and Layers"),
        ],
    ),
    (
        "Edit PDF",
        &[
            C("edit_text", "Edit Text and Images"),
            C("add_image", "Image…"),
            C("edit_table", "Table…"),
            C("redact", "Redact"),
            M(
                "Header and Footer",
                &[
                    C("hf_page_numbers", "Add Page Numbers…"),
                    C("hf_bates", "Add Bates Numbers…"),
                    C("hf_text", "Add Text…"),
                    S,
                    C("hf_remove_numbers", "Remove Page Numbers…"),
                    C("hf_remove_all", "Remove All Text"),
                ],
            ),
            C("watermark", "Watermark…"),
            M(
                "Form",
                &[
                    C("form_detect", "Detect Form Fields"),
                    C("form_fill_details", "Fill with My Details…"),
                    C("my_details", "My Details…"),
                    S,
                    C("form_tab_rows", "Tab Order by Rows"),
                    C("form_tab_columns", "Tab Order by Columns"),
                    S,
                    C("form_import", "Import Form Data…"),
                    C("form_export", "Export Form Data…"),
                    S,
                    C("form_clear", "Clear Form…"),
                    C("form_flatten", "Flatten Form Fields…"),
                ],
            ),
            S,
            C("flatten", "Flatten PDF…"),
        ],
    ),
    ("Scan & OCR", &[C("ocr", "Recognize Text…")]),
    (
        "Sign",
        &[
            C("sign_ink", "Sign in Ink"),
            C("sign_digital", "Digital Sign"),
            C("sign_quick", "Quick Sign"),
            S,
            C("sign_manage", "Manage signatures…"),
            C("validate", "Validate Signatures…"),
            S,
            C("document_health", "Document Health…"),
        ],
    ),
    (
        "Tools",
        &[
            C("tool_search", "Find a Tool…"),
            C("compare", "Compare Documents…"),
            C("compare_saved", "Compare with Last Saved"),
            S,
            C("templates", "Document Templates…"),
            M(
                "Automations",
                &[
                    Entry::Scripts,
                    C("batch", "Quick Batch…"),
                    C("record_workflow", "Record Workflow"),
                    C("scripts", "Script Library…"),
                    C("script_editor", "Script Editor…"),
                ],
            ),
            C("sharing_copy", "Prepare Copy for Sharing…"),
            C("workflow_settings", "Workflow Settings…"),
        ],
    ),
    (
        "Window",
        &[
            C("window_minimize", "Minimize"),
            C("window_maximize", "Maximize / Restore"),
        ],
    ),
    (
        "Help",
        &[
            C("help", command::HELP_LABEL),
            C("whats_new", command::WHATS_NEW_LABEL),
            C("check_updates", command::UPDATE_LABEL),
            S,
            C("about", command::ABOUT_LABEL),
            S,
            C("tool_search", "Find a Tool…"),
        ],
    ),
];

fn submenu_icon(label: &str) -> Icon {
    match label {
        "File" => Icon::Document,
        "Edit" => Icon::Pen,
        "View" => Icon::Read,
        "Annotate" => Icon::Highlight,
        "Edit PDF" => Icon::Text,
        "Scan & OCR" => Icon::Ocr,
        "Sign" => Icon::Sign,
        "Tools" => Icon::ToolSearch,
        "Window" => Icon::Copy,
        "Help" => Icon::Info,
        "Automations" => Icon::Sparkle,
        "Translation" => Icon::Translate,
        "Appearance" => Icon::Theme,
        "Header and Footer" => Icon::HeaderFooter,
        "Form" => Icon::Form,
        _ => Icon::Library,
    }
}
fn enabled(id: &str, document: bool, saving: bool) -> bool {
    if id == "ocr" && !mypdf_milestone0::ocr::available() {
        return false;
    }
    if matches!(id, "save" | "save_as" | "save_all") {
        return document && !saving;
    }
    document
        || matches!(
            id,
            "new"
                | "open"
                | "insert_files"
                | "reopen_closed"
                | "workspace"
                | "settings"
                | "help"
                | "whats_new"
                | "check_updates"
                | "quit"
                | "home"
                | "toggle_menu_bar"
                | "zen"
                | "theme_system"
                | "theme_light"
                | "theme_dark"
                | "tool_search"
                | "recovery"
                | "sign_manage"
                | "templates"
                | "scripts"
                | "automations"
                | "script_editor"
                | "batch"
                | "sharing_copy"
                | "workflow_settings"
                | "my_details"
                | "window_minimize"
                | "window_maximize"
                | "about"
        )
}
fn entries(
    ui: &mut egui::Ui,
    items: &[Entry],
    document: bool,
    saving: bool,
    recent: &[recent_menu::Recent],
    scripts: productivity::ScriptMenu<'_>,
) -> Option<recent_menu::Action> {
    // Allow the popup to use the window height before scrolling, especially with touch targets.
    ui::menu_spacing(ui);
    ui.set_max_height((ui.ctx().content_rect().height() - 64.).max(120.));
    egui::ScrollArea::vertical()
        .show(ui, |ui| {
            entries_contents(ui, items, document, saving, recent, scripts)
        })
        .inner
}
fn entries_contents(
    ui: &mut egui::Ui,
    items: &[Entry],
    document: bool,
    saving: bool,
    recent: &[recent_menu::Recent],
    scripts: productivity::ScriptMenu<'_>,
) -> Option<recent_menu::Action> {
    let width = ui::menu_width(
        ui,
        items.iter().filter_map(|e| match e {
            C(id, label) => Some((*label, shortcut(id))),
            M(label, _) => Some((*label, None)),
            R => Some(("Open Recent", None)),
            Entry::Scripts | S => None,
        }),
    );
    let mut action = None;
    let width = if matches!(items.first(), Some(Entry::Scripts)) {
        width.max(
            ui::menu_width(
                ui,
                scripts.items.iter().map(|row| (row.name.as_str(), None)),
            )
            .min(315.),
        )
    } else {
        width
    };
    for entry in items {
        match entry {
            Entry::Scripts => {
                for row in scripts.items {
                    let label = if row.favorite {
                        format!("{}  ★", row.name)
                    } else {
                        row.name.clone()
                    };
                    if ui
                        .push_id(row.id, |ui| {
                            ui.add(ui::MenuItem::new(icon(row.symbol), &label).width(width))
                        })
                        .inner
                        .clicked()
                    {
                        action = Some(recent_menu::Action::Script(row.id));
                        ui.close();
                    }
                }
                if !scripts.items.is_empty() {
                    ui.separator();
                }
            }
            C(id, label) => {
                let label = if *id == "record_workflow" && scripts.recording {
                    "Stop Recording"
                } else {
                    *label
                };
                if ui
                    .add_enabled(
                        enabled(id, document, saving)
                            || (*id == "record_workflow" && scripts.recording),
                        ui::MenuItem::new(icon(id), label)
                            .shortcut(shortcut(id))
                            .width(width),
                    )
                    .clicked()
                {
                    action = Some(recent_menu::Action::Command(id));
                    ui.close();
                }
            }
            M(label, children) => {
                let response = ui.add(ui::MenuItem::new(submenu_icon(label), label).width(width));
                ui::draw_icon(
                    ui.painter(),
                    Rect::from_center_size(
                        pos2(response.rect.right() - 12., response.rect.center().y),
                        vec2(12., 12.),
                    ),
                    Icon::Right,
                    ui.visuals().text_color(),
                );
                let popup_id = egui::containers::menu::SubMenu::id_from_widget_id(response.id);
                let needs_measurement = egui::AreaState::load(ui.ctx(), popup_id)
                    .is_none_or(|state| state.size.is_none());
                let popup = egui::containers::menu::SubMenu::new()
                    .config(
                        egui::containers::menu::MenuConfig::new()
                            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
                    )
                    .show(ui, &response, |ui| {
                        if let Some(id) = entries(ui, children, document, saving, recent, scripts) {
                            action = Some(id);
                        }
                    });
                if needs_measurement && popup.is_some() {
                    ui.ctx()
                        .request_discard("Measure the application submenu before displaying it");
                }
            }
            R => {
                if let (Some(choice), _) = recent_menu::submenu(ui, recent, width) {
                    action = Some(choice);
                }
            }
            S => {
                ui.separator();
            }
        }
    }
    action
}
/// Return (hamburger, full bar). Mac uses its native menu and Linux keeps the bar.
pub(super) fn layout(ctx: &egui::Context) -> (bool, bool) {
    let windows = cfg!(windows)
        || cfg!(test)
            && ctx.data(|d| {
                d.get_temp::<bool>(egui::Id::new("preview_portable_menu"))
                    .unwrap_or(false)
            });
    (
        windows,
        if windows {
            theme::menu_bar()
        } else {
            !cfg!(target_os = "macos")
        },
    )
}

fn menu_shortcut(ui: &egui::Ui, name: &str) -> bool {
    use egui::Key;
    let key = match name {
        "File" => Key::F,
        "Edit" => Key::E,
        "View" => Key::V,
        "Annotate" => Key::A,
        "Edit PDF" => Key::P,
        "Scan & OCR" => Key::O,
        "Sign" => Key::S,
        "Tools" => Key::T,
        "Window" => Key::W,
        _ => Key::H,
    };
    ui.input_mut(|i| i.consume_key(egui::Modifiers::ALT, key))
}

/// Keep the application menu reachable even with the classic bar displayed.
/// Both layouts use the same command tree, shortcuts and document availability.
pub(super) fn hamburger(
    ui: &mut egui::Ui,
    document: bool,
    saving: bool,
    recent: &[recent_menu::Recent],
    scripts: productivity::ScriptMenu<'_>,
) -> Option<recent_menu::Action> {
    let id = ui.make_persistent_id("windows_application_menu");
    let shown = theme::menu_bar();
    let button = ui.add(
        ActionButton::new(Icon::Menu, "Application menu")
            .tab()
            .compact()
            .tooltip("Application menu · F10")
            .selected(egui::Popup::is_id_open(ui.ctx(), id)),
    );
    let f10 = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F10));
    let direct = id.with("category");
    if button.clicked() || f10 {
        ui.data_mut(|d| d.remove::<usize>(direct));
        if f10 {
            egui::Popup::toggle_id(ui.ctx(), id);
        }
    } else if !shown
        && ui.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, egui::Event::Key { pressed: true, .. }))
        })
        && let Some(index) = MENUS.iter().position(|(name, _)| menu_shortcut(ui, name))
    {
        // Alt+F etc. still go directly to the same menu when the bar is hidden.
        ui.data_mut(|d| d.insert_temp(direct, index));
        egui::Popup::open_id(ui.ctx(), id);
    }

    egui::Popup::menu(&button)
        .id(id)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            if let Some(index) = ui.data(|d| d.get_temp::<usize>(direct)) {
                return entries(ui, MENUS[index].1, document, saving, recent, scripts);
            }
            let toggle = if shown {
                "Hide menu bar"
            } else {
                "Show menu bar"
            };
            let items: Vec<_> = MENUS
                .iter()
                .map(|&(name, children)| M(name, children))
                .chain([S, C("toggle_menu_bar", toggle)])
                .collect();
            entries(ui, &items, document, saving, recent, scripts)
        })
        .and_then(|popup| popup.inner)
}

pub(super) fn bar(
    ui: &mut egui::Ui,
    document: bool,
    saving: bool,
    recent: &[recent_menu::Recent],
    scripts: productivity::ScriptMenu<'_>,
) -> Option<recent_menu::Action> {
    let mut action = None;
    egui::MenuBar::new().ui(ui, |ui| {
        for (name, children) in MENUS {
            let response = ui.menu_button(*name, |ui| {
                if let Some(id) = entries(ui, children, document, saving, recent, scripts) {
                    action = Some(id);
                }
            });
            if menu_shortcut(ui, name) {
                egui::Popup::open_id(
                    ui.ctx(),
                    egui::Popup::default_response_id(&response.response),
                );
                ui.ctx().request_repaint();
            }
        }
    });
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn help_entries_are_consistent_from_home_and_documents() {
        let help = MENUS.iter().find(|(name, _)| *name == "Help").unwrap().1;
        assert!(matches!(
            help,
            [
                C("help", "Help & tutorials"),
                C("whats_new", "What’s New"),
                C("check_updates", command::UPDATE_LABEL),
                S,
                C("about", "About Ashina"),
                S,
                C("tool_search", "Find a Tool…")
            ]
        ));
        assert_eq!(
            command::UPDATE_LABEL,
            mypdf_milestone0::updates::Edition::current().check_label()
        );
        for item in help {
            if let C(id, _) = item {
                assert!(enabled(id, false, false));
                assert!(enabled(id, true, false));
            }
        }
        assert_eq!(
            shortcut("settings"),
            Some(egui::KeyboardShortcut::new(
                egui::Modifiers::COMMAND,
                egui::Key::Comma
            ))
        );
    }

    #[test]
    fn alt_h_reaches_tutorials_from_the_compact_menu_with_a_document_open() {
        use super::super::tests::{click_event, test_button_center};
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let frame = |events| {
            let mut action = None;
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(480., 320.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        action = hamburger(ui, true, false, &[], Default::default());
                    });
                },
            );
            (out, action)
        };
        frame(vec![]);
        frame(vec![egui::Event::Key {
            key: egui::Key::H,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::ALT,
        }]);
        frame(vec![]);
        let at = test_button_center(&frame(vec![]).0, command::HELP_LABEL);
        frame(click_event(at, true));
        assert!(matches!(
            frame(click_event(at, false)).1,
            Some(recent_menu::Action::Command("help"))
        ));
    }

    #[test]
    fn compare_lives_in_tools_and_every_command_has_a_contextual_icon() {
        fn check(entries: &[Entry]) {
            for entry in entries {
                match entry {
                    C(id, _) => assert!(
                        !matches!(icon(id), Icon::Document) || *id == "templates",
                        "Missing contextual menu icon for {id}"
                    ),
                    M(label, children) => {
                        assert!(!matches!(submenu_icon(label), Icon::Library));
                        check(children);
                    }
                    Entry::Scripts | R => {}
                    S => {}
                }
            }
        }
        for (name, entries) in MENUS {
            check(entries);
            let compare = entries
                .iter()
                .filter(|e| matches!(e, C("compare", _)))
                .count();
            assert_eq!(compare, usize::from(*name == "Tools"));
        }
    }

    #[test]
    fn only_the_automations_submenu_lists_scripts_and_quick_batch() {
        let tools = MENUS.iter().find(|(name, _)| *name == "Tools").unwrap().1;
        assert!(
            !tools
                .iter()
                .any(|e| matches!(e, C("batch" | "scripts" | "script_editor", _)))
        );
        let submenu = tools
            .iter()
            .find_map(|e| match e {
                M("Automations", items) => Some(*items),
                _ => None,
            })
            .unwrap();
        assert!(matches!(
            submenu,
            [
                Entry::Scripts,
                C("batch", _),
                C("record_workflow", _),
                C("scripts", _),
                C("script_editor", _)
            ]
        ));
        let rows = [productivity::Shortcut {
            id: 2345,
            name: "Review & rotate".into(),
            symbol: "rotate_script",
            favorite: true,
        }];
        let scripts = productivity::ScriptMenu {
            items: &rows,
            recording: false,
        };
        let ctx = egui::Context::default();
        let frame = |events| {
            let mut action = None;
            let _ = ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        action = entries(ui, submenu, true, false, &[], scripts);
                    });
                },
            );
            action
        };
        assert!(frame(vec![]).is_none());
        let pos = pos2(52., 22.);
        let click = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(vec![egui::Event::PointerMoved(pos), click(true)]);
        assert!(matches!(
            frame(vec![click(false)]),
            Some(recent_menu::Action::Script(2345))
        ));
    }

    #[test]
    fn windows_menu_includes_all_main_menus_and_save_shortcuts() {
        assert_eq!(
            MENUS.iter().map(|(n, _)| *n).collect::<Vec<_>>(),
            [
                "File",
                "Edit",
                "View",
                "Annotate",
                "Edit PDF",
                "Scan & OCR",
                "Sign",
                "Tools",
                "Window",
                "Help"
            ]
        );
        assert_ne!(shortcut("save"), shortcut("save_as"));
        assert!(!enabled("save", false, false));
        assert!(!enabled("save_as", true, true));
        assert!(enabled("settings", false, false));
        let ctx = egui::Context::default();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                assert!(bar(ui, true, false, &[], Default::default()).is_none());
                for (_, items) in MENUS {
                    assert!(entries(ui, items, true, false, &[], Default::default()).is_none());
                }
            });
        });
    }
}
