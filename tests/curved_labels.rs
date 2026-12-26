//! A line label must follow the bend in the saved appearance as well as on the canvas.
use mypdf_milestone0::{
    annotations::{
        self as ann, Annotation, Kind, LineEnd, LineEndings, Point2, Primitive, Style,
        connector::{self, Routing},
        line_label::{LineLabel, Orientation, Position},
    },
    convert, viewer,
};

fn arch(position: Position, along: f32) -> Annotation {
    let mut a = Annotation::new(
        0,
        [75., 239., 375., 241.],
        Kind::DoubleArrow {
            start: [0., 0.5],
            end: [1., 0.5],
        },
        Style {
            color: [0.; 3],
            line_endings: Some(LineEndings {
                start: LineEnd::OpenArrow,
                end: LineEnd::FilledArrow,
                size: 22.,
            }),
            ..Default::default()
        },
    );
    connector::set_route(&mut a, Routing::Bezier);
    connector::move_control(&mut a, 0, [175., 100.]);
    connector::move_control(&mut a, 1, [275., 100.]);
    a.object.line_label = Some(Box::new(LineLabel {
        text: "MEASUREMENT".into(),
        orientation: Orientation::FollowLine,
        size: 17.,
        position,
        along,
        ..Default::default()
    }));
    a
}

fn parts(a: &Annotation) -> Vec<(String, Point2, f32)> {
    ann::primitives(a)
        .into_iter()
        .filter_map(|p| match p {
            Primitive::Text {
                text,
                rect: [l, t, r, b],
                page_rotation: Some(angle),
                ..
            } => Some((text, [(l + r) * 0.5, (t + b) * 0.5], angle)),
            _ => None,
        })
        .collect()
}

#[test]
fn curved_text_follows_local_tangents_and_renders_after_reopening() -> anyhow::Result<()> {
    let source = convert::blank(450., 320.)?;
    for position in [Position::Above, Position::Inline, Position::Below] {
        let mut a = arch(position, 0.5);
        a.flip_horizontal();
        a.rotate_by(12.);
        let pdf = ann::export(&source, std::slice::from_ref(&a))?;
        let loaded = ann::load(&lopdf::Document::load_mem(&pdf)?);
        assert_eq!(loaded, [a.clone()]);
        let runs = parts(&loaded[0]);
        assert_eq!(runs, parts(&a));
        assert_eq!(
            runs.iter().map(|p| p.0.as_str()).collect::<String>(),
            "MEASUREMENT"
        );
        assert!(runs.windows(2).all(|pair| pair[0].1[0] < pair[1].1[0]));
        assert!(runs.last().unwrap().2 - runs[0].2 > 20., "flat label");

        let ([width, _], rgba) = viewer::render_page(&pdf, 0, 2.)?;
        for (text, center, angle) in &runs {
            // This symmetric cubic is y = 135 + 105 ((x - 225) / 150)^2.
            // Check the local derivative independently of the layout routine.
            let [x, y] = ann::rotate(*center, a.rect, -a.rotation);
            let (sin, cos) = (angle - a.rotation).to_radians().sin_cos();
            assert!(cos > 0., "mirrored {text}");
            let offset = (y - 135. - 105. * ((x - 225.) / 150.).powi(2)) * cos;
            match position {
                Position::Above => assert!(offset < -8.),
                Position::Inline => assert!(offset.abs() < 2.),
                Position::Below => assert!(offset > 8.),
            }
            let foot_x = x + offset * sin;
            let tangent = (210. * (foot_x - 225.) / 150_f32.powi(2))
                .atan()
                .to_degrees();
            assert!(
                (angle - a.rotation - tangent).abs() < 4.,
                "{text} has angle {angle}"
            );
            assert!(a.hit_test(*center, 0.), "cannot pick {text}");

            // Count ink around the expected text center, clear of the shaft.
            let [u, v] = center.map(|p| (p * 2.) as usize);
            let ink = (v - 10..v + 10)
                .flat_map(|row| (u - 10..u + 10).map(move |col| (row * width + col) * 4))
                .filter(|&i| rgba[i] < 150 && rgba[i + 3] > 0)
                .count();
            assert!(ink > 10, "missing ink for {text} at {center:?}");
        }
    }
    Ok(())
}

#[test]
fn inline_label_dragged_to_either_end_keeps_both_arrowheads_clear() {
    for along in [0., 1.] {
        let a = arch(Position::Inline, along);
        let runs = parts(&a);
        assert!(runs.len() > 1);
        let primitives = ann::primitives(&a);
        assert_eq!(
            primitives
                .iter()
                .filter(|p| matches!(p, Primitive::Path { .. }))
                .count(),
            2,
            "a label with enough space should remain inline"
        );
        let ends = connector::ends(&a).unwrap();
        for (_, [x, y], _) in runs {
            for [u, v] in ends {
                assert!((x - u).hypot(y - v) > 22., "label overlaps arrowhead");
            }
        }
        let heads = primitives
            .iter()
            .filter(|p| matches!(p, Primitive::Head { .. }))
            .count();
        assert_eq!(heads, 2);
    }
}

#[test]
fn s_curve_turns_both_ways_and_preserves_graphemes_and_explicit_angles() {
    let mut a = arch(Position::Inline, 0.5);
    connector::set_route(&mut a, Routing::SCurve);
    let caption = "Go\u{308}kc\u{327}o\u{308}l · İstanbul connection";
    a.object.line_label.as_mut().unwrap().text = caption.into();
    let runs = parts(&a);
    assert_eq!(
        runs.iter().map(|p| p.0.as_str()).collect::<String>(),
        caption
    );
    assert!(runs.iter().any(|p| p.0 == "o\u{308}"));
    let middle = runs[runs.len() / 2].2;
    assert!(runs.first().unwrap().2 - middle > 15.);
    assert!(runs.last().unwrap().2 - middle > 15.);
    let bounds = a.bounds();
    for (_, point, _) in runs {
        assert!(ann::line_label::placement_at(&a, point).is_some());
        assert!((0..2).all(|axis| (bounds[axis]..=bounds[axis + 2]).contains(&point[axis])));
    }
    for (orientation, angle) in [(Orientation::Horizontal, 0.), (Orientation::Custom, -28.)] {
        let label = a.object.line_label.as_mut().unwrap();
        label.orientation = orientation;
        label.rotation = -28.;
        let flat = parts(&a);
        assert_eq!(flat.len(), 1);
        assert_eq!(flat[0].2, angle);
    }
}

#[test]
fn rounded_elbow_bends_the_label_and_straight_wavy_lines_stay_level() {
    let mut a = arch(Position::Above, 0.5);
    connector::set_route(&mut a, Routing::Elbow);
    a.rect = [20., 20., 240., 240.];
    a.kind = Kind::RoutedDoubleArrow {
        start: [0., 0.],
        end: [1., 1.],
        route: ann::Route::Elbow,
    };
    a.object.connector.as_mut().unwrap().radius = 100.;
    let runs = parts(&a);
    assert!(runs.len() > 1);
    assert!((runs.last().unwrap().2 - runs[0].2).abs() > 20.);

    a.kind = Kind::DoubleArrow {
        start: [0., 0.5],
        end: [1., 0.5],
    };
    a.object.connector = None;
    a.style.stroke = ann::StrokeStyle::Wave;
    let flat = parts(&a);
    assert_eq!(flat.len(), 1);
    assert_eq!(flat[0].2, 0.);
}
