//! Search snippets use the same Unicode/whole-word matching as the PDF index.
use super::*;
mod scoped;
use scoped::Scope;
pub(super) use scoped::Search;
use std::ops::Range;

const LIMIT_NOTICE: &str = "Search limit reached · more matches may exist";

// Worker results are sorted by page. Check this once as each batch arrives,
// so even a search across many tabs needs no per-frame scan of the hits.
pub(super) fn hit_limit_reached<T>(hits: &[T], page: impl Fn(&T) -> usize) -> bool {
    hits.len() >= viewer::MAX_SEARCH_HITS
        || hits
            .windows(viewer::MAX_PAGE_SEARCH_HITS)
            .any(|w| page(&w[0]) == page(&w[w.len() - 1]))
}

#[derive(Default)]
struct Matches;
impl<'a> egui::cache::ComputerMut<(&'a str, &'a str, bool, bool), Vec<Range<usize>>> for Matches {
    fn compute(
        &mut self,
        (snippet, query, case_sensitive, whole_word): (&'a str, &'a str, bool, bool),
    ) -> Vec<Range<usize>> {
        PageText {
            text: snippet.into(),
            ..Default::default()
        }
        .find_ranges(
            query,
            viewer::SearchOptions {
                case_sensitive,
                whole_word,
            },
        )
    }
}

fn row(
    ui: &mut egui::Ui,
    hit: &SearchHit,
    query: &str,
    options: viewer::SearchOptions,
    selected: bool,
) -> egui::Response {
    draw_row(ui, hit.page, &hit.snippet, query, options, selected, None)
}

fn draw_row(
    ui: &mut egui::Ui,
    page: usize,
    snippet: &str,
    query: &str,
    options: viewer::SearchOptions,
    selected: bool,
    height: Option<f32>,
) -> egui::Response {
    // Avoid repeating Unicode matching on idle redraws of large result lists.
    let ranges = ui.ctx().memory_mut(|memory| {
        memory
            .caches
            .cache::<egui::cache::FrameCache<Vec<Range<usize>>, Matches>>()
            .get((snippet, query, options.case_sensitive, options.whole_word))
    });
    let mut job = egui::text::LayoutJob::default();
    job.append(
        &format!("Page {}\n", page + 1),
        0.,
        egui::TextFormat {
            font_id: ui::strong(ui, 11.5),
            color: theme::accent(),
            ..Default::default()
        },
    );
    let plain = egui::TextFormat {
        font_id: FontId::proportional(13.),
        color: theme::ink(),
        ..Default::default()
    };
    let marked = egui::TextFormat {
        font_id: ui::strong(ui, 13.),
        background: theme::accent_soft(),
        underline: Stroke::new(1., theme::accent()),
        ..plain.clone()
    };
    // Keep a match visible in the two-line cross-document preview, even
    // with wide glyphs and the navigation panel at minimum width.
    let mut cursor = if height.is_some()
        && let Some(first) = ranges.first()
    {
        snippet[..first.start]
            .char_indices()
            .rev()
            .nth(6)
            .map_or(0, |(i, _)| i)
    } else {
        0
    };
    let clipped_start = cursor > 0;
    if clipped_start {
        job.append("…", 0., plain.clone());
    }
    for range in ranges {
        if range.start < cursor {
            continue;
        }
        job.append(&snippet[cursor..range.start], 0., plain.clone());
        job.append(&snippet[range.clone()], 0., marked.clone());
        cursor = range.end;
    }
    job.append(&snippet[cursor..], 0., plain);
    job.wrap.max_width = (ui.available_width() - 16.).max(1.);
    if height.is_some() {
        job.wrap.max_rows = 3;
    }
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let (rect, response) = ui.allocate_exact_size(
        vec2(
            ui.available_width(),
            height.unwrap_or_else(|| (galley.size().y + 16.).max(ui::target_size(32.))),
        ),
        egui::Sense::click(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::Button,
            ui.is_enabled(),
            selected,
            format!("Page {}: {}", page + 1, snippet),
        )
    });
    let fill = if selected {
        theme::accent_soft()
    } else if response.hovered() {
        theme::hover()
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if response.has_focus() {
        Stroke::new(2., theme::accent())
    } else if selected {
        Stroke::new(1., theme::accent_line())
    } else {
        Stroke::NONE
    };
    ui.painter()
        .rect(rect, 8., fill, stroke, egui::StrokeKind::Inside);
    let elided = galley.elided;
    ui.painter()
        .galley(rect.min + vec2(8., 8.), galley, theme::ink());
    if height.is_some() && (elided || clipped_start) {
        response.on_hover_text(snippet)
    } else {
        response
    }
}

fn controls(ui: &mut egui::Ui, selected: Option<usize>, count: usize) -> Option<bool> {
    let mut step = None;
    ui.horizontal_wrapped(|ui| {
        let message = if let Some(n) = selected {
            format!("{} of {count}", n + 1)
        } else if count == 1 {
            "1 match".into()
        } else {
            format!("{count} matches")
        };
        ui.label(RichText::new(message).color(theme::muted()).size(12.0));
        for (back, icon, label, hint) in [
            (
                true,
                Icon::Left,
                "Previous match",
                "Previous match • Shift+Enter",
            ),
            (false, Icon::Right, "Next match", "Next match • Enter"),
        ] {
            if ui
                .add_enabled(
                    count > 0,
                    ActionButton::new(icon, label).compact().tooltip(hint),
                )
                .clicked()
            {
                step = Some(back);
            }
        }
    });
    step
}

impl Viewer {
    pub(super) fn search_sidebar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let multiple = self.tabs.len() > 1;
        let tab = &mut self.tabs[self.active];
        let state = &mut self.scoped_search;
        let mut scope = state.scope;
        if multiple || scope != Scope::Document {
            egui::ComboBox::from_id_salt("pdf_search_scope")
                .width(ui.available_width())
                .truncate()
                .selected_text(scope.label())
                .show_ui(ui, |ui| {
                    for choice in [Scope::Document, Scope::Group, Scope::All] {
                        ui.selectable_value(&mut scope, choice, choice.label());
                    }
                })
                .response
                .on_hover_text("Search in");
        }
        let across = scope != Scope::Document;
        let changed_scope = scope != state.scope;
        if changed_scope {
            if state.scope == Scope::Document {
                state.query.clone_from(&tab.query);
                state.options = tab.search_options;
                tab.jump_to_first_hit = false;
            } else if !across {
                tab.query = std::mem::take(&mut state.query);
                tab.search_options = state.options;
                state.reset();
            }
            state.scope = scope;
            self.focus_search = true;
        }
        let (query, options) = if across {
            (&mut state.query, &mut state.options)
        } else {
            (&mut tab.query, &mut tab.search_options)
        };
        let mut response = ui.add(
            egui::TextEdit::singleline(query)
                .id_salt("find_pdf_query")
                .hint_text(if across {
                    "Search…"
                } else {
                    "Find in document…"
                })
                .margin(egui::Margin {
                    left: 10,
                    right: if theme::comfortable() { 54 } else { 34 },
                    top: 7,
                    bottom: 7,
                })
                .min_size(vec2(0., ui::target_size(28.)))
                .vertical_align(egui::Align::Center)
                .desired_width(f32::INFINITY),
        );
        if !query.is_empty() {
            let clear_rect = Rect::from_center_size(
                pos2(
                    response.rect.right() - ui::target_size(24.) / 2. - 5.,
                    response.rect.center().y,
                ),
                vec2(ui::target_size(24.), ui::target_size(24.)),
            );
            let clear = ui
                .interact(clear_rect, response.id.with("clear"), egui::Sense::click())
                .on_hover_text("Clear search")
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            clear.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), "Clear search")
            });
            if clear.hovered() || clear.has_focus() {
                ui.painter().rect_filled(clear_rect, 4., theme::hover());
            }
            if clear.has_focus() {
                ui.painter().rect_stroke(
                    clear_rect,
                    4.,
                    Stroke::new(1., theme::accent()),
                    egui::StrokeKind::Inside,
                );
            }
            ui::draw_icon(
                ui.painter(),
                Rect::from_center_size(clear_rect.center(), vec2(12., 12.)),
                Icon::Close,
                theme::muted(),
            );
            if clear.clicked() {
                query.clear();
                response.mark_changed();
                response.request_focus();
            }
        }
        self.editor.text_editing |= response.has_focus();
        if self.focus_search {
            response.request_focus();
            self.focus_search = false;
        }
        let mut options_changed = false;
        ui.horizontal_wrapped(|ui| {
            options_changed |= ui
                .toggle_value(&mut options.case_sensitive, "Aa")
                .on_hover_text("Match case")
                .changed();
            options_changed |= ui
                .checkbox(&mut options.whole_word, "Whole words")
                .changed();
        });
        let changed = response.changed() || options_changed || changed_scope;
        let enter = if (response.has_focus() || response.lost_focus())
            && ui.input(|i| i.key_pressed(egui::Key::Enter))
        {
            response.request_focus();
            Some(ui.input(|i| i.modifiers.shift))
        } else {
            None
        };
        if across {
            if changed {
                state.restart();
            }
            if let Some((index, page, y)) = state.show(ui, &self.tabs, self.active, enter) {
                if index != self.active {
                    self.activate_shell_tab(index);
                }
                let target = &mut self.tabs[index];
                if let Some(view) = &mut target.xfa {
                    view.show_pdf_pages();
                }
                target.jump_to_first_hit = false;
                target.jump_to_match(page, y);
                ctx.request_repaint();
            }
            return;
        }
        if changed {
            if let Some(worker) = &tab.search_worker {
                worker.invalidate();
            }
            tab.search_dirty = true;
            tab.search_at = Some(std::time::Instant::now());
            tab.hits.clear();
            tab.hit = 0;
            tab.jump_to_first_hit = true;
            tab.search(&ctx);
        }
        let count = tab.hits.len();
        let step = controls(ui, (count > 0).then_some(tab.hit), count).or(enter);
        if let Some(back) = step {
            tab.select_hit(tab.hit + if back { count.saturating_sub(1) } else { 1 });
        }
        if !tab.index_done {
            ui.label(
                RichText::new(format!(
                    "Indexing {}/{} pages…",
                    tab.indexed,
                    tab.pages.len()
                ))
                .color(theme::muted())
                .size(11.0),
            );
        }
        if tab.searching || tab.search_dirty && !tab.query.is_empty() {
            ui.label(RichText::new("Searching…").color(theme::muted()).size(11.0));
        }
        if tab.search_limited {
            ui.label(
                RichText::new("Search is partial: this document reached the text index limit.")
                    .color(theme::muted())
                    .size(12.0),
            );
        } else if count > 0 && tab.hit_limit_reached {
            ui.small(LIMIT_NOTICE);
        }
        if !tab.query.is_empty()
            && tab.hits.is_empty()
            && tab.index_done
            && !tab.search_limited
            && !tab.searching
            && !tab.search_dirty
        {
            ui.label(
                RichText::new(
                    "No matches. If this is a scan, its words need to be recognized first.",
                )
                .color(theme::muted())
                .size(12.0),
            );
            if ui
                .add(ActionButton::new(Icon::Ocr, "Recognize Text…"))
                .clicked()
            {
                self.ocr_confirm = true;
            }
        }
        let mut chosen = None;
        let mut area = egui::ScrollArea::vertical().id_salt((tab.id, "search_results"));
        if changed {
            area = area.vertical_scroll_offset(0.);
        }
        if count > 32 {
            // Large single-document searches use the same compact, virtualized
            // previews. Keep every result reachable without laying them all out.
            let height = 69.;
            if step.is_some() {
                let top = tab.hit as f32 * (height + ui.spacing().item_spacing.y);
                area = area.vertical_scroll_offset((top - ui.available_height() * 0.33).max(0.));
            }
            area.show_rows(ui, height, count, |ui, visible| {
                for i in visible {
                    let hit = &tab.hits[i];
                    if draw_row(
                        ui,
                        hit.page,
                        &hit.snippet,
                        &tab.query,
                        tab.search_options,
                        i == tab.hit,
                        Some(height),
                    )
                    .clicked()
                    {
                        chosen = Some(i);
                    }
                }
            });
        } else {
            area.show(ui, |ui| {
                for (i, hit) in tab.hits.iter().enumerate() {
                    let response = row(ui, hit, &tab.query, tab.search_options, i == tab.hit);
                    if step.is_some() && i == tab.hit {
                        response.scroll_to_me(None);
                    }
                    if response.clicked() {
                        chosen = Some(i);
                    }
                }
            });
        }
        if let Some(index) = chosen {
            tab.select_hit(index);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::cache::ComputerMut;

    #[test]
    fn snippet_matches_follow_unicode_case_whitespace_and_whole_word_options() {
        let snippet = "İstanbul audit auditee AUDIT\n report";
        let mut matcher = Matches;
        let words =
            |ranges: Vec<Range<usize>>| ranges.into_iter().map(|r| &snippet[r]).collect::<Vec<_>>();
        assert_eq!(
            words(matcher.compute((snippet, "audit", false, true))),
            vec!["audit", "AUDIT"]
        );
        assert_eq!(
            words(matcher.compute((snippet, "audit", true, true))),
            vec!["audit"]
        );
        assert_eq!(
            words(matcher.compute((snippet, "i\u{307}stanbul", false, true))),
            vec!["İstanbul"]
        );
        assert_eq!(
            words(matcher.compute((snippet, "audit report", false, false))),
            vec!["AUDIT\n report"]
        );
        assert!(matcher.compute((snippet, "  ", false, false)).is_empty());
    }

    #[test]
    fn whole_word_snippets_do_not_turn_cut_context_into_extra_matches() {
        let cases = [
            (format!("bobcat {} CAT", "x".repeat(19)), "cat", "CAT"),
            (format!("CAT {} catapult", "x".repeat(45)), "cat", "CAT"),
            (format!("bob.cat {} .CAT", "x".repeat(18)), ".cat", ".CAT"),
            (
                format!("CAT. {} cat.erpillar", "x".repeat(44)),
                "cat.",
                "CAT.",
            ),
            (
                format!("préİstanbul {} İSTANBUL", "x".repeat(14)),
                "i\u{307}stanbul",
                "İSTANBUL",
            ),
            (
                format!("CAFE\u{301} {} cafe\u{301}teria", "x".repeat(43)),
                "cafe\u{301}",
                "CAFE\u{301}",
            ),
            (
                format!("preaudit report {} AUDIT\n \treport", "x".repeat(10)),
                "audit report",
                "AUDIT\n \treport",
            ),
            (
                format!("AUDIT\n \treport {} audit reportage", "x".repeat(36)),
                "audit report",
                "AUDIT\n \treport",
            ),
        ];
        let mut matcher = Matches;
        for (original, query, actual) in cases {
            let expected_start = original.find(actual).unwrap();
            let page = PageText {
                text: original,
                ..Default::default()
            };
            let hits = page.find_with(
                query,
                7,
                viewer::SearchOptions {
                    case_sensitive: false,
                    whole_word: true,
                },
            );
            assert_eq!(hits.len(), 1, "Only the original whole-word match is a hit");
            assert_eq!(hits[0].page, 7);
            assert_eq!(
                hits[0].range,
                expected_start..expected_start + actual.len(),
                "Snippet trimming must not alter navigation offsets"
            );
            assert_eq!(&page.text[hits[0].range.clone()], actual);
            let ranges = matcher.compute((&hits[0].snippet, query, false, true));
            assert_eq!(
                ranges.len(),
                1,
                "Cut context must not create extra highlights: {:?}",
                hits[0].snippet
            );
            assert_eq!(
                hits[0].snippet[ranges[0].clone()].to_lowercase(),
                actual
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .to_lowercase(),
                "The full genuine match survives Unicode and whitespace normalization"
            );
        }
    }

    #[test]
    fn result_heading_and_padding_are_part_of_the_click_target() {
        let ctx = egui::Context::default();
        let hit = SearchHit {
            page: 2,
            range: 0..5,
            rects: vec![],
            snippet: "Audit findings and follow-up".into(),
        };
        let mut rect = Rect::NOTHING;
        let mut clicked = false;
        let mut frame = |events| {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(240., 300.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let response = row(ui, &hit, "Audit", Default::default(), false);
                        rect = response.rect;
                        clicked = response.clicked();
                    });
                },
            );
            (rect, clicked)
        };
        let (rect, _) = frame(vec![]);
        for point in [rect.min + vec2(12., 12.), rect.max - vec2(3., 3.)] {
            for pressed in [true, false] {
                let (_, click) = frame(vec![
                    egui::Event::PointerMoved(point),
                    egui::Event::PointerButton {
                        pos: point,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]);
                if !pressed {
                    assert!(click, "entire row including heading/padding must activate");
                }
            }
        }
    }
}
