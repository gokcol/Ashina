//! Shared command icons and shortcuts for the menus and Find a tool.
use super::ui::Icon;
use eframe::egui;
use mypdf_milestone0::updates::Edition;

pub(super) const HELP_LABEL: &str = "Help & tutorials";
pub(super) const VIDEOS_LABEL: &str = "Video tutorials";
pub(super) const WHATS_NEW_LABEL: &str = "What’s New";
pub(super) const ABOUT_LABEL: &str = "About Ashina";
// Menus and the command palette use static labels. Only the Mac App Store
// edition has a different verb. Windows selects its update source at runtime.
pub(super) const UPDATE_LABEL: &str = if cfg!(all(target_os = "macos", feature = "mac-app-store")) {
    Edition::MacAppStore.check_label()
} else {
    Edition::Direct.check_label()
};

pub(super) fn shortcut(id: &str) -> Option<egui::KeyboardShortcut> {
    use egui::{Key as K, Modifiers as M};
    let (key, extra) = match id {
        "new" => (K::N, M::NONE),
        "open" => (K::O, M::NONE),
        "save" => (K::S, M::NONE),
        "save_as" => (K::S, M::SHIFT),
        "close" => (K::W, M::NONE),
        "print" => (K::P, M::NONE),
        "edit_undo" => (K::Z, M::NONE),
        "edit_redo" => (K::Z, M::SHIFT),
        "cut" => (K::X, M::NONE),
        "copy" => (K::C, M::NONE),
        "paste" => (K::V, M::NONE),
        "paste_original" => (K::V, M::SHIFT),
        "select_all" => (K::A, M::NONE),
        "find" => (K::F, M::NONE),
        "tool_search" => (K::K, M::NONE),
        "settings" => (K::Comma, M::NONE),
        "reopen_closed" => (K::T, M::SHIFT),
        "home" => (K::H, M::SHIFT),
        "zen" => (K::F, M::SHIFT),
        "zoom_in" => (K::Equals, M::NONE),
        "zoom_out" => (K::Minus, M::NONE),
        "actual" => (K::Num0, M::NONE),
        "sidebar" => (K::L, M::SHIFT),
        "inspector" => (K::R, M::SHIFT),
        "context_copy_format" => (K::C, M::ALT),
        "context_paste_format" => (K::V, M::ALT),
        _ => return None,
    };
    Some(egui::KeyboardShortcut::new(M::COMMAND | extra, key))
}
pub(super) fn icon(id: &str) -> Icon {
    match id {
        "new" => Icon::Blank,
        "open" => Icon::Open,
        "reopen_closed" | "recovery" => Icon::Reload,
        "workspace" => Icon::Group,
        "save" | "save_all" => Icon::Save,
        "save_as" => Icon::SaveAs,
        "sharing_copy" => Icon::Shield,
        "print" | "nup" => Icon::Print,
        "merge_files" | "batch" | "scripts" => Icon::Library,
        "automations" => Icon::Sparkle,
        "record_workflow" => Icon::Circle,
        "review_copy_script" => Icon::Document,
        "rotate_script" => Icon::RotateRight,
        "rotate_left_script" => Icon::RotateLeft,
        "ask_script" => Icon::Form,
        "script_editor" => Icon::Pen,
        "compare" | "compare_saved" => Icon::Compare,
        "settings" | "workflow_settings" | "sign_manage" => Icon::Settings,
        "copy" | "context_copy_format" => Icon::Copy,
        "cut" => Icon::Cut,
        "paste" | "paste_original" | "context_paste_format" => Icon::Paste,
        "select_all" => Icon::Select,
        "undo" | "edit_undo" => Icon::Undo,
        "redo" | "edit_redo" => Icon::Redo,
        "find" => Icon::Search,
        "tool_search" => Icon::ToolSearch,
        "translate_selection" | "translate_page" | "translation_languages" => Icon::Translate,
        "home" => Icon::Home,
        #[cfg(any(not(target_os = "macos"), test))]
        "toggle_menu_bar" => Icon::MenuBar,
        "zen" => Icon::Zen,
        "zoom_in" => Icon::Plus,
        "zoom_out" | "window_minimize" => Icon::Minus,
        "actual" | "fit_page" | "window_maximize" => Icon::Rectangle,
        "fit_width" => Icon::FitWidth,
        "sidebar" => Icon::Sidebar,
        "inspector" => Icon::Inspector,
        "guides" => Icon::Guides,
        "history" => Icon::History,
        "edit_navigation" => Icon::Outline,
        "review_comments" | "annotate_note" => Icon::Note,
        "page_text" | "edit_text" | "annotate_text" => Icon::Text,
        "annotate_highlight" => Icon::Highlight,
        "annotate_underline" => Icon::Underline,
        "annotate_squiggly" => Icon::Squiggly,
        "annotate_strikeout" => Icon::Strikeout,
        "annotate_pen" | "sign_ink" => Icon::Pen,
        "annotate_rectangle" => Icon::Rectangle,
        "annotate_ellipse" => Icon::Circle,
        "annotate_arrow" => Icon::Arrow,
        "annotate_callout" => Icon::Callout,
        "objects" => Icon::Library,
        "sign_quick" | "visual_signature" => Icon::Sign,
        "sign" | "sign_digital" | "validate" => Icon::Shield,
        "object_background" => Icon::FieldImage,
        "crop_object" => Icon::Crop,
        "group_objects" => Icon::Group,
        "ungroup_objects" => Icon::Ungroup,
        "repeat_objects" => Icon::Copy,
        "protect" => Icon::Lock,
        "unprotect" => Icon::Unlock,
        "shrink" => Icon::Crop,
        "insert_files" => Icon::Import,
        "add_image" => Icon::FieldImage,
        "edit_table" => Icon::Table,
        "redact" => Icon::Redact,
        "hf_page_numbers" | "hf_bates" | "hf_text" => Icon::HeaderFooter,
        "hf_remove_numbers" | "hf_remove_all" => Icon::Trash,
        "form_clear" => Icon::Close,
        "watermark" => Icon::Watermark,
        "form_detect" => Icon::Search,
        "form_fill_details" | "my_details" => Icon::Person,
        "form_tab_rows" => Icon::TabOrder,
        "form_tab_columns" => Icon::TabOrderColumns,
        "form_import" => Icon::Import,
        "form_export" => Icon::Export,
        "form_flatten" | "flatten" => Icon::Flatten,
        "ocr" => Icon::Ocr,
        "templates" => Icon::Document,
        "close" | "quit" => Icon::Close,
        "document_health" => Icon::Check,
        "help" => Icon::Read,
        "video_tutorials" => Icon::Play,
        "whats_new" => Icon::Sparkle,
        "about" | "document_properties" => Icon::Info,
        "check_updates" => Icon::Reload,
        _ => Icon::Document,
    }
}
