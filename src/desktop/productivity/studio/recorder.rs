//! Capture committed document operations, never keystrokes, clipboard data or paths.
use super::*;
use crate::desktop::content::Edit;
use mypdf_milestone0::{
    annotations, compress::Level, header_footer as hf, pages::Operation, watermark::Mark,
};

pub(in crate::desktop) struct Recording {
    tab: u64,
    source: Arc<[u8]>,
    annotations: Vec<annotations::Annotation>,
    initial: u64,
    // Only the active prefix is played. Redo restores a step until the next edit.
    history: Vec<(u64, Step)>,
    pub(super) active: usize,
    skipped: usize,
}

fn script(code: impl Into<String>) -> Step {
    Step::Script { code: code.into() }
}

// Preserve order for permutations, even when consecutive runs can be collapsed.
fn range(pages: &[usize]) -> Option<String> {
    let mut result = Vec::new();
    let mut it = pages.iter().copied().peekable();
    while let Some(first) = it.next() {
        let mut last = first;
        while it.next_if_eq(&(last + 1)).is_some() {
            last += 1;
        }
        result.push(if first == last {
            (first + 1).to_string()
        } else {
            format!("{}-{}", first + 1, last + 1)
        });
        if result.len() > 256 {
            return None;
        }
    }
    let s = result.join(",");
    (!s.is_empty() && s.len() <= 8192).then_some(s)
}

pub(in crate::desktop) fn page_step(op: &Operation) -> Option<Step> {
    Some(match op {
        Operation::Rotate { pages, clockwise } => {
            let pages = range(pages)?;
            if pages.len() > 256 {
                script(format!("doc.rotate(\"{pages}\", {clockwise});"))
            } else {
                Step::Rotate {
                    pages,
                    clockwise: *clockwise,
                }
            }
        }
        Operation::Delete(p) => script(format!("doc.delete_pages(\"{}\");", range(p)?)),
        Operation::Reorder(p) => script(format!("doc.reorder_pages(\"{}\");", range(p)?)),
        Operation::ResetCrop(p) => script(format!("doc.reset_crop(\"{}\");", range(p)?)),
        Operation::InsertBlank { at, width, height }
            if [*width, *height] == mypdf_milestone0::pages::A4 =>
        {
            script(format!("doc.insert_blank({});", at + 1))
        }
        Operation::Resize {
            pages,
            width,
            height,
        } => script(format!(
            "doc.resize_pages(\"{}\", {width:?}, {height:?});",
            range(pages)?
        )),
        Operation::Crop {
            pages,
            margins: [top, right, bottom, left],
        } => script(format!(
            "doc.crop_pages(\"{}\", {top:?}, {right:?}, {bottom:?}, {left:?});",
            range(pages)?
        )),
        _ => return None,
    })
}

fn quoted(text: &str) -> Option<String> {
    if text.contains(char::is_control) {
        return None;
    }
    serde_json::to_string(text).ok()
}

pub(in crate::desktop) fn content_step(edit: &Edit, bytes: &[u8]) -> Option<Step> {
    Some(match edit {
        Edit::ReduceSize(prepared) => Step::Compress {
            quality: match prepared.level {
                Level::High => Quality::High,
                Level::Medium => Quality::Balanced,
                Level::Small => Quality::Small,
                Level::Smaller => Quality::Smaller,
                Level::Minimum => Quality::Minimum,
            },
        },
        Edit::RecognizeText(progress) => match &progress.pages {
            None => Step::Ocr,
            Some(p) => script(format!("doc.ocr_pages(\"{}\");", range(p)?)),
        },
        Edit::ClearForm => script("doc.clear_form();"),
        Edit::FlattenForm => script("doc.flatten_form();"),
        Edit::Flatten { dpi } if *dpi == 150. => script("doc.flatten_document();"),
        Edit::RemoveWatermarks => script("doc.remove_watermarks();"),
        Edit::RemoveHeaderFooter(kinds) if hf::Kind::ALL.iter().all(|k| kinds.contains(k)) => {
            script("doc.remove_headers_footers();")
        }
        Edit::HeaderFooter(stamp)
            if stamp.pages.is_none()
                && stamp.font.is_none()
                && !stamp.template.contains("{file}")
                && !stamp.template.contains("{date}") =>
        {
            match (stamp.kind, stamp.position) {
                (hf::Kind::PageNumber, hf::Position::BottomCenter)
                    if stamp.start == 1 && stamp.template == "{page} / {pages}" =>
                {
                    Step::PageNumbers
                }
                (hf::Kind::Text, hf::Position::TopCenter) => {
                    script(format!("doc.add_header({});", quoted(&stamp.template)?))
                }
                (hf::Kind::Text, hf::Position::BottomCenter) => {
                    script(format!("doc.add_footer({});", quoted(&stamp.template)?))
                }
                _ => return None,
            }
        }
        Edit::Watermark(w) if w.pages.is_none() && !w.behind && w.angle == 45. && w.size == 0. => {
            let Mark::Text {
                text, font: None, ..
            } = &w.mark
            else {
                return None;
            };
            Step::Watermark {
                text: text.clone(),
                percent: (w.opacity * 100.).round() as u8,
            }
        }
        Edit::Metadata(properties) => {
            let old = mypdf_milestone0::properties::read(bytes).ok()?.metadata;
            let mut changes = vec![];
            for (index, value) in properties.fields.iter().enumerate() {
                if *value == old.fields[index] {
                    continue;
                }
                if value.len() > 1024 {
                    return None;
                }
                let literal = quoted(value)?;
                changes.push(match index {
                    0 => Step::SetTitle {
                        text: value.clone(),
                    },
                    1 => Step::SetAuthor {
                        text: value.clone(),
                    },
                    2 => script(format!("doc.set_subject({literal});")),
                    3 => script(format!("doc.set_keywords({literal});")),
                    _ => return None,
                });
            }
            if changes.len() <= 1 {
                return changes.pop();
            }
            script(
                changes
                    .iter()
                    .map(Step::source)
                    .collect::<Vec<_>>()
                    .join("\n"),
            )
        }
        _ => return None,
    })
}

impl State {
    pub(in crate::desktop) fn recording(&self) -> bool {
        self.record.is_some()
    }
    pub(in crate::desktop) fn recording_tab(&self, tab: u64) -> bool {
        self.record.as_ref().is_some_and(|r| r.tab == tab)
    }
    pub(in crate::desktop) fn record_history(&mut self, tab: u64, revision: u64, redo: bool) {
        let Some(r) = self.record.as_mut().filter(|r| r.tab == tab) else {
            return;
        };
        if redo {
            // The history window can advance several recorded steps at once.
            if let Some(index) = r.history.iter().position(|(rev, _)| *rev == revision) {
                r.active = index + 1;
            }
        } else {
            while r.active > 0 && r.history[r.active - 1].0 > revision {
                r.active -= 1;
            }
        }
    }
    pub(in crate::desktop) fn record_commit(
        &mut self,
        tab: u64,
        revision: u64,
        step: Option<Step>,
    ) {
        let Some(r) = self.record.as_mut().filter(|r| r.tab == tab) else {
            return;
        };
        r.history.truncate(r.active);
        if let Some(step) = step
            && r.active < MAX_STEPS
        {
            let flow = Flow {
                version: 1,
                name: "Recording".into(),
                steps: r
                    .history
                    .iter()
                    .map(|(_, s)| s.clone())
                    .chain([step.clone()])
                    .collect(),
            };
            if flow.validate().is_ok() {
                r.history.push((revision, step));
                r.active += 1;
                return;
            }
        }
        r.skipped += 1;
    }
}

impl Viewer {
    pub(in crate::desktop) fn recorder_bar(&mut self, ctx: &egui::Context) {
        let Some(r) = &self.productivity.record else {
            return;
        };
        let active =
            !self.home.visible && self.tabs.get(self.active).is_some_and(|t| t.id == r.tab);
        let busy = self.organizer.busy
            || self.content.busy
            || self.workflow_owns_input()
            || self.signature_busy;
        let mut stop = false;
        egui::TopBottomPanel::bottom("recording")
            .frame(
                egui::Frame::new()
                    .fill(theme::accent_soft())
                    .inner_margin(egui::Margin::symmetric(12, 3)),
            )
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(theme::danger(), "●");
                    ui.strong(if active { "Recording" } else { "Paused · return to the original tab" });
                    ui.label(format!("{} / {MAX_STEPS} steps", r.active));
                    if r.skipped > 0 {
                        ui.label(format!("{} skipped", r.skipped));
                    }
                    stop = ui.add_enabled(!busy, ActionButton::new(Icon::Square, "Stop recording")).clicked();
                    let hint = if active { "Edits apply to this PDF." } else { "Edits here won’t be recorded." };
                    ui.weak(hint).on_hover_text(concat!(
                        "Records supported page changes, properties, marks, OCR, compression and form cleanup. ",
                        "Document text edits, field input, signatures, external files and passwords are excluded."
                    ));
                });
            });
        if stop {
            self.productivity_action("record_workflow", ctx);
        }
    }

    pub(in super::super) fn toggle_recording(&mut self, ctx: &egui::Context) {
        if let Some(mut r) = self.productivity.record.take() {
            if r.active == 0 {
                self.status = Some((
                    "Recording stopped. No supported actions were captured.".into(),
                    true,
                ));
                return;
            }
            r.history.truncate(r.active);
            let state = &mut self.productivity;
            state.panel = Some(Panel::Automations);
            state.source = None;
            state.studio.start(false);
            state.clear_result();
            let name = state
                .studio
                .library
                .catalog
                .unique_name("Recorded workflow");
            let steps = r.history.into_iter().map(|(_, s)| s).collect();
            state.studio.begin(
                Flow {
                    version: 1,
                    name,
                    steps,
                },
                None,
            );
            state.studio.screen = Screen::Recorded;
            state.studio.current = "Before recording".into();
            if r.skipped > 0 {
                state
                    .studio
                    .current
                    .push_str(&format!(" · {} skipped", r.skipped));
            }
            if state.studio.flow.steps.iter().any(|s| {
                matches!(s, Step::Watermark { .. } | Step::PageNumbers)
                    || matches!(s, Step::Script { code } if
                        code.starts_with("doc.add_header(") || code.starts_with("doc.add_footer("))
            }) {
                state.studio.current.push_str(" · Marks use script styles");
            }
            state.job(ctx, "Preparing the original snapshot…", move |cancel| {
                cancel.check()?;
                let bytes = if r.initial == 0 {
                    r.source.to_vec()
                } else {
                    annotations::export(&r.source, &r.annotations)?
                };
                Ok(Event::Snapshot(Ok(bytes)))
            });
            return;
        }
        if let Some(tab) = self.tabs.get(self.active).filter(|_| !self.home.visible)
            && !tab.signed
            && tab.signed_original.is_none()
            && tab.protection.is_none()
            && tab.locked.is_none()
            && let Some(s) = tab.session.as_ref().filter(|s| s.editable)
        {
            self.productivity.record = Some(Recording {
                tab: tab.id,
                source: s.source.clone(),
                annotations: s.annotations.clone(),
                initial: s.revision(),
                history: vec![],
                active: 0,
                skipped: 0,
            });
        } else {
            self.status = Some((
                "Open an editable, unsigned, unencrypted PDF to record a workflow.".into(),
                true,
            ));
        }
    }
}
