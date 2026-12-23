use mypdf_milestone0::{
    annotations::{
        self as ann, Annotation, FillPattern, Gradient, Kind, Markup, Primitive, Shape,
        StrokeStyle, Style,
    },
    convert, fill, viewer,
};

fn squiggly() -> Annotation {
    Annotation::new(
        0,
        [20., 20., 180., 36.],
        Kind::Markup {
            kind: Markup::Squiggly,
            quads: vec![[0., 0., 0.45, 1.], [0.46, 0., 1., 1.]],
        },
        Style {
            color: [0.05, 0.15, 0.85],
            width: 0.8,
            // An inherited drawing pattern must not turn a text wave into dots.
            stroke: StrokeStyle::Dotted,
            ..Default::default()
        },
    )
}

#[test]
fn squiggly_joins_glyph_quads_and_uses_one_continuous_vector_wave_per_line() {
    let mut mark = squiggly();
    let Kind::Markup { quads, .. } = &mut mark.kind else {
        unreachable!()
    };
    quads.push([0., 2., 0.6, 3.]);
    let paths = ann::primitives(&mark);
    assert_eq!(paths.len(), 2, "glyph quads must share the same cadence");
    for path in paths {
        let Primitive::Path {
            points,
            closed,
            fill,
        } = path
        else {
            panic!("a squiggly is a continuous vector line");
        };
        assert!(!closed && !fill);
        assert!(points.len() > 30);
        assert!(points.iter().flatten().all(|v| v.is_finite()));
        let baseline = points[0][1];
        assert!(points.iter().any(|p| p[1] > baseline + 0.9));
        assert!(points.iter().any(|p| p[1] < baseline - 0.9));
        assert!((points.last().unwrap()[1] - baseline).abs() < 0.001);
    }
    assert_eq!(mark.kind.label(), "Squiggly underline");
    assert!(mark.hit_test([40., 36.], 2.));
}

#[test]
fn squiggly_exports_as_native_pdf_markup_and_renders_sharply_after_reload() {
    let mark = squiggly();
    let bytes = ann::export(
        &convert::blank(220., 90.).unwrap(),
        std::slice::from_ref(&mark),
    )
    .unwrap();
    let doc = lopdf::Document::load_mem(&bytes).unwrap();
    assert_eq!(ann::load(&doc), vec![mark]);
    let annotation = doc
        .objects
        .values()
        .filter_map(|o| o.as_dict().ok())
        .find(|d| d.get(b"Subtype").and_then(lopdf::Object::as_name).ok() == Some(b"Squiggly"))
        .expect("standard /Squiggly annotation");
    assert_eq!(
        annotation
            .get(b"QuadPoints")
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        16
    );
    assert_eq!(
        annotation
            .get(b"BS")
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"S")
            .unwrap()
            .as_name()
            .unwrap(),
        b"S"
    );
    let ap = annotation
        .get(b"AP")
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"N")
        .unwrap();
    let stream = doc.dereference(ap).unwrap().1.as_stream().unwrap();
    let content = stream.decompressed_content().unwrap();
    let operators = lopdf::content::Content::decode(&content).unwrap();
    assert!(
        operators
            .operations
            .iter()
            .filter(|o| o.operator == "l")
            .count()
            > 100
    );
    assert!(!operators.operations.iter().any(|o| o.operator == "Do"));
    let (size, pixels) = viewer::render_page(&bytes, 0, 4.).unwrap();
    let mut above = 0;
    let mut below = 0;
    for y in 132..156 {
        for x in 80..720 {
            let p = &pixels[(y * size[0] + x) * 4..][..4];
            if p[0] < 100 && p[2] > 150 {
                if y < 144 {
                    above += 1;
                } else {
                    below += 1;
                }
            }
        }
    }
    assert!(
        above > 200 && below > 200,
        "visible wave above/below baseline: {above}/{below}"
    );
    let repeated = ann::export(&bytes, &ann::load(&doc)).unwrap();
    assert_eq!(
        ann::load(&lopdf::Document::load_mem(&repeated).unwrap()).len(),
        1
    );
    if let Some(root) = std::env::var_os("MYPDF_MARKUP_PROOF_DIR") {
        let root = std::path::PathBuf::from(root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("squiggly.pdf"), bytes).unwrap();
    }
}

#[test]
fn old_style_metadata_defaults_to_solid_fill_and_patterns_survive_history() {
    let mut json = serde_json::to_value(Style::default()).unwrap();
    json.as_object_mut().unwrap().remove("fill_pattern");
    assert!(json.get("corner_rounding").is_none());
    assert!(json.get("hatch_spacing").is_none() && json.get("gradient").is_none());
    assert_eq!(
        serde_json::from_value::<Style>(json).unwrap(),
        Style::default()
    );
    let mark = Annotation::new(
        0,
        [20., 20., 120., 100.],
        Kind::Rectangle,
        Style {
            fill: Some([0.2, 0.55, 0.85]),
            ..Default::default()
        },
    );
    let mut session = ann::Session::new(
        convert::blank(160., 140.).unwrap().into(),
        vec![mark.clone()],
        true,
    );
    let mut patterned = mark.clone();
    patterned.style.fill_pattern = FillPattern::Crosshatch;
    patterned.style.hatch_spacing = Some(13.5);
    session.commit(vec![patterned.clone()]).unwrap();
    let saved = session.snapshot_bytes().unwrap();
    assert_eq!(
        ann::load(&lopdf::Document::load_mem(&saved).unwrap()),
        vec![patterned.clone()]
    );
    session.undo();
    assert_eq!(session.annotations, vec![mark]);
    session.redo();
    assert_eq!(session.annotations, vec![patterned]);
}

#[test]
fn rounded_corners_preserve_vertices_and_closed_outlines_after_reload() {
    let mut kinds = vec![
        Kind::Rectangle,
        Kind::Polygon {
            points: vec![
                [0., 0.],
                [1., 0.],
                [1., 1.],
                [0.5, 0.6],
                [0.5, 0.6],
                [0., 1.],
                [0., 0.],
            ],
            closed: true,
        },
    ];
    kinds.extend(
        [
            Shape::Square,
            Shape::Diamond,
            Shape::Triangle,
            Shape::Pentagon,
            Shape::Hexagon,
            Shape::Cloud,
            Shape::Semicircle,
        ]
        .map(|shape| Kind::Shape { shape }),
    );
    let mut marks = Vec::new();
    for (row, kind) in kinds.into_iter().enumerate() {
        assert!(kind.supports_rounded_corners());
        for (col, corner_rounding) in [1, 45, 100].into_iter().enumerate() {
            let x = 15. + col as f32 * 150.;
            let y = 15. + row as f32 * 90.;
            let a = Annotation::new(
                0,
                [x, y, x + 120., y + 60.],
                kind.clone(),
                Style {
                    corner_rounding,
                    fill: Some([0.45, 0.65, 0.9]),
                    ..Default::default()
                },
            );
            let paths = a.outline_primitives();
            let [
                Primitive::Path {
                    points: fill,
                    closed: true,
                    fill: true,
                },
                Primitive::Path {
                    points,
                    closed: true,
                    fill: false,
                },
            ] = paths.as_slice()
            else {
                panic!("Expected closed outline and fill")
            };
            assert_eq!(points, fill);
            assert!(points.len() > 8);
            assert!(points.iter().flatten().all(|v| v.is_finite()));
            assert_ne!(points.first(), points.last());
            assert!(points.windows(2).all(|p| p[0] != p[1]));
            marks.push(a);
        }
    }
    let bytes = ann::export(&convert::blank(450., 810.).unwrap(), &marks).unwrap();
    let doc = lopdf::Document::load_mem(&bytes).unwrap();
    assert_eq!(ann::load(&doc), marks);
}

#[test]
fn rounded_corners_share_hit_targets_and_saved_gradient_after_transforms() {
    let mut a = Annotation::new(
        0,
        [20., 40., 180., 120.],
        Kind::Rectangle,
        Style {
            corner_rounding: 100,
            fill: Some([1., 0., 0.]),
            fill_pattern: FillPattern::Gradient,
            gradient: Some(Gradient {
                end: [0., 0., 1.],
                ..Default::default()
            }),
            ..Default::default()
        },
    );
    a.rotation = 15.;
    a.flip_x = true;
    let inside = a.rotated([36., 56.]);
    let outside = a.rotated([24., 44.]);
    assert!(a.hit_test(inside, 0.));
    assert!(!a.hit_test(outside, 0.));
    let bytes = ann::export(
        &convert::blank(200., 160.).unwrap(),
        std::slice::from_ref(&a),
    )
    .unwrap();
    let (size, pixels) = viewer::render_page(&bytes, 0, 2.).unwrap();
    let pixel = |[x, y]: [f32; 2]| {
        let i = ((2. * y) as usize * size[0] + (2. * x) as usize) * 4;
        &pixels[i..i + 3]
    };
    assert_eq!(pixel(outside), &[255, 255, 255]);
    assert!(pixel(inside)[1] < 10);
    a.style.corner_rounding = 0;
    assert!(a.hit_test(outside, 0.));
    a.style.corner_rounding = 101;
    assert!(a.validate().is_err());
}

#[test]
fn corners_do_not_change_ellipses_circles_or_open_paths() {
    for kind in [
        Kind::Ellipse,
        Kind::Shape {
            shape: Shape::Circle,
        },
        Kind::Polygon {
            closed: false,
            points: vec![[0., 0.], [1., 0.], [1., 1.]],
        },
    ] {
        assert!(!kind.supports_rounded_corners());
        let mut a = Annotation::new(0, [0., 0., 100., 100.], kind, Style::default());
        let outline = |a: &Annotation| {
            let paths = a.outline_primitives();
            let [Primitive::Path { points, closed, .. }] = paths.as_slice() else {
                panic!("Expected one path")
            };
            (points.clone(), *closed)
        };
        let before = outline(&a);
        a.style.corner_rounding = 100;
        assert_eq!(before, outline(&a));
    }
}

#[test]
fn manual_pitch_is_independent_of_stroke_width_and_auto_matches_legacy_geometry() {
    let outline = [[0., 0.], [120., 0.], [120., 72.], [0., 72.]];
    for pattern in FillPattern::ALL.into_iter().filter(|p| p.has_spacing()) {
        let legacy = fill::paths(&outline, pattern, 2.);
        assert_eq!(
            legacy,
            fill::paths_with_spacing(&outline, pattern, 2., Some(6.))
        );
        let sparse = fill::paths_with_spacing(&outline, pattern, 2., Some(12.));
        assert!(
            !sparse.is_empty() && sparse.len() < legacy.len(),
            "{pattern:?}"
        );
    }
    for width in [1., 5.] {
        let mark = Annotation::new(
            0,
            [10., 10., 130., 82.],
            Kind::Rectangle,
            Style {
                width,
                fill: Some([0.; 3]),
                fill_pattern: FillPattern::Horizontal,
                hatch_spacing: Some(12.),
                ..Default::default()
            },
        );
        let mut centers = vec![];
        for primitive in ann::primitives(&mark) {
            if let Primitive::Path {
                points, fill: true, ..
            } = primitive
            {
                let [_, top, _, bottom] = ann::bounds(&points);
                centers.push(((top + bottom) / 2.).round() as i32);
            }
        }
        centers.sort_unstable();
        centers.dedup();
        assert_eq!(centers, [16, 28, 40, 52, 64, 76]);
    }
}

#[test]
fn sparse_custom_patterns_remain_visible_on_small_objects() {
    let outline = [[5., 5.], [25., 5.], [25., 15.], [5., 15.]];
    for pattern in FillPattern::ALL.into_iter().filter(|p| p.has_spacing()) {
        let paths = fill::paths_with_spacing(&outline, pattern, 2., Some(96.));
        assert!(!paths.is_empty(), "{pattern:?}");
        let bounds = ann::bounds(&paths.into_iter().flatten().collect::<Vec<_>>());
        assert!((bounds[0] + bounds[2] - 30.).abs() < 0.01);
        assert!((bounds[1] + bounds[3] - 20.).abs() < 0.01);
    }
}

#[test]
fn gradient_renders_in_local_coordinates_after_save_rotation_and_reflection() {
    let mut mark = Annotation::new(
        0,
        [10., 10., 110., 110.],
        Kind::Rectangle,
        Style {
            fill: Some([1., 0., 0.]),
            fill_pattern: FillPattern::Gradient,
            gradient: Some(Gradient {
                end: [0., 0., 1.],
                angle: 90.,
                ..Default::default()
            }),
            opacity: 0.75,
            ..Default::default()
        },
    );
    for (rotation, flip_y) in [(0., false), (90., false), (90., true)] {
        mark.rotation = rotation;
        mark.flip_y = flip_y;
        let bytes = ann::export(
            &convert::blank(120., 120.).unwrap(),
            std::slice::from_ref(&mark),
        )
        .unwrap();
        let doc = lopdf::Document::load_mem(&bytes).unwrap();
        assert_eq!(ann::load(&doc), vec![mark.clone()]);
        let (size, pixels) = viewer::render_page(&bytes, 0, 1.).unwrap();
        for y in [20., 60., 100.] {
            let [x_px, y_px] = mark.rotated([60., y]).map(|v| v.round() as usize);
            let index = (y_px * size[0] + x_px) * 4;
            let rgb = &pixels[index..index + 3];
            let t = (y - 10.) / 100.;
            let expected = [1. - t, 0., t].map(|c| (255. * (0.25 + 0.75 * c)).round() as u8);
            assert!(
                rgb.iter().zip(expected).all(|(&v, e)| v.abs_diff(e) <= 8),
                "At {y} with rotation {rotation}, flip {flip_y}: got {rgb:?}, expected {expected:?}"
            );
        }
    }
}

#[test]
fn three_and_four_color_gradients_match_saved_pdf_and_canvas_at_custom_positions() {
    let red = [1., 0., 0.];
    let green = [0., 1., 0.];
    let blue = [0., 0., 1.];
    let yellow = [1., 1., 0.];
    let mut gradient = Gradient {
        end: yellow,
        angle: 0.,
        stops: vec![fill::GradientStop {
            percent: 20,
            color: green,
        }],
    };
    for count in [3, 4] {
        if count == 4 {
            gradient.stops.push(fill::GradientStop {
                percent: 70,
                color: blue,
            });
        }
        let mark = Annotation::new(
            0,
            [10., 10., 110., 110.],
            Kind::Rectangle,
            Style {
                fill: Some(red),
                fill_pattern: FillPattern::Gradient,
                gradient: Some(gradient.clone()),
                ..Default::default()
            },
        );
        let outline = [[10., 10.], [110., 10.], [110., 110.], [10., 110.]];
        let axis = mark.gradient_axis(&outline).unwrap();
        let mut area = 0.;
        for triangle in axis.triangles(&outline) {
            let [a, b, c] = triangle;
            area += ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() / 2.;
            let bounds = ann::bounds(&triangle);
            for stop in &gradient.stops {
                let x = 10. + f32::from(stop.percent);
                assert!(bounds[2] <= x + 0.001 || bounds[0] >= x - 0.001);
            }
        }
        assert!((area - 10_000.).abs() < 0.01);
        let bytes = ann::export(
            &convert::blank(120., 120.).unwrap(),
            std::slice::from_ref(&mark),
        )
        .unwrap();
        let doc = lopdf::Document::load_mem(&bytes).unwrap();
        assert_eq!(ann::load(&doc), vec![mark]);
        let (size, pixels) = viewer::render_page(&bytes, 0, 2.).unwrap();
        let mut samples = vec![(10, [0.5, 0.5, 0.]), (20, green)];
        if count == 4 {
            samples.extend([(45, [0., 0.5, 0.5]), (70, blue), (85, [0.5; 3])]);
        } else {
            samples.push((60, [0.5, 1., 0.]));
        }
        for (percent, expected) in samples {
            let x = 10 + percent;
            let rgb = axis.color_at([x as f32, 60.]);
            let index = (120 * size[0] + 2 * x) * 4;
            for i in 0..3 {
                assert!((rgb[i] - expected[i]).abs() < 0.001);
                assert!(
                    pixels[index + i].abs_diff((expected[i] * 255.).round() as u8) <= 9,
                    "{count} colors, {percent}%: got {:?}, expected {expected:?}",
                    &pixels[index..index + 3]
                );
            }
        }
    }
}

#[test]
fn gradient_insertion_samples_the_existing_ramp_and_rejects_invalid_positions() {
    let start = [0.2, 0.4, 0.8];
    let mut gradient = Gradient::for_start(start);
    assert_eq!(gradient.insert_stop(start, 70), Some(0));
    gradient.stops[0].color = [1., 0., 0.4];
    let before = gradient.clone();
    for position in [0, 70, 100, 255] {
        assert_eq!(gradient.insert_stop(start, position), None);
    }
    assert_eq!(gradient, before);
    assert_eq!(gradient.insert_stop(start, 24), Some(0));
    assert_eq!(gradient.stops[1], before.stops[0]);
    assert_eq!(gradient.insert_stop(start, 50), None);
    for step in 0..=100 {
        let t = step as f32 / 100.;
        for (a, b) in before
            .sample(start, t)
            .into_iter()
            .zip(gradient.sample(start, t))
        {
            assert!((a - b).abs() < 0.00001);
        }
    }
}

#[test]
fn changing_color_count_and_reversing_preserve_old_styles_and_angle() {
    let mut gradient: Gradient = serde_json::from_str(r#"{"end":[1,1,1],"angle":123}"#).unwrap();
    assert!(
        serde_json::to_value(&gradient)
            .unwrap()
            .get("stops")
            .is_none()
    );
    let mut start = [0.; 3];
    gradient.set_color_count(start, 4);
    for i in 0..=100 {
        let t = i as f32 / 100.;
        assert!((gradient.sample(start, t)[0] - t).abs() < 0.00001);
    }
    gradient.stops[0].color = [0., 1., 0.];
    gradient.stops[0].percent = 17;
    gradient.stops[1].color = [0., 0., 1.];
    let original = gradient.clone();
    gradient.reverse(&mut start);
    assert_eq!(gradient.stops[1].percent, 83);
    assert_eq!(gradient.stops[1].color, [0., 1., 0.]);
    assert_eq!(gradient.angle, 123.);
    gradient.reverse(&mut start);
    assert_eq!(gradient, original);
    gradient.set_color_count(start, 3);
    assert_eq!(gradient.stops.len(), 1);
    gradient.set_color_count(start, 2);
    assert!(gradient.stops.is_empty());
    assert_eq!(gradient.angle, 123.);
}

#[test]
fn invalid_spacing_or_color_cannot_be_saved() {
    let mut mark = Annotation::new(0, [0., 0., 100., 100.], Kind::Ellipse, Style::default());
    for spacing in [0., -3., 97., f32::NAN] {
        mark.style.hatch_spacing = Some(spacing);
        assert!(mark.validate().is_err());
    }
    mark.style.hatch_spacing = None;
    for (end, angle) in [([1.1; 3], 90.), ([0.; 3], f32::NAN), ([0.; 3], 361.)] {
        mark.style.gradient = Some(Gradient {
            end,
            angle,
            ..Default::default()
        });
        assert!(mark.validate().is_err());
    }
    for percentages in [
        vec![0],
        vec![100],
        vec![70, 50],
        vec![40, 40],
        vec![20, 40, 60],
    ] {
        mark.style.gradient = Some(Gradient {
            stops: percentages
                .into_iter()
                .map(|percent| fill::GradientStop {
                    percent,
                    color: [0.; 3],
                })
                .collect(),
            ..Default::default()
        });
        assert!(mark.validate().is_err());
    }
    mark.style.gradient = Some(Gradient {
        stops: vec![fill::GradientStop {
            percent: 40,
            color: [f32::NAN; 3],
        }],
        ..Default::default()
    });
    assert!(mark.validate().is_err());
}

#[test]
fn pattern_fills_roundtrip_as_vectors_for_rectangles_ovals_and_concave_polygons() {
    let mut marks = vec![];
    for (row, kind) in [
        Kind::Rectangle,
        Kind::Ellipse,
        Kind::Polygon {
            points: vec![
                [0., 0.],
                [1., 0.],
                [1., 0.35],
                [0.35, 0.35],
                [0.35, 1.],
                [0., 1.],
            ],
            closed: true,
        },
    ]
    .into_iter()
    .enumerate()
    {
        for (col, fill_pattern) in FillPattern::ALL.into_iter().enumerate() {
            let x = 20. + col as f32 * 115.;
            let y = 20. + row as f32 * 120.;
            let a = Annotation::new(
                0,
                [x, y, x + 90., y + 90.],
                kind.clone(),
                Style {
                    color: [0.13, 0.2, 0.32],
                    fill: Some([0.25, 0.55, 0.85]),
                    fill_pattern,
                    width: 1.2,
                    ..Default::default()
                },
            );
            let primitives = ann::primitives(&a);
            let fills = primitives
                .iter()
                .filter(|p| {
                    matches!(
                        p,
                        Primitive::Path {
                            fill: true,
                            closed: true,
                            ..
                        }
                    )
                })
                .count();
            assert!(fills >= 1);
            if fill_pattern.has_spacing() {
                assert!(fills > 5);
            } else {
                assert_eq!(fills, 1);
            }
            marks.push(a);
        }
    }
    let bytes = ann::export(&convert::blank(715., 385.).unwrap(), &marks).unwrap();
    let doc = lopdf::Document::load_mem(&bytes).unwrap();
    assert_eq!(ann::load(&doc), marks);
    for d in doc
        .objects
        .values()
        .filter_map(|o| o.as_dict().ok())
        .filter(|d| d.has(b"MyPDFData"))
    {
        let ap = d.get(b"AP").unwrap().as_dict().unwrap().get(b"N").unwrap();
        let stream = doc.dereference(ap).unwrap().1.as_stream().unwrap();
        let operators =
            lopdf::content::Content::decode(&stream.decompressed_content().unwrap()).unwrap();
        let mark: Annotation =
            serde_json::from_slice(d.get(b"MyPDFData").unwrap().as_str().unwrap()).unwrap();
        let paint = if mark.style.fill_pattern == FillPattern::Gradient {
            "sh"
        } else {
            "f"
        };
        assert!(operators.operations.iter().any(|o| o.operator == paint));
        assert!(
            !operators.operations.iter().any(|o| o.operator == "Do"),
            "hatches must remain vector artwork"
        );
    }
    let (size, pixels) = viewer::render_page(&bytes, 0, 1.).unwrap();
    for col in 1..5 {
        let x0 = 20 + col * 115;
        let blue = (25..105)
            .flat_map(|y| (x0 + 5..x0 + 85).map(move |x| (x, y)))
            .filter(|(x, y)| {
                let p = &pixels[(y * size[0] + x) * 4..][..4];
                u16::from(p[2]) > u16::from(p[0]) + 20 && p[2] > p[1]
            })
            .count();
        assert!(
            blue > 80,
            "pattern {col} must be visible at ordinary zoom: {blue}"
        );
        assert!(blue < 4000, "pattern {col} must retain blank space: {blue}");
    }
    if let Some(root) = std::env::var_os("MYPDF_MARKUP_PROOF_DIR") {
        let root = std::path::PathBuf::from(root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("pattern-fills.pdf"), bytes).unwrap();
    }
}

#[test]
fn vector_patterns_are_clipped_to_concave_edges_and_move_with_the_object() {
    let outline = [
        [0., 0.],
        [100., 0.],
        [100., 35.],
        [35., 35.],
        [35., 100.],
        [0., 100.],
    ];
    for pattern in FillPattern::ALL.into_iter().filter(|p| p.has_spacing()) {
        let paths = fill::paths(&outline, pattern, 2.);
        assert!(!paths.is_empty());
        assert!(
            paths.iter().flatten().all(|p| p[0] >= -0.001
                && p[1] >= -0.001
                && p[0] <= 100.001
                && p[1] <= 100.001
                && (p[0] <= 35.001 || p[1] <= 35.001)),
            "hatches must not cross the empty corner: {pattern:?}"
        );
        let moved: Vec<_> = outline.iter().map(|p| [p[0] + 73., p[1] + 46.]).collect();
        let moved = fill::paths(&moved, pattern, 2.);
        assert_eq!(paths.len(), moved.len());
        for (before, after) in paths.iter().flatten().zip(moved.iter().flatten()) {
            assert!((after[0] - before[0] - 73.).abs() < 0.001);
            assert!((after[1] - before[1] - 46.).abs() < 0.001);
        }
    }
}

#[test]
fn patterned_geometry_is_bounded_for_very_large_shapes() {
    let outline = [
        [0., 0.],
        [100_000., 0.],
        [100_000., 100_000.],
        [0., 100_000.],
    ];
    for pattern in FillPattern::ALL.into_iter().filter(|p| p.has_spacing()) {
        let paths = fill::paths_with_spacing(&outline, pattern, 0.1, Some(2.));
        assert!(!paths.is_empty());
        assert!(
            paths.len() < 20_000,
            "bounded pattern geometry: {pattern:?} = {}",
            paths.len()
        );
        assert!(paths.iter().flatten().flatten().all(|v| v.is_finite()));
    }
}

#[test]
fn foreign_native_squiggly_annotations_are_preserved_when_other_objects_change() {
    let bytes = ann::export(&convert::blank(220., 90.).unwrap(), &[squiggly()]).unwrap();
    let mut doc = lopdf::Document::load_mem(&bytes).unwrap();
    for object in doc.objects.values_mut() {
        if let Ok(d) = object.as_dict_mut() {
            for key in [b"MyPDFData".as_slice(), b"MyPDFState", b"MyPDFApDigest"] {
                d.remove(key);
            }
        }
    }
    let mut foreign = vec![];
    doc.save_to(&mut foreign).unwrap();
    assert!(
        ann::load(&doc).is_empty(),
        "foreign markup must not be mistaken for managed metadata"
    );
    let saved = ann::export(&foreign, &[]).unwrap();
    let saved_doc = lopdf::Document::load_mem(&saved).unwrap();
    assert_eq!(
        saved_doc
            .objects
            .values()
            .filter_map(|o| o.as_dict().ok())
            .filter(|d| {
                d.get(b"Subtype").and_then(lopdf::Object::as_name).ok() == Some(b"Squiggly")
            })
            .count(),
        1
    );
    assert_eq!(
        viewer::render_page(&foreign, 0, 2.).unwrap(),
        viewer::render_page(&saved, 0, 2.).unwrap()
    );
}

#[test]
fn hatch_fills_keep_their_geometry_when_the_border_is_wavy() {
    let mut mark = Annotation::new(
        0,
        [10., 10., 110., 100.],
        Kind::Ellipse,
        Style {
            fill: Some([0.2, 0.55, 0.85]),
            fill_pattern: FillPattern::Crosshatch,
            ..Default::default()
        },
    );
    let fills = |a: &Annotation| {
        ann::primitives(a)
            .into_iter()
            .filter_map(|p| match p {
                Primitive::Path {
                    points,
                    fill: true,
                    closed: true,
                } => Some(points),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let solid_border = fills(&mark);
    mark.style.stroke = StrokeStyle::Wave;
    assert_eq!(
        fills(&mark),
        solid_border,
        "drawing border styles must not distort hatch lines"
    );
}

/// Exercise the same geometry used by hover, selection handles and the canvas.
/// Compare timings between optimized builds, never against a CI wall-clock limit.
#[test]
#[ignore = "opt-in drawing performance comparison"]
fn dense_fill_interaction_cost() {
    use std::{hint::black_box, time::Instant};
    let mut shapes = vec![];
    for pattern in [FillPattern::Dots, FillPattern::Crosshatch] {
        for kind in [Kind::Rectangle, Kind::Ellipse] {
            let mut a = Annotation::new(
                0,
                [15., 20., 395., 275.],
                kind,
                Style {
                    fill: Some([0.2, 0.75, 0.4]),
                    fill_pattern: pattern,
                    hatch_spacing: Some(3.),
                    ..Default::default()
                },
            );
            a.rotate_by(27.);
            shapes.push(a);
        }
    }
    let now = Instant::now();
    for _ in 0..50 {
        for a in &shapes {
            assert!(!black_box(a).hit_test([700., 710.], 1.));
            assert!(black_box(a).hit_test(a.rotated([175., 140.]), 1.));
            black_box(a.bounds());
        }
    }
    let selection = now.elapsed();
    let now = Instant::now();
    for _ in 0..20 {
        for a in &shapes {
            assert!(black_box(ann::primitives(a)).len() > 10);
        }
    }
    println!(
        "selection_us={} paint_paths_us={}",
        selection.as_micros(),
        now.elapsed().as_micros()
    );
}

#[test]
fn patterned_shape_picking_uses_its_silhouette_through_flips_and_rotation() {
    let mut a = Annotation::new(
        0,
        [30., 30., 260., 250.],
        Kind::Polygon {
            points: vec![
                [0., 0.],
                [1., 0.],
                [1., 0.35],
                [0.35, 0.35],
                [0.35, 1.],
                [0., 1.],
            ],
            closed: true,
        },
        Style {
            fill: Some([0.1, 0.5, 0.3]),
            hatch_spacing: Some(20.),
            ..Default::default()
        },
    );
    a.rotate_by(33.);
    a.flip_horizontal();
    for stroke in [StrokeStyle::Solid, StrokeStyle::Wave, StrokeStyle::Dashed] {
        a.style.stroke = stroke;
        for pattern in [
            FillPattern::Dots,
            FillPattern::Diagonal,
            FillPattern::Crosshatch,
            FillPattern::Horizontal,
        ] {
            a.style.fill_pattern = pattern;
            let bounds = a.bounds();
            assert!(a.hit_test(a.rotated([70., 70.]), 0.1));
            assert!(!a.hit_test(a.rotated([200., 200.]), 0.1));
            assert!(!a.hit_test(a.rotated([10., 10.]), 1.));
            let mut paths = 0;
            for primitive in ann::primitives(&a) {
                if let Primitive::Path {
                    points, fill: true, ..
                } = primitive
                {
                    paths += 1;
                    for point in points {
                        let [x, y] = a.rotated(point);
                        assert!(
                            bounds[0] - 0.001 <= x
                                && x <= bounds[2] + 0.001
                                && bounds[1] - 0.001 <= y
                                && y <= bounds[3] + 0.001
                        );
                    }
                }
            }
            assert!(paths > 1);
        }
    }
}
