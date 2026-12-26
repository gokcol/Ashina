//! A read-only, tab-local alternative to a dynamic XFA placeholder page.
use super::*;
use mypdf_milestone0::forms::xfa::{Item, Preview};

pub(super) struct View {
    preview: Preview,
    reflow: bool,
}
impl View {
    pub(super) fn new(preview: Preview) -> Self {
        let reflow = preview.dynamic && !preview.items.is_empty();
        Self { preview, reflow }
    }

    pub(super) fn show_pdf_pages(&mut self) {
        self.reflow = false;
    }

    fn bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.strong(if self.preview.dynamic {
                "Dynamic XFA"
            } else {
                "XFA"
            });
            ui.label("View only");
            if !self.preview.items.is_empty() {
                ui.separator();
                ui.selectable_value(&mut self.reflow, false, "PDF pages");
                ui.selectable_value(&mut self.reflow, true, "Text view");
            }
            if self.reflow {
                ui.weak("For printing, use an XFA reader.");
            } else if self.preview.items.is_empty()
                && (self.preview.dynamic || self.preview.partial)
            {
                ui.label(
                    "Layout unavailable. Open in desktop Acrobat Reader to see the full form.",
                );
            }
        });
    }

    fn contents(&self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new("Form preview").size(21.).strong());
        ui.add_space(6.);
        if self.preview.partial {
            ui::callout(
                ui,
                ui::Tone::Warning,
                "Partial preview. Scripts and calculations are inactive. Some answers or sections may be missing.",
            );
        } else {
            ui.weak(
                "Text and saved values in template order. Layout may differ from the original.",
            );
        }
        ui.add_space(12.);
        for item in &self.preview.items {
            match item {
                Item::Text { text, heading } => {
                    if *heading {
                        ui.add_space(6.);
                        ui.label(egui::RichText::new(text).size(17.).strong());
                    } else {
                        ui.add(egui::Label::new(text).wrap());
                    }
                }
                Item::Field { label, value } => {
                    ui.separator();
                    ui.add(
                        egui::Label::new(egui::RichText::new(label).color(theme::muted())).wrap(),
                    );
                    if value.is_empty() {
                        ui.weak("—");
                    } else {
                        ui.add(egui::Label::new(egui::RichText::new(value).strong()).wrap());
                    }
                }
            }
            ui.add_space(6.);
        }
    }
}

impl Viewer {
    pub(super) fn xfa_forms_mode(&self) -> bool {
        self.editor.mode == editing::Mode::Forms
            && self.tabs.get(self.active).is_some_and(|t| t.xfa.is_some())
    }

    pub(super) fn xfa_bar(&mut self, ctx: &egui::Context) -> bool {
        if !matches!(self.editor.mode, editing::Mode::Read | editing::Mode::Forms) {
            return false;
        }
        let Some(view) = self.tabs.get_mut(self.active).and_then(|t| t.xfa.as_mut()) else {
            return false;
        };
        egui::TopBottomPanel::top("xfa_bar")
            .frame(
                egui::Frame::new()
                    .fill(theme::surface())
                    .inner_margin(egui::Margin::symmetric(16, 6)),
            )
            .show(ctx, |ui| view.bar(ui));
        true
    }

    pub(super) fn xfa_text_view(&self) -> Option<(u64, &View)> {
        if !matches!(self.editor.mode, editing::Mode::Read | editing::Mode::Forms) {
            return None;
        }
        let tab = self.tabs.get(self.active)?;
        Some((tab.id, tab.xfa.as_ref().filter(|v| v.reflow)?))
    }

    pub(super) fn show_xfa(&self, ctx: &egui::Context) -> bool {
        let Some((id, view)) = self.xfa_text_view() else {
            return false;
        };
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::canvas()).inner_margin(12.))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("xfa_preview", id))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            ui.set_max_width(ui.available_width().min(780.));
                            egui::Frame::new()
                                .fill(theme::paper())
                                .corner_radius(10)
                                .inner_margin(24.)
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.with_layout(
                                        egui::Layout::top_down(egui::Align::Min),
                                        |ui| view.contents(ui),
                                    );
                                });
                        });
                    });
            });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::App;
    use lopdf::{Document, Object, Stream, dictionary};
    use mypdf_milestone0::{content, convert};
    use std::time::{Duration, Instant};

    #[test]
    fn dynamic_opens_in_read_mode_and_can_switch_back_to_original() {
        let mut doc = Document::load_mem(&convert::blank(420., 600.).unwrap()).unwrap();
        let xml=br#"<xdp><template><subform name="record"><field name="City"/></subform></template><datasets><data><record><City>Lisbon</City></record></data></datasets></xdp>"#;
        let packet = doc.add_object(Stream::new(dictionary! {}, xml.to_vec()));
        let form = doc.add_object(dictionary! {"Fields"=>Object::Array(vec![]), "XFA"=>packet});
        doc.catalog_mut().unwrap().set("AcroForm", form);
        let pdf = content::serialize(&mut doc).unwrap();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("Dynamic XFA.pdf");
        std::fs::write(&file, &pdf).unwrap();
        app.open(file.clone(), &ctx);
        let frame = |app: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1120., 790.))),
                    events,
                    ..Default::default()
                },
                |ctx| app.update(ctx, &mut eframe::Frame::_new_kittest()),
            )
        };
        let deadline = Instant::now() + Duration::from_secs(15);
        while app.tabs[0].xfa.is_none() {
            assert!(Instant::now() < deadline, "{:?}", app.status);
            frame(&mut app, vec![]);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(app.tabs[0].xfa.as_ref().unwrap().reflow);
        let nodes = frame(&mut app, vec![])
            .platform_output
            .accesskit_update
            .unwrap()
            .nodes;
        assert!(
            nodes
                .iter()
                .any(|(_, n)| n.label() == Some("Lisbon") || n.value() == Some("Lisbon"))
        );
        let button = nodes
            .iter()
            .find_map(|(_, n)| {
                if n.label() == Some("PDF pages") {
                    n.bounds()
                } else {
                    None
                }
            })
            .unwrap();
        let pos = pos2(
            ((button.x0 + button.x1) / 2.) as f32,
            ((button.y0 + button.y1) / 2.) as f32,
        );
        for pressed in [true, false] {
            frame(
                &mut app,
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
        assert!(!app.tabs[0].xfa.as_ref().unwrap().reflow);
        app.editor.mode = editing::Mode::Forms;
        let nodes = frame(&mut app, vec![])
            .platform_output
            .accesskit_update
            .unwrap()
            .nodes;
        assert!(nodes.iter().any(|(_, n)| n.label() == Some("Text view")));
        assert!(
            !nodes
                .iter()
                .any(|(_, n)| n.label() == Some("Detect fields"))
        );
        let session = app.tabs[0].session.as_ref().unwrap();
        assert!(!session.editable && !session.dirty());
        assert_eq!(session.source.as_ref(), pdf);
        assert_eq!(std::fs::read(file).unwrap(), pdf);
    }
}
