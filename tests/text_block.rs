use lopdf::{
    Document, Object, Stream,
    content::{Content, Operation},
    dictionary,
};
use mypdf_milestone0::{
    annotations as ann, content, convert, document, text_block::*, text_geometry,
};

fn block(runs: Vec<(usize, String)>) -> Replacement {
    Replacement {
        spans: vec![],
        layout: vec![],
        selection: Selection {
            runs,
            annotations: vec![],
        },
        text: "Edited together in İstanbul\nA new second line\nAnd a third".into(),
        rect: [48., 70., 440., 170.],
        size: 18.,
        color: [0.1, 0.3, 0.6],
        format: Default::default(),
    }
}

#[test]
fn rectangular_block_replaces_multiple_lines_and_text_boxes_with_one_undo_step() {
    let blank = convert::blank(595., 842.).unwrap();
    let source = content::add_text(
        &blank,
        1,
        "First line\nSecond line",
        [50., 70., 400., 70.],
        18.,
        [0.; 3],
    )
    .unwrap();
    let source = content::add_text(
        &source,
        1,
        "Keep this line",
        [50., 350., 400., 60.],
        18.,
        [0.; 3],
    )
    .unwrap();
    let annotation = ann::Annotation::new(
        0,
        [50., 160., 400., 200.],
        ann::Kind::Text {
            text: "A text box".into(),
        },
        ann::Style::default(),
    );
    let id = annotation.id.clone();
    let source = ann::export(&source, &[annotation]).unwrap();
    let before = text_geometry::runs(&source, 1).unwrap();
    let mut edit = block(vec![(0, "First line".into()), (1, "Second line".into())]);
    edit.selection.annotations.push((id, "A text box".into()));
    let output = replace(&source, 1, &edit).unwrap();
    let rotated = replace_rotated(&source, 1, &edit, -15.).unwrap();
    let marks = ann::load(&Document::load_mem(&rotated).unwrap());
    assert_eq!(marks.len(), 1);
    assert_eq!(marks[0].kind.text(), Some(edit.text.as_str()));
    assert_eq!(marks[0].rotation, -15.);
    let kept = &text_geometry::runs(&rotated, 1).unwrap()[2];
    assert_eq!(kept.rect, before[2].rect);
    assert_eq!(kept.text, "Keep this line");
    let mut unmapped = edit.clone();
    unmapped.text.push(char::REPLACEMENT_CHARACTER);
    assert!(replace_rotated(&source, 1, &unmapped, -15.).is_err());
    if let Ok(dir) = std::env::var("MYPDF_BLOCK_PROOF_DIR") {
        let dir = std::path::Path::new(&dir);
        mypdf_milestone0::write_new(&dir.join("original.pdf"), &source).unwrap();
        mypdf_milestone0::write_new(&dir.join("edited.pdf"), &output).unwrap();
    }
    let after = text_geometry::runs(&output, 1).unwrap();
    assert_eq!(before[2].rect, after[2].rect);
    let text = convert::export_text(&output, &[0], convert::Format::Text).unwrap();
    let text = String::from_utf8(text).unwrap();
    assert!(
        text.contains("Edited together in İstanbul") && text.contains("And a third"),
        "{text}"
    );
    for old in ["First line", "Second line", "A text box"] {
        assert!(!text.contains(old), "old text survived: {old}");
    }
    assert!(ann::load(&Document::load_mem(&output).unwrap()).is_empty());
    let mut session = ann::Session::new(
        source.clone().into(),
        ann::load(&Document::load_mem(&source).unwrap()),
        true,
    );
    session.commit_document(output.clone()).unwrap();
    session.undo();
    assert_eq!(&*session.source, &source);
    assert_eq!(session.annotations.len(), 1);
    session.redo();
    assert_eq!(&*session.source, &output);
    // Overflow/stale selections fail before the caller commits any document bytes.
    edit.rect[3] = 20.;
    assert!(replace(&source, 1, &edit).is_err());
    edit.rect[3] = 170.;
    edit.selection.runs[0].1 = "Stale text".into();
    assert!(replace(&source, 1, &edit).is_err());
}

#[test]
fn block_edit_preserves_crop_rotation_other_pages_and_images() {
    let original = document::fixture(&document::default_font().unwrap()).unwrap();
    let original = mypdf_milestone0::pages::apply(
        &original,
        &mypdf_milestone0::pages::Operation::Crop {
            pages: vec![0, 1],
            margins: [12.; 4],
        },
    )
    .unwrap();
    for page in [1, 2] {
        let source = content::add_text(
            &original,
            page,
            "First selected line\nSecond selected line",
            [40., 300., 420., 75.],
            18.,
            [0.; 3],
        )
        .unwrap();
        let before = text_geometry::runs(&source, page).unwrap();
        let selected = before
            .iter()
            .enumerate()
            .filter(|(_, r)| r.text.contains("selected line"))
            .map(|(i, r)| (i, r.text.clone()))
            .collect();
        let mut edit = block(selected);
        edit.rect = [40., 300., 420., 110.];
        let result = replace(&source, page, &edit).unwrap();
        let a = Document::load_mem(&source).unwrap();
        let b = Document::load_mem(&result).unwrap();
        assert_eq!(
            a.get_page_content(a.get_pages()[&(3 - page)]),
            b.get_page_content(b.get_pages()[&(3 - page)])
        );
        let images = |d: &Document| {
            d.objects
                .values()
                .filter_map(|o| o.as_stream().ok())
                .filter(|s| {
                    s.dict
                        .get(b"Subtype")
                        .and_then(Object::as_name)
                        .is_ok_and(|v| v == b"Image")
                })
                .map(|s| s.content.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(images(&a), images(&b));
        let extracted =
            convert::export_text(&result, &[page as usize - 1], convert::Format::Text).unwrap();
        assert!(
            String::from_utf8(extracted)
                .unwrap()
                .contains("And a third")
        );
    }
}

#[test]
fn partial_shared_line_is_rejected_but_whole_line_can_be_reflowed() {
    let mut d = Document::load_mem(&convert::blank(595., 842.).unwrap()).unwrap();
    let page = d.get_pages()[&1];
    let font =
        d.add_object(dictionary! {"Type"=>"Font","Subtype"=>"Type1","BaseFont"=>"Helvetica"});
    d.get_dictionary_mut(page)
        .unwrap()
        .set("Resources", dictionary! {"Font"=>dictionary!{"F1"=>font}});
    let operations = vec![
        Operation::new("BT", vec![]),
        Operation::new("Tf", vec![Object::Name(b"F1".to_vec()), 18.into()]),
        Operation::new(
            "Tm",
            vec![
                1.into(),
                0.into(),
                0.into(),
                1.into(),
                50.into(),
                700.into(),
            ],
        ),
        Operation::new("Tj", vec![Object::string_literal("First ")]),
        Operation::new("Tj", vec![Object::string_literal("second")]),
        Operation::new("ET", vec![]),
    ];
    let stream = d.add_object(Stream::new(
        dictionary! {},
        Content { operations }.encode().unwrap(),
    ));
    d.get_dictionary_mut(page).unwrap().set("Contents", stream);
    let source = content::serialize(&mut d).unwrap();
    let edit = block(vec![(0, "First ".into())]);
    assert!(
        replace(&source, 1, &edit)
            .unwrap_err()
            .to_string()
            .contains("complete line")
    );
    let mut edit = block(vec![(0, "First ".into()), (1, "second".into())]);
    assert!(replace(&source, 1, &edit).is_ok());
    edit.text.clear();
    let deleted = replace(&source, 1, &edit).unwrap();
    assert!(
        document::text_runs(&deleted, 1)
            .unwrap()
            .iter()
            .all(|r| r.text.is_empty())
    );
}

#[test]
fn editing_a_rotated_layer_checks_identity_and_preserves_rotation_until_reset() {
    use mypdf_milestone0::text_layer;
    let original = text_layer::add(
        &convert::blank(595., 842.).unwrap(),
        1,
        "original",
        [80., 120., 200., 60.],
        14.,
        [0.; 3],
        &Default::default(),
        &[],
    )
    .unwrap();
    let marks = |bytes: &[u8]| ann::load(&Document::load_mem(bytes).unwrap());
    let id = marks(&original)[0].id.clone();
    let mut edit = block(vec![]);
    edit.selection.annotations = vec![(id.clone(), "original".into())];
    edit.text = "Revised".into();
    edit.rect = [80., 120., 200., 60.];
    let rotated = replace_rotated(&original, 1, &edit, 15.).unwrap();
    assert!(replace(&rotated, 1, &edit).is_err());
    assert!(replace_rotated(&rotated, 1, &edit, -15.).is_err());
    edit.selection.annotations[0].1 = edit.text.clone();
    edit.text = "Updated".into();
    let revised = replace(&rotated, 1, &edit).unwrap();
    let after = marks(&revised);
    let mut session = ann::Session::new(rotated.clone().into(), marks(&rotated), true);
    session
        .commit_prepared_document(prepare_change(&rotated, 1, &edit, None).unwrap(), true)
        .unwrap();
    assert_eq!(session.annotations, after);
    assert_eq!(marks(&session.source), after);
    assert!(prepare_change(&session.source, 1, &edit, None).is_err());
    session.undo();
    assert_eq!(&*session.source, &rotated);
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].id, id);
    assert_eq!(after[0].rotation, 15.);
    assert_eq!(after[0].kind.text(), Some("Updated"));
    edit.selection.annotations[0].1 = edit.text.clone();
    assert_eq!(
        marks(&replace_rotated(&revised, 1, &edit, 0.).unwrap())[0].rotation,
        0.
    );
    edit.text.clear();
    assert!(marks(&replace_rotated(&revised, 1, &edit, 15.).unwrap()).is_empty());
}

#[test]
fn prepared_native_background_rechecks_selection_and_replacement() {
    let source = content::add_text(
        &convert::blank(595., 842.).unwrap(),
        1,
        "Original",
        [45., 70., 410., 70.],
        16.,
        [0.; 3],
    )
    .unwrap();
    let mut edit = block(vec![(0, "Original".to_owned())]);
    let clean = NativeBackground::prepare(&source, 1, edit.selection.clone()).unwrap();
    edit.rect[1] += 50.;
    edit.size = 14.;
    edit.text = "After resizing".into();
    let output = clean.replace(1, &edit, None).unwrap();
    let reference = replace(&source, 1, &edit).unwrap();
    let ink = |pdf: &[u8]| {
        text_geometry::runs(pdf, 1)
            .unwrap()
            .into_iter()
            .map(|r| (r.text, r.rect, r.size, r.color))
            .collect::<Vec<_>>()
    };
    assert_eq!(ink(&output), ink(&reference));
    assert!(
        ink(&output)
            .iter()
            .any(|r| r.0 == "After resizing" && r.2 == 14.)
    );
    assert!(clean.replace(2, &edit, None).is_err());
    assert!(clean.replace(1, &edit, Some(f32::NAN)).is_err());
    edit.text.push(char::REPLACEMENT_CHARACTER);
    assert!(clean.replace(1, &edit, None).is_err());
    edit.text.clear();
    assert_eq!(clean.replace(1, &edit, None).unwrap(), clean.bytes());
    edit.selection.runs[0].1 = "Stale".into();
    assert!(clean.replace(1, &edit, None).is_err());
    edit.selection.annotations.push(("id".into(), "box".into()));
    assert!(NativeBackground::prepare(&source, 1, edit.selection).is_err());
}
