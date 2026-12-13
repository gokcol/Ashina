use super::fixture::*;
use mypdf_milestone0::{
    annotations, document,
    navigation_edit::{self as nav, Bookmark, LabelRule, NumberStyle},
    pages::{self, Operation},
};
use proptest::prelude::*;

fn numbered(n: usize) -> Vec<u8> {
    let single = |i| {
        write(make_pdf(
            format!("BT /F 12 Tf 40 400 Td (Page{i}) Tj ET").as_bytes(),
        ))
    };
    let mut bytes = single(0);
    for i in 1..n {
        bytes = pages::apply(
            &bytes,
            &Operation::InsertPdf {
                at: i,
                bytes: single(i),
            },
        )
        .unwrap();
    }
    let bytes = nav::set_labels(
        &bytes,
        &[LabelRule {
            page: 0,
            prefix: "A-".into(),
            style: NumberStyle::Decimal,
            start: 1,
        }],
    )
    .unwrap();
    nav::set_bookmarks(
        &bytes,
        &[Bookmark {
            source: None,
            level: 0,
            title: "First".into(),
            page: Some(0),
        }],
    )
    .unwrap()
}
fn check(bytes: &[u8], order: &[usize]) {
    let labels = nav::labels(bytes, order.len()).unwrap();
    assert_eq!(
        annotations::page_geometry(bytes).unwrap().len(),
        order.len()
    );
    for (i, page) in order.iter().enumerate() {
        assert_eq!(labels[i], format!("A-{}", page + 1));
        assert_eq!(
            document::text_runs(bytes, i as u32 + 1).unwrap()[0].text,
            format!("Page{page}")
        );
    }
}
proptest! {
    #![proptest_config(super::config::cases(16))]
    #[test]
    fn page_identity_survives_reorder_crop_rotation_extraction_and_deletion(
        keys in prop::collection::vec(any::<u16>(),2..7),
        idx in 0..7usize
    ) {
        let n = keys.len();
        let mut order: Vec<_> = (0..n).collect();
        order.sort_by_key(|i| keys[*i]);
        let mut bytes = pages::apply(&numbered(n), &Operation::Reorder(order.clone())).unwrap();
        let selected = idx % n;
        for op in [
            Operation::Crop {
                pages: vec![selected],
                margins: [2., 3., 4., 5.],
            },
            Operation::Rotate {
                pages: vec![selected],
                clockwise: true,
            },
            Operation::ResetCrop(vec![selected]),
            Operation::Resize {
                pages: vec![selected],
                width: 360.,
                height: 450.,
            },
        ] {
            bytes = pages::apply(&bytes, &op).unwrap();
            check(&bytes, &order);
        }
        prop_assert_eq!(
            nav::bookmarks(&bytes).unwrap()[0].page,
            order.iter().position(|i| *i == 0)
        );
        check(
            &pages::extract(&bytes, &[selected]).unwrap(),
            &[order.remove(selected)],
        );
        check(
            &pages::apply(&bytes, &Operation::Delete(vec![selected])).unwrap(),
            &order,
        );
    }
    #[test]
    fn split_reopens_each_chunk_and_never_replaces_an_existing_file(
        n in 1usize..8,
        every in 1usize..6
    ) {
        let dir = tempfile::tempdir().unwrap();
        let existing = dir.path().join("Part-001.pdf");
        std::fs::write(&existing, "user file").unwrap();
        let bytes = numbered(n);
        let (folder, count) = pages::split_into(&bytes, every, dir.path(), "Part").unwrap();
        prop_assert_eq!(count, n.div_ceil(every));
        prop_assert_eq!(std::fs::read_dir(&folder).unwrap().count(), count);
        for i in 0..count {
            let chunk = std::fs::read(folder.join(format!("Part-{:03}.pdf", i + 1))).unwrap();
            check(
                &chunk,
                &(i * every..((i + 1) * every).min(n)).collect::<Vec<_>>(),
            );
        }
        prop_assert!(pages::split_into(&bytes, 0, dir.path(), "Part").is_err());
        prop_assert!(pages::split_into(&bytes, 1, dir.path(), "../escaped").is_err());
        prop_assert_eq!(std::fs::read_to_string(existing).unwrap(), "user file");
        prop_assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
    }
}

proptest! {
    #![proptest_config(super::config::cases(12))]
    #[test]
    fn combining_labeled_documents_preserves_both_sequences(
        n in 1..5usize, m in 1..5usize, position in 0..5usize, style in 0..6usize
    ) {
        let base = numbered(n);
        let added = nav::set_labels(&numbered(m), &[LabelRule {
            page: 0,
            style: NumberStyle::ALL[style].0,
            prefix: "B-".into(),
            start: 7,
        }]).unwrap();
        let at = position % (n + 1);
        let mut expected = nav::labels(&base, n).unwrap();
        expected.splice(at..at, nav::labels(&added, m).unwrap());
        let merged = pages::apply(&base, &Operation::InsertPdf { at, bytes: added }).unwrap();
        prop_assert_eq!(nav::labels(&merged, n+m).unwrap(), expected);
        prop_assert_eq!(nav::bookmarks(&merged).unwrap()[0].page, Some(if at == 0 { m } else { 0 }));
    }
}
