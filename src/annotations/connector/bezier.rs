//! Cubics share their on-curve points. Between the line's two endpoints we
//! store [out, in, anchor, out, in, anchor, ..., out, in] in the local frame.
use super::*;

pub(super) fn valid_count(len: usize) -> bool {
    len <= MAX_BENDS * 3 + 2 && len % 3 == 2
}

/// Indices into controls(), excluding the two line endpoints.
pub fn is_anchor(index: usize) -> bool {
    index % 3 == 2
}

pub(super) fn initial_controls(a: &Annotation) -> Vec<Point2> {
    if matches!(
        routing(a),
        Routing::Curve | Routing::SCurve | Routing::Bezier
    ) {
        return controls(a);
    }
    // Convert each straight section separately so the original corners
    // remain editable anchors when converting an existing bent connector.
    let [start, end] = local_ends(a).unwrap().map(|p| a.local(p));
    let points = match routing(a) {
        Routing::Elbow => bend_vertices(a, start, end, Route::Elbow),
        Routing::Stepped | Routing::Segments => bend_vertices(a, start, end, Route::Stepped),
        _ => vec![start, end],
    };
    let mut result = Vec::with_capacity(3 * points.len() - 4);
    for pair in points.windows(2) {
        let (p, q) = (a.rotated(pair[0]), a.rotated(pair[1]));
        result.extend([lerp(p, q, 1. / 3.), lerp(p, q, 2. / 3.), q]);
    }
    result.pop();
    result
}

fn cubic([from, x, y, to]: [Point2; 4], t: f32) -> Point2 {
    let m = lerp(x, y, t);
    lerp(lerp(lerp(from, x, t), m, t), lerp(m, lerp(y, to, t), t), t)
}

// Keep the same sampling as the original single cubic. PDF vertices, stroke
// effects, picking and measurements all use this path, with shared knots once.
pub(super) fn path(a: &Annotation, start: Point2, nodes: &[Point2], end: Point2) -> Vec<Point2> {
    const STEPS: usize = 48;
    let mut path = Vec::with_capacity(1 + nodes.len().div_ceil(3) * STEPS);
    path.push(start);
    let mut from = start;
    for section in nodes.chunks(3) {
        let x = a.local(section[0]);
        let y = a.local(section[1]);
        let to = section.get(2).map_or(end, |&p| a.local(p));
        for i in 1..STEPS {
            path.push(cubic([from, x, y, to], i as f32 / STEPS as f32));
        }
        path.push(to);
        from = to;
    }
    path.dedup_by(|p, q| distance(*p, *q) < 1e-4);
    if path.len() == 1 {
        path.push(end);
    } else {
        *path.last_mut().unwrap() = end;
    }
    path
}

fn translate(p: &mut Point2, from: Point2, to: Point2) {
    for axis in 0..2 {
        p[axis] += to[axis] - from[axis];
    }
}

pub(super) fn follow_ends(points: &mut [Point2], old: [Point2; 2], new: [Point2; 2]) {
    if !valid_count(points.len()) {
        return;
    }
    translate(&mut points[0], old[0], new[0]);
    translate(points.last_mut().unwrap(), old[1], new[1]);
}

pub(super) fn move_node(points: &mut [Point2], i: usize, p: Point2, independent: bool) {
    if !valid_count(points.len()) {
        return;
    }
    let old = std::mem::replace(&mut points[i], p);
    if is_anchor(i) {
        translate(&mut points[i - 1], old, p);
        translate(&mut points[i + 1], old, p);
    } else if !independent && i > 0 && i + 1 < points.len() {
        // Keep the opposite handle's length while turning its tangent.
        let (anchor, opposite) = if i % 3 == 1 {
            (points[i + 1], i + 2)
        } else {
            (points[i - 1], i - 2)
        };
        let len = distance(anchor, p);
        if len > 1e-4 {
            points[opposite] = lerp(anchor, p, -distance(anchor, points[opposite]) / len);
        }
    }
}

pub fn can_add_point(a: &Annotation) -> bool {
    routing(a) == Routing::Bezier
        && a.object
            .connector
            .as_ref()
            .is_some_and(|c| valid_count(c.nodes.len()) && c.nodes.len() < 3 * MAX_BENDS + 2)
}

// De Casteljau subdivision inserts an anchor without changing the curve.
fn split([p, x, y, q]: [Point2; 4]) -> [Point2; 5] {
    let (l, m, r) = (lerp(p, x, 0.5), lerp(x, y, 0.5), lerp(y, q, 0.5));
    let (s, t) = (lerp(l, m, 0.5), lerp(m, r, 0.5));
    [l, s, lerp(s, t, 0.5), t, r]
}

pub fn add_point(a: &mut Annotation) {
    if !can_add_point(a) {
        return;
    }
    let [start, end] = local_ends(a).unwrap();
    let mut all = vec![start];
    all.extend_from_slice(&a.object.connector.as_ref().unwrap().nodes);
    all.push(end);
    // Compare approximate arc lengths in page points, not the lengths of
    // the handles, which can extend well past the actual curve.
    let length = |section: [Point2; 4]| {
        let curve = section.map(|p| a.local(p));
        let mut prev = curve[0];
        (1..=12)
            .map(|i| {
                let next = cubic(curve, i as f32 / 12.);
                distance(std::mem::replace(&mut prev, next), next)
            })
            .sum::<f32>()
    };
    let (i, section, _) = all
        .windows(4)
        .step_by(3)
        .enumerate()
        .map(|(i, w)| {
            let section = [w[0], w[1], w[2], w[3]];
            (3 * i, section, length(section))
        })
        .max_by(|x, y| x.2.total_cmp(&y.2))
        .unwrap();
    a.object
        .connector
        .as_mut()
        .unwrap()
        .nodes
        .splice(i..i + 2, split(section));
}

pub fn remove_point(a: &mut Annotation, index: usize) {
    if routing(a) != Routing::Bezier || !is_anchor(index) {
        return;
    }
    let mut points = nodes(a);
    if !valid_count(points.len()) || index >= points.len() {
        return;
    }
    let [start, end] = ends(a).unwrap();
    let p = index.checked_sub(3).map_or(start, |j| points[j]);
    let q = points.get(index + 3).copied().unwrap_or(end);
    // An untouched split is exactly reversible. After edits retain the two
    // outer handles, preserving the tangent at each surviving anchor.
    let x = lerp(p, points[index - 2], 2.);
    let y = lerp(q, points[index + 2], 2.);
    if split([p, x, y, q])
        .iter()
        .zip(&points[index - 2..=index + 2])
        .all(|(&u, &v)| distance(u, v) < 0.001)
    {
        points[index - 2] = x;
        points[index + 2] = y;
    }
    points.drain(index - 1..=index + 1);
    reframe(a, [start, end], &points);
}
