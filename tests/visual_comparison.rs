use mypdf_milestone0::{
    annotations,
    compare::{
        Kind,
        visual::{self, Document},
    },
    convert,
};
fn scans(colors: &[u8]) -> Document {
    let images = colors
        .iter()
        .map(|&v| {
            let mut image = image::RgbImage::from_pixel(240, 320, image::Rgb([255; 3]));
            for y in 65..81 {
                for x in 120..170 {
                    image.put_pixel(x, y, image::Rgb([v; 3]));
                }
            }
            let mut bytes = std::io::Cursor::new(Vec::new());
            image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
            bytes.into_inner()
        })
        .collect::<Vec<_>>();
    Document::new(&convert::images_to_pdf(&images, 72.).unwrap()).unwrap()
}

#[test]
fn scans_without_text_highlight_the_changed_region_and_handle_reversal() {
    let (before, after) = (scans(&[255]), scans(&[0]));
    for (a, b, kind) in [
        (&before, &after, Kind::Added),
        (&after, &before, Kind::Removed),
    ] {
        let result = visual::compare(a, b, |_, _| true).unwrap();
        assert_eq!(result.len(), 1);
        let c = &result[0];
        assert!(c.is_visual());
        assert_eq!(c.kind, kind);
        assert_eq!(c.old_at, c.new_at);
        let (page, [x, y, r, b]) = c.new_at.unwrap();
        assert_eq!(page, 0);
        assert!(x > 0. && y > 0. && r - x < 180. && b - y < 100. && r > x && b > y);
    }
    assert!(
        visual::compare(&before, &before, |_, _| true)
            .unwrap()
            .is_empty()
    );
    assert!(visual::compare(&before, &after, |_, _| false).is_err());
}

#[test]
fn inserted_page_does_not_cascade_down_the_document() {
    let a = scans(&[40, 90]);
    let b = scans(&[40, 150, 90]);
    let changes = visual::compare(&a, &b, |_, _| true).unwrap();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].old_at, None);
    assert_eq!(changes[0].page(), 1);
    let removed = visual::compare(&b, &a, |_, _| true).unwrap();
    assert_eq!(removed.len(), 1);
    assert_eq!(removed[0].new_at, None);
    assert_eq!(removed[0].kind, Kind::Removed);
}

#[test]
fn dimensions_and_visible_annotation_appearances_are_compared() {
    let blank = convert::blank(400., 600.).unwrap();
    let a = Document::new(&blank).unwrap();
    let b = Document::new(&convert::blank(410., 600.).unwrap()).unwrap();
    let diff = visual::compare(&a, &b, |_, _| true).unwrap();
    assert_eq!(diff[0].kind, Kind::Changed);
    assert_ne!(diff[0].old_at, diff[0].new_at);
    let shape = annotations::Annotation::new(
        0,
        [15., 40., 100., 120.],
        annotations::Kind::Rectangle,
        annotations::Style::default(),
    );
    let with_box = Document::new(&annotations::export(&blank, &[shape]).unwrap()).unwrap();
    let diff = visual::compare(&a, &with_box, |_, _| true).unwrap();
    assert!(!diff.is_empty());
    let (_, r) = diff[0].new_at.unwrap();
    assert!((r[0] - 15.).abs() < 4. && (r[1] - 40.).abs() < 4., "{r:?}");
}
