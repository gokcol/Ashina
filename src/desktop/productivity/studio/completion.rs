use super::*;
use egui::text::{CCursor, CCursorRange};
use mypdf_milestone0::automation::{FUNCTIONS, Function};
use std::ops::Range;

#[derive(Clone, Default)]
struct Suggestions {
    target: Range<usize>,
    matches: Vec<usize>,
    selected: usize,
    dismissed: bool,
    popup: Option<Rect>,
}

fn offset(text: &str, index: usize) -> usize {
    text.char_indices()
        .nth(index)
        .map_or(text.len(), |(i, _)| i)
}

// Don't offer completions in comments, quoted strings, or "mydoc.".
fn in_code(s: &str) -> bool {
    let mut chars = s.chars().peekable();
    let mut quote = None;
    let mut line = false;
    let mut block = 0;
    while let Some(c) = chars.next() {
        if line {
            line = c != '\n';
            continue;
        }
        if let Some(q) = quote {
            if c == '\\' {
                chars.next();
            } else if c == q {
                quote = None;
            }
        } else if c == '/' && chars.peek() == Some(&'*') {
            block += 1;
            chars.next();
        } else if block > 0 {
            if c == '*' && chars.peek() == Some(&'/') {
                block -= 1;
                chars.next();
            }
        } else if c == '/' && chars.peek() == Some(&'/') {
            line = true;
        } else if matches!(c, '"' | '\'' | '`') {
            quote = Some(c);
        }
    }
    !line && block == 0 && quote.is_none()
}

fn target(text: &str, caret: usize) -> Option<(Range<usize>, &str)> {
    let pos = offset(text, caret);
    let (left, right) = text.split_at(pos);
    let ident = |c: char| c.is_alphanumeric() || c == '_';
    let prefix = left.trim_end_matches(ident);
    let before = prefix.strip_suffix("doc.")?;
    if before.ends_with(ident) || before.ends_with('.') || !in_code(before) {
        return None;
    }
    let tail = right.len() - right.trim_start_matches(ident).len();
    Some((before.len()..pos + tail, &left[prefix.len()..]))
}

fn replace(ctx: &egui::Context, id: egui::Id, text: &mut String, range: Range<usize>, s: &str) {
    if text.len() - range.len() + s.len() > MAX_SOURCE {
        return;
    }
    let caret = text[..range.start].chars().count() + s.chars().count();
    text.replace_range(range, s);
    let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    state
        .cursor
        .set_char_range(Some(CCursorRange::one(CCursor::new(caret))));
    state.store(ctx, id);
    ctx.memory_mut(|m| m.request_focus(id));
    ctx.data_mut(|d| d.remove::<Suggestions>(id));
    ctx.request_repaint();
}

fn complete(
    ctx: &egui::Context,
    id: egui::Id,
    text: &mut String,
    range: Range<usize>,
    function: Function,
) {
    let mut call = function.example.to_owned();
    let rest = &text[range.end..];
    if rest.starts_with('(') {
        call = format!("doc.{}", function.name);
    } else if text[..range.start]
        .rsplit('\n')
        .next()
        .unwrap_or("")
        .trim()
        .is_empty()
        && rest.split('\n').next().unwrap_or("").trim().is_empty()
    {
        call.push(';');
    }
    replace(ctx, id, text, range, &call);
}

pub(super) fn insert_function(ctx: &egui::Context, id: egui::Id, text: &mut String, f: Function) {
    let selection = egui::TextEdit::load_state(ctx, id)
        .and_then(|s| s.cursor.char_range())
        .map(|r| r.as_sorted_char_range());
    let range = if let Some(r) = selection {
        if r.is_empty()
            && let Some((range, _)) = target(text, r.start)
        {
            return complete(ctx, id, text, range, f);
        }
        offset(text, r.start)..offset(text, r.end)
    } else {
        text.len()..text.len()
    };
    let left = &text[..range.start];
    let right = &text[range.end..];
    let in_expr = left
        .trim_end()
        .ends_with(['(', '=', ',', '+', '!', '>', '<'])
        || right.starts_with([')', ',', ';']);
    let mut snippet = if in_expr {
        f.example.to_owned()
    } else {
        f.statement()
    };
    if !in_expr {
        if !left.is_empty()
            && !left.ends_with('\n')
            && !left.rsplit('\n').next().unwrap_or("").trim().is_empty()
        {
            snippet.insert(0, '\n');
        }
        if !right.is_empty() && !right.starts_with('\n') {
            snippet.push('\n');
        }
    }
    replace(ctx, id, text, range, &snippet);
}

// Intercept completion keys before TextEdit can insert a tab or a newline.
pub(super) fn keys(ui: &egui::Ui, id: egui::Id, text: &mut String) {
    let ctx = ui.ctx();
    if !ctx.memory(|m| m.has_focus(id)) {
        return;
    }
    let Some(mut s) = ctx.data(|d| d.get_temp::<Suggestions>(id)) else {
        return;
    };
    if s.dismissed || s.matches.is_empty() || s.target.end > text.len() {
        return;
    }
    let key = |k| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k));
    if key(egui::Key::Escape) {
        s.dismissed = true;
    } else if key(egui::Key::ArrowDown) {
        s.selected = (s.selected + 1) % s.matches.len();
    } else if key(egui::Key::ArrowUp) {
        s.selected = (s.selected + s.matches.len() - 1) % s.matches.len();
    } else if key(egui::Key::Tab) || key(egui::Key::Enter) {
        return complete(ctx, id, text, s.target, FUNCTIONS[s.matches[s.selected]]);
    } else {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(id, s));
}

pub(super) fn popup(ui: &egui::Ui, out: &egui::text_edit::TextEditOutput, text: &mut String) {
    let ctx = ui.ctx();
    let id = out.response.id;
    let mut s = ctx
        .data(|d| d.get_temp::<Suggestions>(id))
        .unwrap_or_default();
    let pointing = s
        .popup
        .is_some_and(|r| ctx.input(|i| i.pointer.hover_pos().is_some_and(|p| r.contains(p))));
    let candidate = out
        .cursor_range
        .or_else(|| out.state.cursor.char_range())
        .filter(|r| r.is_empty() && (out.response.has_focus() || pointing))
        .and_then(|r| Some((r.primary, target(text, r.primary.index)?)));
    let Some((cursor, (range, part))) = candidate else {
        ctx.data_mut(|d| d.remove::<Suggestions>(id));
        return;
    };
    if out.response.changed() || s.target != range {
        s.target = range;
        s.dismissed = false;
        s.selected = 0;
        let query = part.to_ascii_lowercase();
        s.matches = FUNCTIONS
            .iter()
            .enumerate()
            .filter_map(|(i, f)| f.name.contains(&query).then_some(i))
            .collect();
        s.matches
            .sort_by_key(|&i| (!FUNCTIONS[i].name.starts_with(&query), FUNCTIONS[i].name));
    }
    let caret = out
        .galley
        .pos_from_cursor(cursor)
        .translate(out.galley_pos.to_vec2());
    if s.matches.is_empty() || s.dismissed || !out.text_clip_rect.expand(3.).intersects(caret) {
        ctx.data_mut(|d| d.insert_temp(id, s));
        return;
    }
    ctx.memory_mut(|m| {
        m.set_focus_lock_filter(
            id,
            egui::EventFilter {
                escape: true,
                tab: true,
                vertical_arrows: true,
                horizontal_arrows: true,
            },
        )
    });
    let mut accepted = None;
    let width = (ctx.content_rect().width() - 42.).clamp(200., 365.);
    let popup = egui::Popup::new(id.with("completions"), ctx.clone(), caret, ui.layer_id())
        .width(width)
        .close_behavior(egui::PopupCloseBehavior::IgnoreClicks)
        .show(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 2.;
            egui::ScrollArea::vertical()
                .id_salt(id.with("matches"))
                .max_height(158.)
                .show(ui, |ui| {
                    for (i, &n) in s.matches.iter().enumerate() {
                        let f = FUNCTIONS[n];
                        let row = ui.add_sized(
                            vec2(width - 12., 23.),
                            egui::Button::selectable(
                                i == s.selected,
                                RichText::new(f.name).monospace(),
                            ),
                        );
                        if row.clicked() {
                            accepted = Some(f);
                        }
                        if i == s.selected
                            && (out.response.changed()
                                || ctx.input(|i| {
                                    i.key_down(egui::Key::ArrowDown)
                                        || i.key_down(egui::Key::ArrowUp)
                                }))
                        {
                            row.scroll_to_me(None);
                        }
                    }
                });
            ui.separator();
            let f = FUNCTIONS[s.matches[s.selected]];
            ui.add(
                egui::Label::new(
                    RichText::new(f.signature())
                        .monospace()
                        .small()
                        .color(theme::accent()),
                )
                .wrap(),
            );
            ui.add(egui::Label::new(RichText::new(f.description).small()).wrap());
        });
    s.popup = popup.map(|r| r.response.rect);
    if let Some(f) = accepted {
        complete(ctx, id, text, s.target, f);
    } else {
        ctx.data_mut(|d| d.insert_temp(id, s));
    }
}

#[test]
fn prefixes_follow_unicode_carets_and_ignore_literals() {
    for value in [
        "// doc.",
        "otherdoc.",
        "\"doc.a",
        "/* doc.",
        "'doc.",
        "x.doc.",
    ] {
        assert!(target(value, value.chars().count()).is_none(), "{value}");
    }
    let code = "let title = \"İçerik\";\nprint(doc.pa);";
    let i = code.find(");").unwrap();
    let (range, part) = target(code, code[..i].chars().count()).unwrap();
    assert_eq!(part, "pa");
    assert_eq!(&code[range], "doc.pa");
}

#[test]
fn keyboard_acceptance_dismissal_and_expression_context() {
    let ctx = egui::Context::default();
    let id = egui::Id::new("test editor");
    let mut buf = String::new();
    let frame = |buf: &mut String, events| {
        let _ = ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| code::editor(ui, id, buf));
            },
        );
    };
    let key = |key| egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    frame(&mut buf, vec![]);
    ctx.memory_mut(|m| m.request_focus(id));
    frame(&mut buf, vec![egui::Event::Text("doc.pag".into())]);
    frame(&mut buf, vec![key(egui::Key::Tab)]);
    assert_eq!(buf, "doc.page_count();");
    frame(
        &mut buf,
        vec![egui::Event::Text("\nprint(doc.has_f".into())],
    );
    frame(&mut buf, vec![key(egui::Key::ArrowDown)]);
    frame(&mut buf, vec![key(egui::Key::Enter)]);
    assert!(buf.ends_with("print(doc.has_forms()"), "{buf:?}");
    frame(&mut buf, vec![egui::Event::Text(");\ndoc.".into())]);
    frame(&mut buf, vec![key(egui::Key::Escape)]);
    frame(&mut buf, vec![key(egui::Key::Enter)]);
    assert!(buf.ends_with("doc.\n"), "{buf:?}");
}
