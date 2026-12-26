//! Editable connector geometry. Points are normalized like the two endpoints.
//! Only the endpoint links cross object boundaries, and they can only target shapes.
use super::*;

mod bezier;
pub use bezier::{add_point, can_add_point, is_anchor, remove_point};

const MAX_BENDS: usize = 64;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Anchor {
    pub id: String,
    pub at: Point2,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Connector {
    pub targets: [Option<Anchor>; 2],
    nodes: Vec<Point2>,
    segmented: bool,
    s_curve: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    bezier: bool,
    pub vertical_first: bool,
    pub radius: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Routing {
    Straight,
    Elbow,
    Stepped,
    Curve,
    SCurve,
    Segments,
    Bezier,
}

impl Connector {
    pub(super) fn retained_bytes(&self) -> usize {
        std::mem::size_of_val(self)
            + std::mem::size_of_val(self.nodes.as_slice())
            + self
                .targets
                .iter()
                .flatten()
                .map(|t| t.id.len())
                .sum::<usize>()
    }

    pub fn validate(&self, a: &Annotation) -> Result<()> {
        let normalized = |p: &Point2| p.iter().all(|x| (0.0..=1.0).contains(x));
        ensure!(
            a.line_endings().is_some() && (0.0..=1000.).contains(&self.radius),
            "Invalid connector"
        );
        let valid = match routing(a) {
            Routing::Segments => (1..=MAX_BENDS).contains(&self.nodes.len()),
            Routing::Bezier => bezier::valid_count(self.nodes.len()),
            Routing::Curve | Routing::SCurve => self.nodes.is_empty() || self.nodes.len() == 2,
            Routing::Stepped => self.nodes.len() <= 1,
            _ => self.nodes.is_empty(),
        };
        ensure!(
            valid
                && self.bezier == (routing(a) == Routing::Bezier)
                && self.nodes.iter().all(normalized),
            "Invalid connector bends"
        );
        for t in self.targets.iter().flatten() {
            ensure!(
                t.id != a.id && !t.id.is_empty() && t.id.len() <= 128 && normalized(&t.at),
                "Invalid connector target"
            );
        }
        Ok(())
    }
    pub fn linked(&self) -> bool {
        self.targets.iter().any(Option::is_some)
    }
}

pub fn routing(a: &Annotation) -> Routing {
    let options = a.object.connector.as_deref();
    match a.kind {
        Kind::RoutedLine { route, .. }
        | Kind::RoutedArrow { route, .. }
        | Kind::RoutedDoubleArrow { route, .. } => match route {
            Route::Elbow => Routing::Elbow,
            Route::Curved if options.is_some_and(|c| c.bezier) => Routing::Bezier,
            Route::Curved if options.is_some_and(|c| c.s_curve) => Routing::SCurve,
            Route::Curved => Routing::Curve,
            Route::Stepped if options.is_some_and(|c| c.segmented) => Routing::Segments,
            Route::Stepped => Routing::Stepped,
        },
        _ => Routing::Straight,
    }
}

fn local_ends(a: &Annotation) -> Option<[Point2; 2]> {
    match a.kind {
        Kind::Line { start, end, .. }
        | Kind::DoubleLine { start, end }
        | Kind::DoubleArrow { start, end }
        | Kind::RoutedLine { start, end, .. }
        | Kind::RoutedArrow { start, end, .. }
        | Kind::RoutedDoubleArrow { start, end, .. } => Some([start, end]),
        _ => None,
    }
}
pub fn ends(a: &Annotation) -> Option<[Point2; 2]> {
    local_ends(a).map(|e| e.map(|p| a.rotated(a.local(p))))
}
fn lerp(a: Point2, b: Point2, t: f32) -> Point2 {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}
fn distance(a: Point2, b: Point2) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn rounded(mut points: Vec<Point2>, radius: f32) -> Vec<Point2> {
    let end = *points.last().unwrap();
    points.dedup_by(|p, q| distance(*p, *q) < 1e-4);
    if points.len() == 1 {
        points.push(end);
    }
    if radius <= 0. || points.len() < 3 {
        return points;
    }
    let mut path = vec![points[0]];
    for w in points.windows(3) {
        let a = distance(w[0], w[1]);
        let b = distance(w[1], w[2]);
        let cut = radius.min(0.5 * a.min(b));
        let x = lerp(w[1], w[0], cut / a);
        let y = lerp(w[1], w[2], cut / b);
        for i in 0..=12 {
            let t = i as f32 / 12.;
            path.push(lerp(lerp(x, w[1], t), lerp(w[1], y, t), t));
        }
    }
    path.push(*points.last().unwrap());
    path
}

pub(super) fn path(a: &Annotation, start: Point2, end: Point2, route: Route) -> Vec<Point2> {
    let Some(c) = a.object.connector.as_deref() else {
        return routed_arrow(start, end, route);
    };
    if route == Route::Curved {
        if !bezier::valid_count(c.nodes.len()) {
            return routed_arrow(start, end, route);
        }
        return bezier::path(a, start, &c.nodes, end);
    }
    rounded(bend_vertices(a, start, end, route), c.radius)
}

fn bend_vertices(a: &Annotation, start: Point2, end: Point2, route: Route) -> Vec<Point2> {
    let Some(c) = a.object.connector.as_deref() else {
        return routed_arrow(start, end, route);
    };
    if c.segmented {
        std::iter::once(start)
            .chain(c.nodes.iter().map(|&p| a.local(p)))
            .chain([end])
            .collect()
    } else {
        let mid = c
            .nodes
            .first()
            .map_or_else(|| lerp(start, end, 0.5), |p| a.local(*p));
        match (route == Route::Elbow, c.vertical_first) {
            (true, false) => vec![start, [end[0], start[1]], end],
            (true, true) => vec![start, [start[0], end[1]], end],
            (false, false) => vec![start, [mid[0], start[1]], [mid[0], end[1]], end],
            (false, true) => vec![start, [start[0], mid[1]], [end[0], mid[1]], end],
        }
    }
}

// Preserve the annotation's orientation. Resizing the local frame changes its
// pivot, so transform the new center through the old frame before replacing it.
fn reframe(a: &mut Annotation, ends: [Point2; 2], nodes: &[Point2]) {
    if routing(a) == Routing::Straight {
        a.rotation = 0.;
        a.flip_x = false;
        a.flip_y = false;
    }
    let points = ends.map(|p| a.untransformed(p));
    let bends: Vec<_> = nodes.iter().map(|&p| a.untransformed(p)).collect();
    let mut lo = points[0];
    let mut hi = lo;
    for p in bends.iter().chain(&points) {
        for i in 0..2 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    let w = (hi[0] - lo[0]).max(1.);
    let h = (hi[1] - lo[1]).max(1.);
    if a.rotation == 0. && !a.flip_x && !a.flip_y {
        a.rect = [lo[0], lo[1], lo[0] + w, lo[1] + h];
    } else {
        let center = a.rotated([lo[0] + w * 0.5, lo[1] + h * 0.5]);
        a.rect = [
            center[0] - w * 0.5,
            center[1] - h * 0.5,
            center[0] + w * 0.5,
            center[1] + h * 0.5,
        ];
    }
    let normalize = |p: Point2| [(p[0] - lo[0]) / w, (p[1] - lo[1]) / h];
    match &mut a.kind {
        Kind::Line { start, end, .. }
        | Kind::DoubleLine { start, end }
        | Kind::DoubleArrow { start, end }
        | Kind::RoutedLine { start, end, .. }
        | Kind::RoutedArrow { start, end, .. }
        | Kind::RoutedDoubleArrow { start, end, .. } => {
            [*start, *end] = points.map(normalize);
        }
        _ => return,
    }
    if let Some(c) = &mut a.object.connector {
        c.nodes = bends.into_iter().map(normalize).collect();
    }
}

fn nodes(a: &Annotation) -> Vec<Point2> {
    a.object
        .connector
        .iter()
        .flat_map(|c| &c.nodes)
        .map(|&p| a.rotated(a.local(p)))
        .collect()
}

pub fn set_route(a: &mut Annotation, mode: Routing) {
    let Some([start, end]) = local_ends(a) else {
        return;
    };
    if matches!(a.kind, Kind::DoubleLine { .. }) {
        return;
    }
    // Keep existing curves intact when opting in, including legacy curves
    // with implicit control points. A plain line starts with collinear handles.
    let previous = (mode == Routing::Bezier).then(|| bezier::initial_controls(a));
    let double = matches!(
        a.kind,
        Kind::DoubleArrow { .. } | Kind::RoutedDoubleArrow { .. }
    );
    let arrow = matches!(
        a.kind,
        Kind::Line { arrow: true, .. } | Kind::RoutedArrow { .. }
    );
    let route = match mode {
        Routing::Straight => None,
        Routing::Elbow => Some(Route::Elbow),
        Routing::Stepped | Routing::Segments => Some(Route::Stepped),
        Routing::Curve | Routing::SCurve | Routing::Bezier => Some(Route::Curved),
    };
    a.kind = match route {
        Some(route) if double => Kind::RoutedDoubleArrow { start, end, route },
        Some(route) if arrow => Kind::RoutedArrow { start, end, route },
        Some(route) => Kind::RoutedLine { start, end, route },
        None if double => Kind::DoubleArrow { start, end },
        None => Kind::Line { start, end, arrow },
    };
    let c = a.object.connector.get_or_insert_with(Default::default);
    c.segmented = mode == Routing::Segments;
    c.s_curve = mode == Routing::SCurve;
    c.bezier = mode == Routing::Bezier;
    c.vertical_first = false;
    c.nodes.clear();
    let [x, y] = ends(a).unwrap();
    let mut bends = Vec::new();
    if let Some(previous) = previous {
        bends = previous;
    } else if matches!(mode, Routing::Curve | Routing::SCurve) {
        let dx = y[0] - x[0];
        let dy = y[1] - x[1];
        let factor = if mode == Routing::SCurve { -0.55 } else { 0.33 };
        bends.push([x[0] + dx / 3. + dy * factor, x[1] + dy / 3. - dx * factor]);
        bends.push([
            y[0] - dx / 3. + dy * factor.abs(),
            y[1] - dy / 3. - dx * factor.abs(),
        ]);
    } else if mode == Routing::Segments {
        bends.push(lerp(x, y, 0.5));
    }
    reframe(a, [x, y], &bends);
}

pub fn controls(a: &Annotation) -> Vec<Point2> {
    let Some([start, end]) = local_ends(a) else {
        return vec![];
    };
    let mut bends = nodes(a);
    let x = a.local(start);
    let y = a.local(end);
    let mid = lerp(x, y, 0.5);
    match routing(a) {
        Routing::Stepped => {
            let mut handle = mid;
            if let Some(c) = a.object.connector.as_deref()
                && let Some(p) = c.nodes.first()
            {
                let axis = usize::from(c.vertical_first);
                handle[axis] = a.local(*p)[axis];
            }
            bends = vec![a.rotated(handle)];
        }
        Routing::Curve | Routing::SCurve if bends.is_empty() => {
            bends = vec![a.rotated([mid[0], x[1]]), a.rotated([mid[0], y[1]])];
        }
        _ => {}
    }
    bends
}
pub fn move_control(a: &mut Annotation, index: usize, p: Point2) {
    drag_control(a, index, p, false);
}

/// A modifier lets a user pull just one handle to make a sharp corner.
pub fn drag_control(a: &mut Annotation, index: usize, p: Point2, independent: bool) {
    let mut bends = controls(a);
    if index >= bends.len() || !p.iter().all(|v| v.is_finite()) {
        return;
    }
    let ends = ends(a).unwrap();
    let mode = routing(a);
    if mode == Routing::Bezier {
        bezier::move_node(&mut bends, index, p, independent);
    } else if mode == Routing::Stepped {
        let c = a.object.connector.get_or_insert_with(Default::default);
        let axis = usize::from(c.vertical_first);
        let mut q = a.untransformed(bends[index]);
        q[axis] = a.untransformed(p)[axis];
        bends[index] = a.rotated(q);
    } else {
        a.object.connector.get_or_insert_with(Default::default);
        bends[index] = p;
    }
    reframe(a, ends, &bends);
}

pub fn edit_bends(a: &mut Annotation, remove: Option<usize>) {
    if routing(a) != Routing::Segments {
        return;
    }
    let mut bends = nodes(a);
    let ends = ends(a).unwrap();
    if let Some(i) = remove {
        if i >= bends.len() || bends.len() <= 1 {
            return;
        }
        bends.remove(i);
    } else if bends.len() < MAX_BENDS {
        let all: Vec<_> = std::iter::once(ends[0])
            .chain(bends.iter().copied())
            .chain([ends[1]])
            .collect();
        let (i, w) = all
            .windows(2)
            .enumerate()
            .max_by(|(_, u), (_, v)| distance(u[0], u[1]).total_cmp(&distance(v[0], v[1])))
            .unwrap();
        bends.insert(i, lerp(w[0], w[1], 0.5));
    }
    reframe(a, ends, &bends);
}
pub fn can_add_bend(a: &Annotation) -> bool {
    a.object
        .connector
        .as_ref()
        .is_some_and(|c| c.nodes.len() < MAX_BENDS)
}

fn reframe_ends(a: &mut Annotation, new: [Point2; 2]) {
    let mut points = nodes(a);
    if routing(a) == Routing::Bezier
        && let Some(old) = ends(a)
    {
        bezier::follow_ends(&mut points, old, new);
    }
    reframe(a, new, &points);
}

pub fn move_end(a: &mut Annotation, index: usize, p: Point2) {
    let Some(mut e) = ends(a) else { return };
    if index > 1 {
        return;
    }
    e[index] = p;
    if let Some(c) = &mut a.object.connector {
        c.targets[index] = None
    }
    reframe_ends(a, e);
}
pub fn detach(a: &mut Annotation) {
    if let Some(c) = &mut a.object.connector {
        c.targets = [None, None];
    }
}

fn target(a: &Annotation) -> bool {
    matches!(
        a.kind,
        Kind::Rectangle | Kind::Ellipse | Kind::Shape { .. } | Kind::Polygon { closed: true, .. }
    )
}

/// Project onto the actual boundary, including rounded and rotated shapes.
pub fn snap(a: &mut Annotation, index: usize, objects: &[Annotation], tolerance: f32) -> bool {
    let Some(e) = ends(a) else { return false };
    let Some(&point) = e.get(index) else {
        return false;
    };
    let mut best = tolerance;
    let mut hit = None;
    for shape in objects
        .iter()
        .filter(|s| s.page == a.page && !s.object.hidden && target(s) && s.id != a.id)
    {
        let [x, y, r, b] = shape.rect;
        let p = shape.untransformed(point);
        if p[0] < x - best || p[0] > r + best || p[1] < y - best || p[1] > b + best {
            continue;
        }
        for outline in raw_primitives(shape, FillDetail::Outline) {
            let Primitive::Path {
                points,
                closed: true,
                ..
            } = outline
            else {
                continue;
            };
            for (&u, &v) in points.iter().zip(points.iter().cycle().skip(1)) {
                let (dx, dy) = (v[0] - u[0], v[1] - u[1]);
                let dot = (p[0] - u[0]) * dx + (p[1] - u[1]) * dy;
                let q = lerp(u, v, (dot / (dx * dx + dy * dy).max(1e-9)).clamp(0., 1.));
                let d = distance(p, q);
                if d <= best {
                    best = d;
                    hit = Some((
                        shape,
                        [
                            ((q[0] - x) / (r - x)).clamp(0., 1.),
                            ((q[1] - y) / (b - y)).clamp(0., 1.),
                        ],
                    ));
                }
            }
        }
    }
    if let Some((shape, at)) = hit {
        move_end(a, index, shape.rotated(shape.local(at)));
        a.object
            .connector
            .get_or_insert_with(Default::default)
            .targets[index] = Some(Anchor {
            id: shape.id.clone(),
            at,
        });
        return true;
    }
    false
}

/// Shared by live dragging and committed edits. A missing preview simply
/// means that target is stationary.
pub fn follow<'a>(
    line: &Annotation,
    mut find: impl FnMut(&str) -> Option<&'a Annotation>,
) -> Option<Annotation> {
    let c = line.object.connector.as_deref()?;
    if line.object.locked || !c.linked() {
        return None;
    }
    let mut e = ends(line)?;
    let mut changed = false;
    for (i, link) in c.targets.iter().enumerate() {
        if let Some(anchor) = link
            && let Some(shape) = find(&anchor.id)
            && shape.page == line.page
            && target(shape)
        {
            let q = shape.rotated(shape.local(anchor.at));
            if distance(e[i], q) > 1e-4 {
                e[i] = q;
                changed = true
            }
        }
    }
    changed.then(|| {
        let mut updated = line.clone();
        reframe_ends(&mut updated, e);
        updated
    })
}

pub(super) fn sync(old: &[Annotation], new: &mut [Annotation]) {
    let linked = |a: &Annotation| {
        !a.object.locked && a.object.connector.as_ref().is_some_and(|c| c.linked())
    };
    if !new.iter().any(linked) {
        return;
    }
    use std::collections::HashMap;
    // Resolve against the final set of shapes, independent of stacking order.
    let targets: HashMap<_, _> = new
        .iter()
        .filter(|a| target(a))
        .map(|a| (a.id.as_str(), a))
        .collect();
    let previous: HashMap<_, _> = old
        .iter()
        .filter(|a| a.object.connector.is_some())
        .map(|a| (a.id.as_str(), a))
        .collect();
    let mut edits = Vec::new();
    for (i, line) in new.iter().enumerate().filter(|(_, a)| linked(a)) {
        let Some(e) = ends(line) else { continue };
        let prior = previous.get(line.id.as_str());
        let mut updated = follow(line, |id| targets.get(id).copied());
        for (index, link) in line
            .object
            .connector
            .as_ref()
            .unwrap()
            .targets
            .iter()
            .enumerate()
        {
            let Some(anchor) = link else { continue };
            let shape = targets
                .get(anchor.id.as_str())
                .filter(|s| s.page == line.page);
            // Explicitly moving the whole connector breaks its ties. Moving a
            // group containing both line and target keeps coincident anchors.
            let moved = prior.is_some_and(|a| {
                a.object.connector.as_ref().unwrap().targets[index] == *link
                    && ends(a).is_some_and(|last| distance(e[index], last[index]) > 0.001)
            });
            if shape.is_none()
                || (moved
                    && shape
                        .is_some_and(|s| distance(e[index], s.rotated(s.local(anchor.at))) > 0.001))
            {
                let changed = updated.get_or_insert_with(|| line.clone());
                move_end(changed, index, e[index]);
            }
        }
        if let Some(a) = updated {
            edits.push((i, a));
        }
    }
    for (i, a) in edits {
        new[i] = a;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn arrow() -> Annotation {
        Annotation::new(
            0,
            [100., 140., 320., 240.],
            Kind::Line {
                start: [0., 0.],
                end: [1., 1.],
                arrow: true,
            },
            Style::default(),
        )
    }
    fn shape() -> Annotation {
        Annotation::new(
            0,
            [40., 120., 102., 160.],
            Kind::Rectangle,
            Style::default(),
        )
    }
    fn close(p: Point2, q: Point2) {
        assert!(distance(p, q) < 0.001, "{p:?} != {q:?}");
    }
    #[test]
    fn linked_moves_preview_commit_undo_and_delete_together() {
        let mut line = arrow();
        let rect = shape();
        let mut ellipse =
            Annotation::new(0, [320., 220., 360., 260.], Kind::Ellipse, Style::default());
        let objects = [rect.clone(), ellipse.clone()];
        for index in 0..2 {
            assert!(snap(&mut line, index, &objects, 4.));
        }
        set_route(&mut line, Routing::Elbow);
        line.object.connector.as_mut().unwrap().radius = 14.;
        let old = vec![line.clone(), rect.clone(), ellipse.clone()];
        let mut ses = Session::new(vec![].into(), old.clone(), true);
        let mut moved = rect.clone();
        moved.rect = [60., 180., 150., 220.];
        moved.rotation = 90.;
        ellipse.rect = [340., 220., 380., 260.];
        let preview = follow(&line, |id| {
            if id == rect.id {
                Some(&moved)
            } else {
                Some(&ellipse)
            }
        })
        .unwrap();
        ses.commit(vec![line, moved, ellipse]).unwrap();
        assert_eq!(preview, ses.annotations[0]);
        let [start, end] = ends(&preview).unwrap();
        close(start, [105., 245.]);
        close(end, [340., 240.]);
        let points = line_center_path(&preview).unwrap();
        assert!(points.len() > 5);
        ses.undo();
        assert_eq!(ses.annotations, old);
        ses.redo();
        let mut deleted = ses.annotations.clone();
        deleted.remove(1);
        ses.commit(deleted).unwrap();
        let c = ses.annotations[0].object.connector.as_ref().unwrap();
        assert!(c.targets[0].is_none() && c.targets[1].is_some());
        assert_eq!(ends(&ses.annotations[0]), Some([start, end]));
        ses.undo();
        assert_eq!(ses.annotations[0], preview);
    }
    #[test]
    fn different_pages_hidden_objects_and_other_connectors_never_snap() {
        let mut line = arrow();
        let mut other = shape();
        other.page = 1;
        let mut hidden = shape();
        hidden.object.hidden = true;
        assert!(!snap(&mut line, 0, &[other, hidden, arrow()], 6.));
        assert!(line.object.connector.is_none());
    }
    #[test]
    fn curves_and_custom_bends_remain_editable_after_flip_and_rotation() {
        for route in [
            Routing::Curve,
            Routing::SCurve,
            Routing::Segments,
            Routing::Bezier,
        ] {
            let mut line = arrow();
            set_route(&mut line, route);
            if route == Routing::Segments {
                edit_bends(&mut line, None);
                edit_bends(&mut line, None);
                edit_bends(&mut line, Some(1));
            }
            line.flip_horizontal();
            line.rotate_by(40.);
            let saved = ends(&line).unwrap();
            let original = controls(&line);
            assert_eq!(original.len(), 2);
            move_control(&mut line, 1, [55., 140.]);
            let now = controls(&line);
            close(now[0], original[0]);
            close(now[1], [55., 140.]);
            close(ends(&line).unwrap()[0], saved[0]);
            close(ends(&line).unwrap()[1], saved[1]);
            move_end(&mut line, 0, [47., 67.]);
            close(controls(&line)[1], [55., 140.]);
            close(ends(&line).unwrap()[0], [47., 67.]);
            close(ends(&line).unwrap()[1], saved[1]);
            line.validate().unwrap();
        }
    }
    #[test]
    fn bezier_split_keeps_the_curve_and_is_reversible() {
        for mode in [Routing::Straight, Routing::Curve, Routing::SCurve] {
            let mut a = arrow();
            set_route(&mut a, mode);
            let before = line_center_path(&a).unwrap();
            set_route(&mut a, Routing::Bezier);
            let path = line_center_path(&a).unwrap();
            if mode == Routing::Straight {
                for (i, &p) in path.iter().enumerate() {
                    close(p, lerp(before[0], before[1], i as f32 / 48.));
                }
            } else {
                for (&p, q) in path.iter().zip(before) {
                    close(p, q);
                }
            }
            let original = controls(&a);
            add_point(&mut a);
            assert_eq!(controls(&a).len(), 5);
            let split = line_center_path(&a).unwrap();
            assert_eq!(split.len(), 97);
            for (&p, q) in split.iter().step_by(2).zip(path) {
                close(p, q);
            }
            remove_point(&mut a, 2);
            assert_eq!(controls(&a).len(), 2);
            for (p, q) in controls(&a).into_iter().zip(original) {
                close(p, q);
            }
            a.validate().unwrap();
        }
    }
    #[test]
    fn bezier_anchors_carry_handles_and_tangents_can_be_split() {
        let mut a = arrow();
        set_route(&mut a, Routing::Bezier);
        add_point(&mut a);
        a.flip_vertical();
        a.rotate_by(17.);
        let original = controls(&a);
        let anchor = [200., 120.];
        move_control(&mut a, 2, anchor);
        let shifted = controls(&a);
        for i in 1..=3 {
            for j in 0..2 {
                assert!(
                    (shifted[i][j] - original[i][j] - anchor[j] + original[2][j]).abs() < 0.001
                );
            }
        }
        close(shifted[0], original[0]);
        close(shifted[4], original[4]);
        move_control(&mut a, 1, [200., 90.]);
        let aligned = controls(&a);
        close(aligned[3], [200., 120. + distance(anchor, shifted[3])]);
        drag_control(&mut a, 3, [270., 119.], true);
        let independent = controls(&a);
        close(independent[1], aligned[1]);
        close(independent[3], [270., 119.]);
        a.validate().unwrap();
    }
    #[test]
    fn bezier_endpoint_handles_follow_dragging_and_attached_shapes() {
        let mut a = arrow();
        let mut target = shape();
        set_route(&mut a, Routing::Bezier);
        add_point(&mut a);
        assert!(snap(&mut a, 0, std::slice::from_ref(&target), 4.));
        let first = controls(&a);
        target.rect[0] += 20.;
        target.rect[2] += 20.;
        let mut moved = follow(&a, |_| Some(&target)).unwrap();
        close(controls(&moved)[0], [first[0][0] + 20., first[0][1]]);
        move_end(&mut moved, 1, [350., 230.]);
        close(controls(&moved)[4], [first[4][0] + 30., first[4][1] - 10.]);
        close(controls(&moved)[2], first[2]);
        assert!(moved.object.connector.as_ref().unwrap().linked());
        moved.validate().unwrap();
    }
    #[test]
    fn bezier_limits_and_legacy_connector_metadata() {
        let mut a = arrow();
        set_route(&mut a, Routing::Curve);
        let json = serde_json::to_string(&a).unwrap();
        assert!(!json.contains("bezier"));
        let mut a: Annotation = serde_json::from_str(&json).unwrap();
        assert_eq!(routing(&a), Routing::Curve);
        assert!(!can_add_point(&a));
        set_route(&mut a, Routing::Bezier);
        for _ in 0..MAX_BENDS {
            assert!(can_add_point(&a));
            add_point(&mut a);
        }
        assert!(!can_add_point(&a));
        a.validate().unwrap();
        let saved = a.clone();
        add_point(&mut a);
        remove_point(&mut a, 0);
        remove_point(&mut a, usize::MAX);
        assert_eq!(a, saved);
        a.object.connector.as_mut().unwrap().nodes.pop();
        assert!(a.validate().is_err());
    }
    #[test]
    fn duplicate_only_retains_links_within_the_copied_selection() {
        let mut line = arrow();
        let rect = shape();
        assert!(snap(&mut line, 0, std::slice::from_ref(&rect), 4.));
        assert!(!line.duplicate().object.connector.unwrap().linked());
        let copies = crate::object_tools::duplicate(&[line, rect.clone()]);
        let target = copies[0].object.connector.as_ref().unwrap().targets[0]
            .as_ref()
            .unwrap();
        assert_ne!(target.id, rect.id);
        assert_eq!(target.id, copies[1].id);
        close(ends(&copies[0]).unwrap()[0], copies[1].local(target.at));
    }

    #[test]
    fn malformed_bends_and_self_links_are_rejected() {
        let mut line = arrow();
        set_route(&mut line, Routing::Segments);
        line.object.connector.as_mut().unwrap().nodes = vec![[0.1, 0.8]; MAX_BENDS + 1];
        assert!(line.validate().is_err());
        set_route(&mut line, Routing::Curve);
        line.object.connector.as_mut().unwrap().targets[0] = Some(Anchor {
            id: line.id.clone(),
            at: [0., 1.],
        });
        assert!(line.validate().is_err());
    }
}
