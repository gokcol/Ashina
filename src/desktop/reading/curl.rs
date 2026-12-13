//! A diagonal fold rolling across the sheet. Sample both faces at the same
//! tangent, so they meet even when the radius is smaller than one pixel.
use super::{Leaf, Turn};
use eframe::egui::{self, Color32, Mesh, Painter, Rect, epaint::Vertex, pos2, vec2};
use std::f32::consts::{FRAC_PI_2, PI};

const ROWS: u32 = 18;
const ARC: u32 = 16;

struct Fold {
    paper: Rect,
    right: bool,
    axis: f32,
    slope: f32,
    radius: f32,
    lift: f32,
}

impl Fold {
    fn new(paper: Rect, right: bool, progress: f32) -> Self {
        let lift = (PI * progress).sin().max(0.);
        let axis = (1. - progress) * paper.width();
        // The bottom corner leads. Shrink the curl near the binding so the
        // inner edge never leaves the spine, including on landscape paper.
        let slope = (0.4 * paper.width() * lift)
            .min(axis * 0.64)
            .min(0.32 * paper.height())
            / paper.height();
        let radius = (0.135 * paper.width().min(paper.height()) * lift).min(0.38 * axis);
        Self {
            paper,
            right,
            axis,
            slope,
            radius,
            lift,
        }
    }
    fn point(&self, v: f32, step: i32) -> (egui::Pos2, f32, f32) {
        let w = self.paper.width();
        let h = self.paper.height();
        let y = v * h;
        let center = self.axis + (0.5 * h - y) * self.slope;
        let arc = self.radius * FRAC_PI_2;
        let d = if step < -(ARC as i32) {
            -center
        } else if step > ARC as i32 {
            w - center
        } else {
            (arc * step as f32 / ARC as f32).clamp(-center, w - center)
        };
        let phase = if self.radius > 0. {
            (d / self.radius).clamp(-FRAC_PI_2, FRAC_PI_2)
        } else {
            0.
        };
        // Unrolled paper lies flat before the cylinder, follows a semicircle
        // through its crest, then runs in the opposite direction on the back.
        let projected = if d.abs() >= arc {
            -d.abs()
        } else {
            self.radius * phase.cos() - arc
        };
        let travel = (projected - d) / (1. + self.slope.powi(2));
        let x = center + d + travel;
        let screen_x = if self.right {
            self.paper.left() + x
        } else {
            self.paper.right() - x
        };
        let screen_y = self.paper.top() + y + travel * self.slope * (0.18 + 0.82 * v);
        (
            pos2(screen_x, screen_y),
            ((center + d) / w).clamp(0., 1.),
            phase.cos().max(0.),
        )
    }
    fn face(&self, leaf: Option<&Leaf>, reverse: bool) -> Mesh {
        let mut mesh = Mesh::default();
        if let Some(leaf) = leaf {
            mesh.texture_id = leaf.texture.id();
        }
        for row in 0..=ROWS {
            let v = row as f32 / ROWS as f32;
            for column in 0..=ARC + 1 {
                let step = if reverse {
                    column as i32
                } else {
                    column as i32 - ARC as i32 - 1
                };
                let (pos, u, curve) = self.point(v, step);
                let shade = if reverse {
                    255. - self.lift * (22. * (1. - curve).powi(2) + 64. * curve.powi(5))
                } else {
                    255. - 75. * curve.powi(2)
                };
                let uv = if leaf.is_some() {
                    pos2(if self.right != reverse { u } else { 1. - u }, v)
                } else {
                    egui::epaint::WHITE_UV
                };
                let n = mesh.vertices.len() as u32;
                mesh.vertices.push(Vertex {
                    pos,
                    uv,
                    color: Color32::from_gray(shade as u8),
                });
                if row > 0 && column > 0 {
                    let above = n - ARC - 2;
                    mesh.indices
                        .extend([above - 1, above, n, n, n - 1, above - 1]);
                }
            }
        }
        mesh
    }

    // Gradient strips hug the two moving edges instead of a fixed rectangular
    // drop shadow. Draw the tip shadow over the front but below the reverse.
    fn shadow(&self, p: &Painter, outer: bool) {
        let mut mesh = Mesh::default();
        for row in 0..=ROWS {
            let v = row as f32 / ROWS as f32;
            let (crest, _, _) = self.point(v, 0);
            let (tip, u, _) = self.point(v, ARC as i32 + 1);
            let pos = if outer { tip } else { crest };
            let width = if outer {
                (tip.x - crest.x).abs()
            } else {
                (1. - u) * self.paper.width()
            };
            let alpha = self.lift * (width / 20.).clamp(0., 1.);
            let dir = if self.right != outer { 1. } else { -1. };
            let extent = self.radius * if outer { 0.78 } else { 0.58 };
            for col in 0..=6 {
                let s = col as f32 / 6.;
                let n = mesh.vertices.len() as u32;
                mesh.colored_vertex(
                    pos + vec2(dir * s * extent, 0.),
                    Color32::from_black_alpha((alpha * 85. * (1. - s).powi(2)) as u8),
                );
                if row > 0 && col > 0 {
                    mesh.indices.extend([n - 8, n - 7, n, n, n - 1, n - 8]);
                }
            }
        }
        p.add(egui::Shape::mesh(mesh));
    }
}
pub(super) fn paint(p: &Painter, turn: &Turn, back: Option<&Leaf>, t: f32) {
    let mut rect = turn.front.rect;
    if let Some(back) = back {
        // The two sides can have different crop boxes or page sizes.
        let end = back.rect.translate(vec2(
            if turn.right {
                back.rect.width()
            } else {
                -back.rect.width()
            },
            0.,
        ));
        rect = Rect::from_min_max(rect.min.lerp(end.min, t), rect.max.lerp(end.max, t));
    }
    let fold = Fold::new(rect, turn.right, t);
    let mut clip = p.clip_rect();
    if turn.back.is_none() {
        // Single and strip have no facing page. The rolled sheet disappears
        // behind its inner edge, without drawing over the neighbouring page.
        if turn.right {
            clip.min.x = clip.min.x.max(rect.left());
        } else {
            clip.max.x = clip.max.x.min(rect.right());
        }
    }
    let p = p.with_clip_rect(clip);
    fold.shadow(&p, false);
    p.add(egui::Shape::mesh(fold.face(Some(&turn.front), false)));
    fold.shadow(&p, true);
    p.add(egui::Shape::mesh(fold.face(back, true)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_directions_share_a_seam_and_keep_the_spine_fixed() {
        for dimensions in [vec2(440., 620.), vec2(900., 310.), vec2(220., 800.)] {
            let r = Rect::from_min_size(pos2(13., 25.), dimensions);
            for frame in 0..=60 {
                let t = frame as f32 / 60.;
                let right = Fold::new(r, true, t);
                let left = Fold::new(r, false, t);
                let a = right.face(None, false);
                let b = right.face(None, true);
                for row in 0..=ROWS {
                    let v = row as f32 / ROWS as f32;
                    let i = (row * (ARC + 2)) as usize;
                    assert_eq!(a.vertices[i + ARC as usize + 1].pos, b.vertices[i].pos);
                    assert!((a.vertices[i].pos.x - r.left()).abs() < 0.001);
                    for step in [-(ARC as i32) - 1, 0, ARC as i32 + 1] {
                        let (p, u, _) = right.point(v, step);
                        let (q, _, _) = left.point(v, step);
                        assert!((0.0..=1.).contains(&u));
                        assert!((p.x + q.x - 2. * r.center().x).abs() < 0.001);
                        assert_eq!(p.y, q.y);
                    }
                }
            }
        }
    }
}
