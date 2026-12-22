//! Paint only from the Performance panel's snapshots. Keep no tabs, file
//! names or textures in chart history and request no extra repaints.
use super::*;
use diagnostics::{INTERVAL, amount};
use std::f32::consts::{FRAC_PI_2, TAU};

pub(super) fn pdf_color() -> Color32 {
    if theme::is_dark() {
        Color32::from_rgb(104, 172, 255)
    } else {
        Color32::from_rgb(37, 115, 229)
    }
}

pub(super) fn shared_color() -> Color32 {
    if theme::is_dark() {
        Color32::from_rgb(185, 158, 255)
    } else {
        Color32::from_rgb(131, 97, 213)
    }
}

pub(super) fn parts() -> [Color32; 3] {
    [
        pdf_color(),
        theme::warning(),
        if theme::is_dark() {
            Color32::from_rgb(78, 207, 182)
        } else {
            Color32::from_rgb(16, 164, 143)
        },
    ]
}

pub(super) fn dot(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(8., 8.), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 4., color);
}

pub(super) fn percent(value: u64, total: u64) -> String {
    if total == 0 || value > total {
        return "—".into();
    }
    let p = value as f64 / total as f64 * 100.;
    match p {
        _ if value > 0 && p < 1. => "<1%".into(),
        _ if value < total && p > 99. => ">99%".into(),
        _ => format!("{p:.0}%"),
    }
}

pub(super) fn ring(ui: &mut egui::Ui, pdf: u64, total: Option<u64>) {
    let (rect, response) = ui.allocate_exact_size(vec2(88., 88.), egui::Sense::hover());
    let center = rect.center();
    let painter = ui.painter();
    let radius = 38.;
    let total = total.filter(|&n| n > 0 && pdf <= n);
    if let Some(bytes) = total {
        let split = TAU * (pdf as f64 / bytes as f64) as f32;
        for (start, end, color) in [(0., split, pdf_color()), (split, TAU, shared_color())] {
            let steps = ((end - start) * radius / 2.).ceil() as usize;
            if steps == 0 {
                continue;
            }
            let points = (0..=steps)
                .map(|i| {
                    let angle = start + (end - start) * (i as f32 / steps as f32) - FRAC_PI_2;
                    center + egui::Vec2::angled(angle) * radius
                })
                .collect();
            painter.add(egui::Shape::line(points, Stroke::new(11., color)));
        }
    } else {
        painter.circle_stroke(center, radius, Stroke::new(11., theme::track()));
    }
    let label = percent(pdf, total.unwrap_or(0));
    painter.text(
        center - vec2(0., 6.),
        egui::Align2::CENTER_CENTER,
        &label,
        ui::bold(ui, 18.),
        theme::ink(),
    );
    painter.text(
        center + vec2(0., 11.),
        egui::Align2::CENTER_CENTER,
        "PDFs",
        FontId::proportional(11.),
        theme::muted(),
    );
    let description = total.map_or_else(
        || "PDF share unavailable".into(),
        |n| format!("Open PDFs {label} · Shared & other {}", percent(n - pdf, n)),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Image, true, &description));
    response.on_hover_text(description);
}

pub(super) fn stacked_bar(ui: &mut egui::Ui, width: f32, values: [usize; 3], largest: usize) {
    let (rect, _) = ui.allocate_exact_size(vec2(width.max(1.), 8.), egui::Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    ui.painter().rect_filled(rect, 3., theme::track());
    let mut end = 0;
    for (bytes, color) in values.into_iter().zip(parts()) {
        let fraction = |n: usize| rect.width() * (n as f32 / largest.max(1) as f32);
        let left = rect.left() + fraction(end);
        end += bytes;
        let right = rect.left() + fraction(end);
        if right > left {
            ui.painter().rect_filled(
                Rect::from_x_y_ranges(left..=right, rect.y_range()),
                1.,
                color,
            );
        }
    }
}

const WINDOW: Duration = Duration::from_secs(300);
const LIMIT: usize = (WINDOW.as_secs() / INTERVAL.as_secs()) as usize + 1;

#[derive(Default)]
pub(super) struct History {
    points: std::collections::VecDeque<(Instant, Option<u64>)>,
}

impl History {
    pub(super) fn push(&mut self, now: Instant, bytes: Option<u64>) {
        while self.points.len() >= LIMIT
            || self
                .points
                .front()
                .is_some_and(|(time, _)| now.duration_since(*time) > WINDOW)
        {
            self.points.pop_front();
        }
        self.points.push_back((now, bytes));
    }

    fn bounds(&self) -> Option<(u64, u64)> {
        let mut values = self.points.iter().filter_map(|(_, value)| *value);
        let first = values.next()?;
        Some(values.fold((first, first), |(low, high), value| {
            (low.min(value), high.max(value))
        }))
    }

    pub(super) fn plot(&self, ui: &mut egui::Ui) {
        let interactive = self.points.len() > 1;
        let sense = if interactive {
            egui::Sense::click_and_drag()
        } else {
            egui::Sense::hover()
        };
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 88.), sense);
        let painter = ui.painter();
        let font = FontId::proportional(11.);
        let label = |pos, align, text: &str| {
            painter.text(pos, align, text, font.clone(), theme::muted());
        };
        painter.text(
            rect.left_top(),
            egui::Align2::LEFT_TOP,
            "Memory trend",
            ui::strong(ui, 13.),
            theme::ink(),
        );
        let Some(&(now, _)) = self.points.back() else {
            return;
        };
        let Some((min, max)) = self.bounds() else {
            label(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Memory reading unavailable",
            );
            return;
        };
        // Give a steady process a stable scale. A small change should not
        // appear to occupy the entire height of the graph.
        let pad = (max as f64 * 0.05).max(524288.);
        let low = (min as f64 - pad).max(0.);
        let high = max as f64 + pad;
        let span = now.duration_since(self.points[0].0).max(INTERVAL);
        let graph = Rect::from_min_max(rect.min + vec2(1., 25.), rect.max - vec2(5., 20.));
        for y in [graph.top(), graph.bottom()] {
            painter.hline(graph.x_range(), y, Stroke::new(1., theme::line()));
        }
        let color = pdf_color();
        let mut last = None;
        let mut nearest = None;
        let cursor = if interactive {
            painter.hline(
                graph.x_range(),
                graph.center().y,
                Stroke::new(1., theme::line()),
            );
            response
                .clone()
                .on_hover_cursor(egui::CursorIcon::Crosshair);
            response
                .hover_pos()
                .or_else(|| response.interact_pointer_pos())
        } else {
            label(graph.center(), egui::Align2::CENTER_CENTER, "First reading");
            None
        };
        let mut fill = egui::Mesh::default();
        let mut lines = Vec::new();
        for &(time, bytes) in &self.points {
            let Some(bytes) = bytes else {
                last = None;
                continue;
            };
            let age = now.duration_since(time);
            let x = graph.right() - graph.width() * (age.as_secs_f32() / span.as_secs_f32());
            let y = graph.bottom() - graph.height() * ((bytes as f64 - low) / (high - low)) as f32;
            let point = pos2(x, y);
            if let Some((previous, from)) = last
                && time.duration_since(previous) <= INTERVAL * 2
            {
                let index = fill.vertices.len() as u32;
                for p in [from, point] {
                    fill.colored_vertex(p, color.gamma_multiply(0.20));
                    fill.colored_vertex(pos2(p.x, graph.bottom()), color.gamma_multiply(0.02));
                }
                fill.add_triangle(index, index + 1, index + 2);
                fill.add_triangle(index + 1, index + 2, index + 3);
                lines.push(egui::Shape::line_segment(
                    [from, point],
                    Stroke::new(2., color),
                ));
            }
            last = Some((time, point));
            lines.push(egui::Shape::circle_filled(point, 2.3, color));
            let distance = (cursor.map_or(graph.right(), |p| p.x) - x).abs();
            if nearest.is_none_or(|(d, _, _, _)| distance < d) {
                nearest = Some((distance, point, age, bytes));
            }
        }
        if !fill.is_empty() {
            painter.add(fill);
        }
        painter.extend(lines);
        if let Some((_, point, age, bytes)) = nearest {
            let caption = if cursor.is_some() {
                painter.vline(
                    point.x,
                    graph.y_range(),
                    Stroke::new(1., color.gamma_multiply(0.5)),
                );
                label(
                    rect.right_bottom(),
                    egui::Align2::RIGHT_BOTTOM,
                    &elapsed(age),
                );
                amount(bytes)
            } else {
                let end_label = if self.points.back().is_some_and(|(_, v)| v.is_none()) {
                    "Latest unavailable"
                } else {
                    "Latest"
                };
                label(rect.right_bottom(), egui::Align2::RIGHT_BOTTOM, end_label);
                format!("Peak {}", amount(max))
            };
            painter.circle_filled(point, 5., theme::home_card());
            painter.circle_filled(point, 3.5, color);
            label(rect.right_top(), egui::Align2::RIGHT_TOP, &caption);
        }
        if interactive && cursor.is_none() {
            label(
                rect.left_bottom(),
                egui::Align2::LEFT_BOTTOM,
                &elapsed(span),
            );
        }
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Image,
                true,
                format!("Memory trend, low {}, peak {}", amount(min), amount(max)),
            )
        });
    }
}

fn elapsed(age: Duration) -> String {
    match age.as_secs() {
        0 => "Latest".into(),
        n @ 1..60 => format!("{n}s ago"),
        n if n.is_multiple_of(60) => format!("{}m ago", n / 60),
        n => format!("{}m {:02}s ago", n / 60, n % 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chart_percentages_distinguish_small_shares_and_unavailable_totals() {
        assert_eq!(percent(0, 0), "—");
        assert_eq!(percent(11, 10), "—");
        assert_eq!(percent(0, 1000), "0%");
        assert_eq!(percent(1, 1000), "<1%");
        assert_eq!(percent(450, 1000), "45%");
        assert_eq!(percent(999, 1000), ">99%");
        assert_eq!(percent(1000, 1000), "100%");
    }

    #[test]
    fn memory_chart_expires_old_points_and_bounds_frequent_tab_changes() {
        let start = Instant::now();
        let mut history = History::default();
        for i in 0..=20 {
            history.push(start + INTERVAL * i, Some(u64::from(i)));
        }
        assert_eq!(history.points.len(), 21);
        assert_eq!(history.bounds(), Some((0, 20)));
        history.push(start + WINDOW * 3, Some(23));
        assert_eq!(history.points.len(), 1);
        assert_eq!(history.bounds(), Some((23, 23)));
        for i in 1..=100 {
            history.push(start + WINDOW * 3 + Duration::from_secs(i), Some(i));
        }
        assert_eq!(history.points.len(), 21);
        assert_eq!(history.bounds(), Some((80, 100)));
    }

    #[test]
    fn memory_chart_leaves_gaps_for_missing_readings_and_long_pauses() {
        let mut history = History::default();
        let start = Instant::now();
        history.push(start, None);
        assert_eq!(history.bounds(), None);
        for (i, value) in [
            (1, Some(100)),
            (2, None),
            (3, Some(110)),
            (7, Some(95)),
            (8, Some(98)),
        ] {
            history.push(start + INTERVAL * i, value);
        }
        assert_eq!(history.bounds(), Some((95, 110)));
        let ctx = egui::Context::default();
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| history.plot(ui));
        });
        // Only the final two samples should be connected.
        let segments = output.shapes.iter().filter(|s| {
            matches!(s.shape, egui::Shape::LineSegment { stroke, .. } if stroke.color == pdf_color())
        }).count();
        assert_eq!(segments, 1);
    }
}
