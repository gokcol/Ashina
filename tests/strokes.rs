use mypdf_milestone0::{
    annotations::{
        self as ann, Annotation, Kind, LineOptions, Primitive, StrokeStyle, Style, Symbol,
    },
    assets, convert, stroke,
};

#[test]
fn stroke_patterns_continue_across_corners_and_waves_close() {
    let ring = assets::builtin_assets()
        .into_iter()
        .find(|a| a.asset.name == "Circle")
        .unwrap();
    let Kind::Vector { polygons } = ring.asset.kind else {
        panic!()
    };
    assert_eq!(
        stroke::outlines(&polygons).len(),
        2,
        "ring outlines must exclude internal construction edges"
    );
    let marks = stroke::path(
        vec![[0., 0.], [5., 0.], [5., 40.]],
        false,
        2.,
        StrokeStyle::Dashed,
    );
    let Primitive::Path { points, .. } = &marks[0] else {
        panic!()
    };
    assert_eq!(
        points,
        &vec![[0., 0.], [5., 0.], [5., 3.]],
        "dash must turn a corner without restarting"
    );
    let dots = stroke::path(
        vec![[0., 0.], [5., 0.], [5., 40.]],
        false,
        2.,
        StrokeStyle::Dotted,
    );
    assert!(matches!(dots[1], Primitive::Dot { center: [5., 1.] }));
    let wave = stroke::path(
        vec![[0., 0.], [100., 0.], [100., 70.], [0., 70.]],
        true,
        2.,
        StrokeStyle::Wave,
    );
    let Primitive::Path { points, closed, .. } = &wave[0] else {
        panic!()
    };
    assert!(*closed);
    assert!(points.len() > 100);
    assert!((points[0][0] - points.last().unwrap()[0]).abs() < 0.001);
    assert!((points[0][1] - points.last().unwrap()[1]).abs() < 0.001);
    assert!(
        points.iter().any(|p| p[1] < -1.),
        "wave must have visible amplitude"
    );
    assert!(stroke::path(vec![[0., 0.], [0., 0.]], true, 2., StrokeStyle::Wave).is_empty());
}

#[test]
fn zigzag_has_taller_and_more_frequent_peaks_than_wavy() {
    for width in [0.5_f32, 1.5, 2., 5.] {
        let unit = width.max(0.6);
        let end = [112. * unit, 0.];
        for (style, peaks, height) in [
            (StrokeStyle::Zigzag, 14, 2. * unit),
            (StrokeStyle::Wave, 8, 1.2 * unit),
        ] {
            let path = stroke::path(vec![[0., 0.], end], false, width, style);
            let Primitive::Path { points, .. } = &path[0] else {
                panic!()
            };
            let maxima: Vec<_> = points
                .windows(3)
                .filter(|p| p[1][1] > p[0][1] && p[1][1] > p[2][1])
                .collect();
            assert_eq!(maxima.len(), peaks);
            assert!(maxima.iter().all(|p| (p[1][1] - height).abs() < 0.001));
            assert_eq!(points.first(), Some(&[0., 0.]));
            assert_eq!(points.last(), Some(&end));
        }
    }
}

#[test]
fn older_pdfs_keep_original_wave_and_zigzag_geometry_through_edits() {
    let source = convert::blank(320., 120.).unwrap();
    for stroke in [StrokeStyle::Wave, StrokeStyle::Zigzag] {
        let mut a = Annotation::new(
            0,
            [20., 30., 244., 50.],
            Kind::Line {
                start: [0., 0.5],
                end: [1., 0.5],
                arrow: false,
            },
            Style {
                stroke,
                width: 2.,
                ..Default::default()
            },
        );
        // Earlier files wrote these dimensions to the appearance but left them
        // implicit in the editable metadata.
        let data = serde_json::to_string(&a).unwrap();
        a.style.set_line_options(LineOptions {
            spacing: Some(16.),
            amplitude: Some(2.4),
            ..Default::default()
        });
        let bytes = ann::export(&source, std::slice::from_ref(&a)).unwrap();
        let mut doc = lopdf::Document::load_mem(&bytes).unwrap();
        let d = doc
            .objects
            .values_mut()
            .filter_map(|v| v.as_dict_mut().ok())
            .find(|d| d.has(b"MyPDFData"))
            .unwrap();
        d.set("MyPDFData", lopdf::Object::string_literal(data));
        d.remove(b"MyPDFPatternVersion");
        d.get_mut(b"MyPDFState")
            .unwrap()
            .as_dict_mut()
            .unwrap()
            .remove(b"MyPDFPatternVersion");
        let mut loaded = ann::load(&doc).pop().unwrap();
        let line = |a: &Annotation| match ann::primitives(a).remove(0) {
            Primitive::Path { points, .. } => points,
            _ => panic!(),
        };
        assert_eq!(line(&loaded), line(&a));
        loaded.style.width = 3.;
        let updated = ann::export(&source, &[loaded]).unwrap();
        let mut reopened = ann::load(&lopdf::Document::load_mem(&updated).unwrap())
            .pop()
            .unwrap();
        assert_eq!(reopened.style.stroke_spacing(), 24.);
        assert_eq!(reopened.style.stroke_amplitude(), 1.2 * 3.);
        reopened.style.set_line_options(a.style.line_options());
        assert_eq!(reopened.style.stroke_spacing(), 16.);
        assert_eq!(reopened.style.stroke_amplitude(), 2.4);
    }
}

#[test]
fn dash_zigzag_wavy_and_cross_ticks_obey_custom_spacing() {
    let points = |p: &Primitive| match p {
        Primitive::Path { points, .. } => points.clone(),
        _ => panic!("Expected vector stroke"),
    };
    let path = |style| {
        stroke::path_with_options(
            vec![[0., 0.], [32., 0.]],
            false,
            2.,
            style,
            Some(8.),
            Some(3.),
        )
    };
    let dashes = path(StrokeStyle::ShortDash);
    assert_eq!(points(&dashes[0]), [[0., 0.], [3.5, 0.]]);
    assert_eq!(points(&dashes[1]), [[11.5, 0.], [15., 0.]]);
    let zigzag = path(StrokeStyle::Zigzag);
    let teeth = points(&zigzag[0]);
    assert_eq!(teeth.len(), 17);
    assert_eq!(
        &teeth[..5],
        &[[0., 0.], [2., 3.], [4., 0.], [6., -3.], [8., 0.]]
    );
    assert_eq!(teeth.last(), Some(&[32., 0.]));
    let wave = points(&path(StrokeStyle::Wave)[0]);
    assert_eq!(wave[4], [2., 3.]);
    assert_eq!(wave[20], [10., 3.]);
    let ticks = path(StrokeStyle::CrossTicks);
    assert_eq!(ticks.len(), 5);
    assert_eq!(points(&ticks[0]), [[0., 0.], [32., 0.]]);
    for (i, tick) in ticks[1..].iter().enumerate() {
        let x = 4. + 8. * i as f32;
        assert_eq!(points(tick), [[x, -3.], [x, 3.]]);
    }
    let corner = stroke::path_with_options(
        vec![[0., 0.], [4., 0.], [4., 12.]],
        false,
        2.,
        StrokeStyle::CrossTicks,
        Some(8.),
        Some(3.),
    );
    let diagonal = points(&corner[1]);
    assert!((diagonal[0][0] + diagonal[0][1] - 4.).abs() < 1e-5);
    assert_eq!(points(&corner[2]), [[7., 8.], [1., 8.]]);
}

#[test]
fn dense_patterns_on_extreme_paths_remain_bounded_and_finite() {
    for style in StrokeStyle::ALL {
        for end in [0.00011, 1_000_000.] {
            let pieces = stroke::path_with_options(
                vec![[0., 0.], [end, 0.], [end, 0.001]],
                false,
                0.1,
                style,
                Some(1.),
                Some(1.),
            );
            assert!(!pieces.is_empty());
            assert!(pieces.len() <= 6001);
            for p in pieces {
                match p {
                    Primitive::Path { points, .. } => {
                        assert!(points.len() <= 24003);
                        assert!(points.iter().flatten().all(|v| v.is_finite()));
                    }
                    Primitive::Dot { center } => assert!(center.iter().all(|v| v.is_finite())),
                    _ => panic!("Unexpected mark"),
                }
            }
        }
    }
}

#[test]
fn every_drawing_stroke_style_roundtrips_with_vector_appearances() {
    let kinds = vec![
        Kind::Line {
            start: [0., 0.8],
            end: [1., 0.2],
            arrow: false,
        },
        Kind::Line {
            start: [0., 0.8],
            end: [1., 0.2],
            arrow: true,
        },
        Kind::DoubleArrow {
            start: [0., 0.8],
            end: [1., 0.2],
        },
        Kind::Rectangle,
        Kind::Ellipse,
        Kind::Polygon {
            points: vec![[0., 0.9], [0.5, 0.], [1., 0.8]],
            closed: false,
        },
        Kind::Polygon {
            points: vec![[0., 0.9], [0.5, 0.], [1., 0.8]],
            closed: true,
        },
        Kind::Ink {
            strokes: vec![vec![[0., 0.8], [0.3, 0.3], [0.6, 0.9], [1., 0.1]]],
        },
        Kind::Symbol(Symbol::Check),
        Kind::Symbol(Symbol::Star),
    ];
    let mut entries = vec![];
    for (row, kind) in kinds.iter().enumerate() {
        for (col, stroke) in StrokeStyle::ALL.into_iter().enumerate() {
            let x = 35. + col as f32 * 113.;
            let y = 50. + row as f32 * 72.;
            let a = Annotation::new(
                0,
                [x, y, x + 80., y + 42.],
                kind.clone(),
                Style {
                    stroke,
                    width: 1.7,
                    fill: matches!(
                        kind,
                        Kind::Rectangle | Kind::Ellipse | Kind::Polygon { closed: true, .. }
                    )
                    .then_some([0.88, 0.94, 0.97]),
                    ..Default::default()
                },
            );
            if matches!(kind, Kind::Rectangle | Kind::Ellipse) {
                let p = ann::primitives(&a);
                assert!(
                    p.iter()
                        .any(|p| matches!(p, Primitive::Path { fill: true, .. }))
                );
                assert!(p.iter().any(|p| matches!(
                    p,
                    Primitive::Path { fill: false, .. } | Primitive::Dot { .. }
                )));
            }
            entries.push(a);
        }
    }
    let width = 70. + StrokeStyle::ALL.len() as f32 * 113.;
    let bytes = ann::export(&convert::blank(width, 800.).unwrap(), &entries).unwrap();
    let doc = lopdf::Document::load_mem(&bytes).unwrap();
    assert_eq!(ann::load(&doc), entries);
    for d in doc
        .objects
        .values()
        .filter_map(|o| o.as_dict().ok())
        .filter(|d| d.has(b"MyPDFData"))
    {
        let a: Annotation =
            serde_json::from_slice(d.get(b"MyPDFData").unwrap().as_str().unwrap()).unwrap();
        let ap = d.get(b"AP").unwrap().as_dict().unwrap().get(b"N").unwrap();
        let stream = doc.dereference(ap).unwrap().1.as_stream().unwrap();
        let data = stream
            .decompressed_content()
            .unwrap_or_else(|_| stream.content.clone());
        let operators = lopdf::content::Content::decode(&data).unwrap();
        assert!(
            operators
                .operations
                .iter()
                .any(|o| o.operator == "S" || o.operator == "f")
        );
        assert!(
            !operators.operations.iter().any(|o| o.operator == "Do"),
            "strokes stay vector, including waves and dots"
        );
        if a.style.stroke.dash_array(a.style.width).is_some() {
            assert_eq!(
                d.get(b"BS")
                    .unwrap()
                    .as_dict()
                    .unwrap()
                    .get(b"S")
                    .unwrap()
                    .as_name()
                    .unwrap(),
                b"D"
            );
        }
    }
    if let Some(root) = std::env::var_os("MYPDF_STROKE_PROOF_DIR") {
        let root = std::path::PathBuf::from(root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("stroke-styles.pdf"), bytes).unwrap();
    }
    for asset in assets::builtin_assets() {
        for stroke in StrokeStyle::ALL {
            let mut a = Annotation::new(
                0,
                [100., 100., 250., 250.],
                asset.asset.kind.clone(),
                asset.asset.style.clone(),
            );
            a.style.stroke = stroke;
            a.rotation = 27.;
            let bytes = ann::export(&convert::blank(400., 400.).unwrap(), &[a.clone()]).unwrap();
            assert_eq!(
                ann::load(&lopdf::Document::load_mem(&bytes).unwrap()),
                vec![a]
            );
        }
    }
}

#[test]
fn legacy_styles_default_to_solid_and_live_history_is_save_safe() {
    let mut json = serde_json::to_value(Style::default()).unwrap();
    json.as_object_mut().unwrap().remove("stroke");
    assert_eq!(
        serde_json::from_value::<Style>(json).unwrap().stroke,
        StrokeStyle::Solid
    );
    let mark = Annotation::new(0, [10., 10., 80., 90.], Kind::Rectangle, Style::default());
    let mut session = ann::Session::new(
        convert::blank(200., 200.).unwrap().into(),
        vec![mark.clone()],
        true,
    );
    let mut changed = mark.clone();
    let mut token = None;
    for width in [3., 4., 5.] {
        changed.style.width = width;
        session.commit_live(vec![changed.clone()], token).unwrap();
        assert!(session.dirty());
        token = Some(session.revision());
        let saved = session.snapshot_bytes().unwrap();
        assert_eq!(
            ann::load(&lopdf::Document::load_mem(&saved).unwrap()),
            vec![changed.clone()]
        );
    }
    session.undo();
    assert_eq!(session.annotations, vec![mark.clone()]);
    session.redo();
    assert_eq!(session.annotations, vec![changed.clone()]);
    session.mark_saved(session.revision());
    changed.style.stroke = StrokeStyle::Dotted;
    session
        .commit_live(vec![changed.clone()], Some(session.revision()))
        .unwrap();
    assert!(session.dirty());
    session.undo();
    assert!(
        !session.dirty(),
        "undo must reach a saved checkpoint inside a live gesture"
    );
    assert_eq!(session.annotations[0].style.stroke, StrokeStyle::Solid);
    // A stale gesture token cannot erase the history of an unrelated document change.
    let old = token;
    session.commit(vec![mark.clone()]).unwrap();
    session.commit_live(vec![changed.clone()], old).unwrap();
    session.undo();
    assert_eq!(session.annotations, vec![mark]);
}
