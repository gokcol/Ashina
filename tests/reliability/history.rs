use super::fixture::*;
use mypdf_milestone0::{
    annotations::{self as ann, Annotation, Kind, Session},
    document, file_save,
};
use proptest::prelude::*;
use std::sync::OnceLock;

proptest! {
    #![proptest_config(super::config::cases(24))]
    #[test]
    fn undo_branch_and_disk_versions_follow_the_model(
        ops in prop::collection::vec(0u8..6,4..30)
    ) {
        let input = write(make_pdf(OPS));
        let mut session = Session::new(input.clone().into(), vec![], true);
        let mut history = vec![vec![]];
        let mut cursor = 0usize;
        let mut saved = 0;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("history.pdf");
        let mut baseline = None;
        for (i, cmd) in ops.into_iter().enumerate() {
            match cmd {
                0 | 1 => {
                    let mut next = history[cursor].clone();
                    let x = 5. + i as f32 * 10.;
                    next.push(Annotation::new(
                        0,
                        [x, 40., x + 15., 65.],
                        if cmd == 0 {
                            Kind::Rectangle
                        } else {
                            Kind::Ellipse
                        },
                        Default::default(),
                    ));
                    session.commit(next.clone()).unwrap();
                    history.truncate(cursor + 1);
                    cursor += 1;
                    history.push(next);
                }
                2 => {
                    session.undo();
                    cursor = cursor.saturating_sub(1);
                }
                3 => {
                    session.redo();
                    cursor = (cursor + 1).min(history.len() - 1);
                }
                4 => {
                    let bytes = session.snapshot_bytes().unwrap();
                    baseline = Some(file_save::write(&file, &bytes, baseline).unwrap());
                    saved = session.revision();
                    session.mark_saved(saved);
                    let doc = lopdf::Document::load(&file).unwrap();
                    prop_assert_eq!(ann::load(&doc), history[cursor].clone());
                    prop_assert_eq!(text(&bytes).unwrap(), "Synthetic");
                }
                _ => {
                    let before = session.revision();
                    let invalid = Annotation::new(
                        0,
                        [0., 0., f32::NAN, 12.],
                        Kind::Ellipse,
                        Default::default(),
                    );
                    prop_assert!(session.commit(vec![invalid]).is_err());
                    prop_assert_eq!(session.revision(), before);
                }
            }
            prop_assert_eq!(&session.annotations, &history[cursor]);
            prop_assert_eq!(session.can_undo(), cursor > 0);
            prop_assert_eq!(session.can_redo(), cursor + 1 < history.len());
            prop_assert_eq!(session.dirty(), saved != session.revision());
        }
        std::fs::write(&file, b"external change").unwrap();
        prop_assert!(file_save::write(&file, &input, baseline).is_err());
        prop_assert_eq!(std::fs::read(file).unwrap(), b"external change");
    }
    #[test]
    fn replacing_shared_stream_changes_only_one_page(replacement in "[a-zA-Z]{1,10}") {
        static FIXTURE: OnceLock<Vec<u8>> = OnceLock::new();
        let bytes =
            FIXTURE.get_or_init(|| document::fixture(&document::default_font().unwrap()).unwrap());
        let edited = document::replace_run(bytes, 1, document::ORIGINAL, &replacement).unwrap();
        let pdf = lopdf::Document::load_mem(&edited).unwrap();
        prop_assert!(pdf.extract_text(&[1]).unwrap().contains(&replacement));
        prop_assert!(pdf.extract_text(&[2]).unwrap().contains(document::ORIGINAL));
    }
}
