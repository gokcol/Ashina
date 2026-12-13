use super::*;

fn symbol(p: &egui::Painter, rect: Rect, mode: PageLayout, color: Color32) {
    use PageLayout::*;
    let c = rect.center();
    let s = rect.width() / 28.;
    let page = |x: f32, y: f32, w: f32, h: f32| {
        let r = Rect::from_center_size(c + vec2(x, y) * s, vec2(w, h) * s);
        p.rect(
            r,
            1.5,
            color.gamma_multiply(0.09),
            Stroke::new(1.35, color),
            egui::StrokeKind::Inside,
        );
    };
    match mode {
        Single => page(0., 0., 16., 22.),
        Continuous => {
            page(0., 0., 14., 15.);
            page(0., -11., 14., 3.);
            page(0., 11., 14., 3.);
        }
        Horizontal => {
            page(0., 0., 12., 17.);
            page(-11., 0., 5., 17.);
            page(11., 0., 5., 17.);
        }
        Facing => {
            page(-7., 0., 11., 17.);
            page(7., 0., 11., 17.);
        }
        Grid => {
            for x in [-6., 6.] {
                for y in [-6., 6.] {
                    page(x, y, 9., 10.);
                }
            }
        }
        Book => ui::draw_icon(p, rect, Icon::Read, color),
    }
}

impl Tab {
    /// A single footprint in the navigation bar, even in comfortable mode.
    pub(in crate::desktop) fn layout_picker(&mut self, ui: &mut egui::Ui) -> bool {
        use PageLayout::*;
        let (r, response) = ui.allocate_exact_size(
            vec2(ui::target_size(40.), ui::target_size(30.)),
            egui::Sense::click(),
        );
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Page layout")
        });
        if response.hovered() {
            ui.painter().rect_filled(r, 7., theme::accent_soft());
        }
        symbol(
            ui.painter(),
            Rect::from_center_size(r.center() - vec2(5., 0.), vec2(22., 22.)),
            self.page_layout,
            theme::ink(),
        );
        let c = r.center() + vec2(11., 0.);
        ui.painter().line(
            vec![c + vec2(-3., -1.5), c + vec2(0., 1.5), c + vec2(3., -1.5)],
            Stroke::new(1.5, theme::muted()),
        );
        let response =
            response.on_hover_text(format!("Page layout · {}", self.page_layout.label()));
        let mut zen = false;
        egui::Popup::from_toggle_button_response(&response)
            .align(egui::RectAlign::TOP_START)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(294.);
                ui.add_space(4.);
                ui.spacing_mut().item_spacing = vec2(6., 6.);
                ui::title(ui, "Page layout", 15.);
                for row in [[Continuous, Horizontal, Single], [Facing, Book, Grid]] {
                    ui.horizontal(|ui| {
                        for mode in row {
                            let selected = mode == self.page_layout;
                            let (rect, hit) =
                                ui.allocate_exact_size(vec2(94., 64.), egui::Sense::click());
                            hit.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::WidgetType::Button,
                                    true,
                                    mode.label(),
                                )
                            });
                            let accent = selected || hit.hovered();
                            let fg = if accent {
                                theme::accent()
                            } else {
                                theme::ink()
                            };
                            ui.painter().rect(
                                rect,
                                9.,
                                if selected {
                                    theme::accent_soft()
                                } else {
                                    theme::surface()
                                },
                                Stroke::new(
                                    if selected { 1.6 } else { 1. },
                                    if accent {
                                        theme::accent_line()
                                    } else {
                                        theme::line()
                                    },
                                ),
                                egui::StrokeKind::Inside,
                            );
                            symbol(
                                ui.painter(),
                                Rect::from_center_size(
                                    rect.center_top() + vec2(0., 21.),
                                    vec2(28., 28.),
                                ),
                                mode,
                                fg,
                            );
                            ui.painter().text(
                                rect.center_bottom() - vec2(0., 15.),
                                egui::Align2::CENTER_CENTER,
                                mode.label(),
                                FontId::proportional(12.),
                                fg,
                            );
                            if hit.clicked() {
                                self.choose_layout(mode);
                            }
                        }
                    });
                }
                ui.separator();
                match self.page_layout {
                    Book => {
                        if let Some(i) = ui::segmented(
                            ui,
                            &["Left to right", "Right to left"],
                            usize::from(self.reading_options.rtl),
                        ) {
                            self.reading_options.rtl = i == 1;
                            self.jump = Some((self.page, None));
                        }
                        if ui
                            .checkbox(&mut self.reading_options.cover, "Show cover separately")
                            .changed()
                        {
                            self.jump = Some((self.page, None));
                        }
                        ui.label(
                            RichText::new("Swipe, drag a page edge or use the arrow keys.")
                                .size(12.)
                                .color(theme::muted()),
                        );
                    }
                    Grid => {
                        ui.label("Pages on screen");
                        let counts = [1, 2, 4, 6, 8, 12, 16, 0];
                        for row in counts.chunks(4) {
                            ui.horizontal(|ui| {
                                for &n in row {
                                    let label = if n == 0 { "Auto".into() } else { n.to_string() };
                                    if ui
                                        .add_sized(
                                            [69., ui::target_size(29.)],
                                            egui::Button::new(label)
                                                .selected(self.reading_options.grid == n),
                                        )
                                        .clicked()
                                    {
                                        self.reading_options.grid = n;
                                        self.choose_layout(Grid);
                                    }
                                }
                            });
                        }
                        ui.label(
                            RichText::new(
                                "Double-click a page to enlarge it. Esc returns to the grid.",
                            )
                            .size(12.)
                            .color(theme::muted()),
                        );
                    }
                    _ => {}
                }
                if self.grid_return.is_some() && ui.button("Back to grid    Esc").clicked() {
                    self.return_to_grid();
                    ui.close();
                }
                ui.checkbox(
                    &mut self.reading_options.remember_layout,
                    "Remember layout for this PDF",
                )
                .on_hover_text("Keep your page position even when the layout resets.");
                if ui
                    .add(ActionButton::new(Icon::Zen, "Read in full screen"))
                    .clicked()
                {
                    zen = true;
                    ui.close();
                }
            });
        zen
    }
}
