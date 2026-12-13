//! A small Rhai editor with contextual examples. The tokenizer only paints
//! text. Validation and evaluation always use the embedded interpreter.
pub(super) use super::completion::insert_function;
use super::*;

const EXAMPLES: &[(&str, &str)] = &[
    ("Ask for a name", "doc.set_author(ask_text(\"Author\"));"),
    (
        "Ask for a date",
        "doc.add_footer(ask_date(\"Review date\"));",
    ),
    (
        "Ask for pages",
        "doc.rotate(ask_pages(\"Rotate pages\"), true);",
    ),
    (
        "Ask for a number",
        "let first = ask_number(\"First number\");\ndoc.add_bates(\"ID-\", first, 6);",
    ),
    ("Count pages", "print(doc.page_count());"),
    (
        "Number long files",
        "if doc.page_count() > 10 {\n    doc.add_page_numbers();\n}",
    ),
    (
        "Find text",
        "if doc.contains(\"CONFIDENTIAL\") {\n    doc.watermark(\"INTERNAL\", 25);\n}",
    ),
    (
        "Check for searchable text",
        "if !doc.has_text() {\n    print(\"No searchable text\");\n}",
    ),
    ("Recognize missing text", "doc.ocr();"),
    ("Rotate page 1 clockwise", "doc.rotate(\"1\", true);"),
    ("Rotate all pages left", "doc.rotate(\"\", false);"),
    ("Set title", "doc.set_title(\"Report\");"),
    ("Set author", "doc.set_author(\"Review team\");"),
    ("Remove metadata", "doc.remove_metadata();"),
    ("Add watermark", "doc.watermark(\"DRAFT\", 20);"),
    (
        "Compress · high / balanced / small",
        "doc.compress(\"balanced\");",
    ),
];

pub(super) fn highlight(ui: &egui::Ui, buffer: &dyn egui::TextBuffer, _: f32) -> Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::default();
    let mut text = buffer.as_str();
    let font = egui::TextStyle::Monospace.resolve(ui.style());
    while let Some(first) = text.chars().next() {
        let (len, color) = if text.starts_with("//") {
            (text.find('\n').unwrap_or(text.len()), theme::muted())
        } else if matches!(first, '"' | '\'' | '`') {
            let mut escape = false;
            let mut len = 1;
            for ch in text[1..].chars() {
                len += ch.len_utf8();
                if !escape && ch == first {
                    break;
                }
                escape = !escape && ch == '\\';
            }
            (len, theme::success())
        } else if first.is_alphanumeric() || first == '_' {
            let len = text
                .find(|c: char| !c.is_alphanumeric() && c != '_')
                .unwrap_or(text.len());
            let color = match &text[..len] {
                "let" | "if" | "else" | "for" | "in" | "fn" | "while" | "true" | "false"
                | "doc" => theme::accent(),
                _ if text[len..].starts_with('(') => theme::icon_color(theme::IconFamily::Signing),
                _ => theme::ink(),
            };
            (len, color)
        } else {
            (first.len_utf8(), theme::ink())
        };
        job.append(
            &text[..len],
            0.,
            egui::TextFormat::simple(font.clone(), color),
        );
        text = &text[len..];
    }
    ui.fonts_mut(|fonts| fonts.layout_job(job))
}

pub(super) fn editor(ui: &mut egui::Ui, id: egui::Id, text: &mut String) {
    ui.horizontal_wrapped(|ui| {
        ui.weak("Rhai");
        ui.menu_button("+ Insert example", |ui| {
            for &(name, example) in EXAMPLES {
                if ui.button(name).on_hover_text(example).clicked() {
                    if !text.is_empty() && !text.ends_with('\n') {
                        text.push('\n');
                    }
                    text.push_str(example);
                    ui.close();
                }
            }
        });
    });
    egui::Frame::new()
        .fill(theme::surface())
        .inner_margin(9.)
        .corner_radius(8)
        .stroke(Stroke::new(1., theme::line()))
        .show(ui, |ui| {
            let w = ui.available_width();
            let height = (ui.ctx().content_rect().height() * 0.34).clamp(135., 310.);
            egui::ScrollArea::both()
                .id_salt(id.with("scroll"))
                .max_height(height)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        let numbers = (1..=text.split('\n').count())
                            .map(|i| i.to_string())
                            .collect::<Vec<_>>()
                            .join("\n");
                        ui.label(RichText::new(numbers).monospace().color(theme::muted()));
                        completion::keys(ui, id, text);
                        let out = egui::TextEdit::multiline(text)
                            .id(id)
                            .code_editor()
                            .desired_rows(9)
                            .desired_width((w - 40.).max(140.))
                            .char_limit(MAX_SOURCE)
                            .frame(false)
                            .margin(egui::Margin::ZERO)
                            .layouter(&mut highlight)
                            .hint_text("Type doc. to browse functions…")
                            .show(ui);
                        completion::popup(ui, &out, text);
                    });
                });
        });
    ui.weak("Type doc. for suggestions. ↑ ↓ to choose, Tab or Enter to insert.");
}

#[test]
fn automation_snippets_are_valid_rhai() {
    for &(name, snippet) in EXAMPLES {
        let flow = Flow {
            steps: vec![Step::Script {
                code: snippet.into(),
            }],
            ..Default::default()
        };
        flow.check().unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}
