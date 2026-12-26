//! Check the actual PDF primitives as well as the editable annotation metadata.
use lopdf::{Dictionary, Document};
use mypdf_milestone0::{
    annotations::{
        self as ann, Annotation, Kind, LineEndings, Point2, Session, Style,
        connector::{self, Routing},
        line_label::{LineLabel, Position, Unit},
    },
    convert, viewer,
};

const HEIGHT: f32 = 380.;
const START: Point2 = [90., 110.];
const END: Point2 = [330., 230.];

fn line() -> Annotation {
    Annotation::new(
        0,
        [START[0], START[1], END[0], END[1]],
        Kind::Line {
            start: [0., 0.],
            end: [1., 1.],
            arrow: false,
        },
        Style::default(),
    )
}

fn native_line(doc: &Document) -> &Dictionary {
    let page = doc.get_dictionary(doc.get_pages()[&1]).unwrap();
    let mut lines = page
        .get(b"Annots")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|obj| doc.dereference(obj).unwrap().1.as_dict().unwrap())
        .filter(|d| {
            matches!(
                d.get(b"Subtype").unwrap().as_name().unwrap(),
                b"Line" | b"PolyLine"
            )
        });
    let d = lines.next().expect("Missing native connector");
    assert!(lines.next().is_none(), "Resaving duplicated a connector");
    d
}

fn vertices(d: &Dictionary) -> Vec<Point2> {
    let key = match d.get(b"Subtype").unwrap().as_name().unwrap() {
        b"Line" => b"L".as_slice(),
        b"PolyLine" => b"Vertices",
        _ => unreachable!(),
    };
    let coords = d.get(key).unwrap().as_array().unwrap();
    assert_eq!(coords.len() % 2, 0);
    // Native PDF coordinates use a bottom-left origin on this uncropped page.
    coords
        .chunks_exact(2)
        .map(|p| [p[0].as_float().unwrap(), HEIGHT - p[1].as_float().unwrap()])
        .collect()
}

fn close(actual: Point2, expected: Point2) {
    assert!(
        (actual[0] - expected[0]).hypot(actual[1] - expected[1]) < 0.002,
        "Expected {expected:?}, got {actual:?}"
    );
}

// The PDF appearance can look correct in one reader even when another reader
// regenerates an incorrect path from /Vertices. Check both representations.
fn painted_path(doc: &Document, native: &Dictionary) -> Vec<Point2> {
    let normal = native
        .get(b"AP")
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"N")
        .unwrap();
    let stream = doc.dereference(normal).unwrap().1.as_stream().unwrap();
    let bytes = stream
        .decompressed_content()
        .unwrap_or_else(|_| stream.content.clone());
    let content = lopdf::content::Content::decode(&bytes).unwrap();
    assert!(content.operations.iter().any(|op| op.operator == "S"));
    content
        .operations
        .iter()
        .filter(|op| matches!(op.operator.as_str(), "m" | "l"))
        .map(|op| {
            [
                op.operands[0].as_float().unwrap(),
                op.operands[1].as_float().unwrap(),
            ]
        })
        .collect()
}

#[test]
fn all_routes_reopen_and_export_the_edited_geometry_as_native_paths() {
    let source = convert::blank(480., HEIGHT).unwrap();
    for route in [
        Routing::Straight,
        Routing::Elbow,
        Routing::Stepped,
        Routing::Curve,
        Routing::SCurve,
        Routing::Segments,
        Routing::Bezier,
    ] {
        let mut a = line();
        connector::set_route(&mut a, route);
        match route {
            Routing::Straight => {}
            Routing::Elbow => {
                let options = a.object.connector.as_mut().unwrap();
                options.vertical_first = true;
                options.radius = 12.;
            }
            Routing::Stepped => connector::move_control(&mut a, 0, [174., 170.]),
            Routing::Curve | Routing::SCurve => {
                connector::move_control(&mut a, 0, [140., 70.]);
                let y = if route == Routing::Curve { 90. } else { 310. };
                connector::move_control(&mut a, 1, [300., y]);
            }
            Routing::Segments => {
                connector::edit_bends(&mut a, None);
                connector::move_control(&mut a, 0, [198., 74.]);
                connector::move_control(&mut a, 1, [255., 266.]);
            }
            Routing::Bezier => {
                connector::move_control(&mut a, 0, [170., 30.]);
                connector::move_control(&mut a, 1, [250., 310.]);
                connector::add_point(&mut a);
                close(connector::controls(&a)[2], [210., 170.]);
                connector::move_control(&mut a, 2, [210., 110.]);
            }
        }
        let bytes = ann::export(&source, std::slice::from_ref(&a)).unwrap();
        let doc = Document::load_mem(&bytes).unwrap();
        let saved = ann::load(&doc);
        assert_eq!(saved, [a]);
        assert_eq!(connector::routing(&saved[0]), route);
        let native = native_line(&doc);
        assert_eq!(
            native.get(b"Subtype").unwrap().as_name().unwrap() == b"Line",
            route == Routing::Straight
        );
        let path = vertices(native);
        close(path[0], START);
        close(*path.last().unwrap(), END);
        // Compare against hand-calculated points to catch reconstruction from
        // just the endpoints instead of the edited bends and curve handles.
        match route {
            Routing::Straight => assert_eq!(path.len(), 2),
            Routing::Elbow => {
                assert!(path.len() > 3);
                close(path[1], [90., 218.]);
                close(path[path.len() / 2], [93., 227.]);
                close(path[path.len() - 2], [102., 230.]);
            }
            Routing::Stepped => {
                assert_eq!(path.len(), 4);
                close(path[1], [174., 110.]);
                close(path[2], [174., 230.]);
            }
            Routing::Curve | Routing::SCurve => {
                assert!(path.len() > 4);
                // Cubic at t=1/2: (start + 3 * (c1 + c2) + end) / 8.
                let mid_y = if route == Routing::Curve { 102.5 } else { 185. };
                close(path[path.len() / 2], [217.5, mid_y]);
            }
            Routing::Segments => {
                assert_eq!(path.len(), 4);
                close(path[1], [198., 74.]);
                close(path[2], [255., 266.]);
            }
            Routing::Bezier => {
                // The shared anchor and its two tangent handles moved up by
                // 60 pt. Each cubic's midpoint must move up by 30 pt.
                for [x, y] in [[150., 76.25], [210., 110.], [270., 203.75]] {
                    assert!(
                        path.iter().any(|p| (p[0] - x).hypot(p[1] - y) < 0.002),
                        "Missing cubic point at ({x}, {y})"
                    );
                }
            }
        }
        // Unrotated open shafts use page-space points in their appearance.
        let painted = painted_path(&doc, native);
        assert_eq!(painted.len(), path.len());
        for (point, expected) in path.into_iter().zip(painted) {
            close(point, expected);
        }
    }
}

#[test]
fn bezier_points_can_be_edited_undone_and_resaved_with_dimension_ends_and_label() {
    let mut a = line();
    a.style.line_endings = Some(LineEndings::dimension(true, 14.));
    a.object.line_label = Some(Box::new(LineLabel {
        text: "Cable".into(),
        position: Position::Above,
        length: true,
        unit: Unit::Pt,
        ..Default::default()
    }));
    connector::set_route(&mut a, Routing::Bezier);
    connector::add_point(&mut a);
    connector::move_control(&mut a, 2, [175., 240.]);
    let source = convert::blank(480., HEIGHT).unwrap();
    let bytes = ann::export(&source, std::slice::from_ref(&a)).unwrap();
    let doc = Document::load_mem(&bytes).unwrap();
    let mut session = Session::new(bytes.into(), ann::load(&doc), true);
    assert_eq!(session.annotations, std::slice::from_ref(&a));
    let mut edited = a.clone();
    connector::add_point(&mut edited);
    assert_eq!(connector::controls(&edited).len(), 8);
    connector::remove_point(&mut edited, 2);
    assert_eq!(connector::controls(&edited).len(), 5);
    connector::move_control(&mut edited, 2, [200., 70.]);
    session.commit(vec![edited.clone()]).unwrap();
    session.undo();
    assert_eq!(session.annotations, [a]);
    session.redo();
    assert_eq!(session.annotations, [edited]);

    let bytes = ann::export(&session.source, &session.annotations).unwrap();
    let reopened = Document::load_mem(&bytes).unwrap();
    assert_eq!(ann::load(&reopened), session.annotations);
    let d = native_line(&reopened);
    let path = vertices(d);
    assert!(path.iter().any(|p| (p[0] - 200.).hypot(p[1] - 70.) < 0.002));
    let length: f32 = path
        .windows(2)
        .map(|w| (w[0][0] - w[1][0]).hypot(w[0][1] - w[1][1]))
        .sum();
    let caption = lopdf::decode_text_string(d.get(b"Contents").unwrap()).unwrap();
    let measured: f32 = caption
        .strip_prefix("Cable · ")
        .unwrap()
        .strip_suffix(" pt")
        .unwrap()
        .parse()
        .unwrap();
    assert!((measured - length).abs() < 0.01);
    let endings = d.get(b"LE").unwrap().as_array().unwrap();
    assert_eq!(endings.len(), 2);
    assert!(
        endings
            .iter()
            .all(|e| e.as_name().unwrap() == b"ClosedArrow")
    );
    viewer::render_page(&bytes, 0, 1.).unwrap();
}

#[test]
fn coincident_routed_ends_still_write_two_native_vertices() {
    let source = convert::blank(480., HEIGHT).unwrap();
    for route in [Routing::Elbow, Routing::Stepped] {
        let mut a = line();
        connector::set_route(&mut a, route);
        connector::move_end(&mut a, 1, START);
        let bytes = ann::export(&source, std::slice::from_ref(&a)).unwrap();
        let doc = Document::load_mem(&bytes).unwrap();
        let path = vertices(native_line(&doc));
        assert!(path.len() >= 2, "{route:?} lost one endpoint");
        close(path[0], START);
        close(*path.last().unwrap(), START);
        assert_eq!(ann::load(&doc), [a]);
    }
}

#[test]
fn linked_shape_move_after_reopen_updates_one_endpoint_and_the_saved_measurement() {
    let left = Annotation::new(0, [30., 80., 90., 140.], Kind::Rectangle, Style::default());
    let right = Annotation::new(
        0,
        [330., 200., 400., 260.],
        Kind::Rectangle,
        Style::default(),
    );
    let mut a = line();
    connector::set_route(&mut a, Routing::Stepped);
    connector::move_control(&mut a, 0, [180., 170.]);
    assert!(connector::snap(&mut a, 0, std::slice::from_ref(&left), 2.));
    assert!(connector::snap(&mut a, 1, std::slice::from_ref(&right), 2.));
    a.style.line_endings = Some(LineEndings::dimension(true, 14.));
    a.object.line_label = Some(Box::new(LineLabel {
        text: "Duct".into(),
        position: Position::Above,
        length: true,
        unit: Unit::Pt,
        scale: 2.,
        ..Default::default()
    }));
    // Put the connecting line *before* its targets in PDF stacking order.
    let objects = vec![a, left, right];
    let bytes = ann::export(&convert::blank(480., HEIGHT).unwrap(), &objects).unwrap();
    let doc = Document::load_mem(&bytes).unwrap();
    let native = native_line(&doc);
    assert_eq!(
        lopdf::decode_text_string(native.get(b"Contents").unwrap()).unwrap(),
        "Duct · 720 pt"
    );
    let mut session = Session::new(bytes.into(), ann::load(&doc), true);
    assert_eq!(session.annotations, objects);
    let mut moved = session.annotations.clone();
    moved[1].rect = [50., 90., 110., 150.];
    session.commit(moved).unwrap();
    let updated = session.annotations.clone();
    let [first, last] = connector::ends(&updated[0]).unwrap();
    close(first, [110., 120.]);
    close(last, END);
    assert_eq!(
        updated[0].object.connector.as_ref().unwrap().targets,
        objects[0].object.connector.as_ref().unwrap().targets
    );
    session.undo();
    assert_eq!(session.annotations, objects);
    session.redo();
    assert_eq!(session.annotations, updated);

    let bytes = ann::export(&session.source, &session.annotations).unwrap();
    let reopened = Document::load_mem(&bytes).unwrap();
    assert_eq!(ann::load(&reopened), updated);
    let d = native_line(&reopened);
    assert_eq!(
        lopdf::decode_text_string(d.get(b"Contents").unwrap()).unwrap(),
        "Duct · 660 pt"
    );
    let path = vertices(d);
    assert_eq!(path.len(), 4);
    for (p, q) in path
        .into_iter()
        .zip([[110., 120.], [180., 120.], [180., 230.], END])
    {
        close(p, q);
    }
    let endings = d.get(b"LE").unwrap().as_array().unwrap();
    assert_eq!(endings.len(), 2);
    assert!(
        endings
            .iter()
            .all(|e| e.as_name().unwrap() == b"ClosedArrow")
    );
    viewer::render_page(&bytes, 0, 1.).unwrap();
}
