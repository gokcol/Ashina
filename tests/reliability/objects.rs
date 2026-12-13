use super::fixture::*;
use mypdf_milestone0::{content, properties, signature_edit, viewer};
use proptest::prelude::*;

fn truncated() -> Vec<u8> {
    let mut out = write(make_pdf(OPS));
    out.truncate(out.windows(5).position(|w| w == b"xref\n").unwrap());
    out
}
#[test]
fn repair_unique_catalog_with_missing_trailer_only_for_complete_documents() {
    let data = truncated();
    let mut doc = content::editable(&data).unwrap();
    let fresh = content::serialize(&mut doc).unwrap();
    assert_eq!(text(&fresh).unwrap().trim(), "Synthetic");
    assert!(
        lopdf::Document::load_mem_with_options(
            &fresh,
            lopdf::LoadOptions {
                strict: true,
                ..Default::default()
            }
        )
        .is_ok()
    );
    for suffix in [
        "77 0 obj\n<</Type/Catalog/Pages 1 0 R>>\nendobj\n",
        "trailer << /Encrypt 7 0 R >>",
        "7 0 obj\n<</Type/Sig>>\nendobj\n",
        "7 0 obj\n<</Type/Page>>",
        "1 0 obj\nnull\nendobj\n",
    ] {
        let damaged = [data.as_slice(), suffix.as_bytes()].concat();
        assert!(content::editable(&damaged).is_err(), "{suffix}");
    }
}
proptest! {
    #![proptest_config(super::config::cases(32))]
    #[test]
    fn bad_offsets_and_trailing_garbage_rewrite_without_changing_text(
        offset in 0..10000usize,
        suffix in "[a-z]{0,100}"
    ) {
        let mut bytes = write(make_pdf(OPS));
        let pos = bytes
            .windows(10)
            .rposition(|w| w == b"startxref\n")
            .unwrap()
            + 10;
        bytes.truncate(pos);
        bytes.extend(format!("{offset}\n%%EOF\n{suffix}").as_bytes());
        let mut repaired = content::editable(&bytes).unwrap();
        let out = content::serialize(&mut repaired).unwrap();
        prop_assert_eq!(text(&out).unwrap(), "Synthetic");
    }
    #[test]
    fn incremental_and_full_metadata_writes_agree(title in "[A-Za-zÇÖİüğÄß0-9]{1,32}") {
        let bytes = write(make_pdf(OPS));
        let mut meta = properties::Metadata::default();
        meta.fields[0] = title;
        let full = properties::update(&bytes, &meta).unwrap();
        let appended = signature_edit::incremental_update(&bytes, &full).unwrap();
        prop_assert!(appended.starts_with(&bytes));
        prop_assert_eq!(properties::read(&appended).unwrap().metadata, meta);
        prop_assert_eq!(text(&appended), text(&full));
    }
    #[test]
    fn reading_order_and_ranges(
        keys in prop::collection::vec(any::<u32>(),2..11),
        two in any::<bool>()
    ) {
        let mut order: Vec<_> = (0..keys.len()).collect();
        order.sort_by_key(|i| keys[*i]);
        let mut cmd = String::from("BT /F 14 Tf ");
        for i in order {
            let y = 440 - 30 * i;
            cmd += &format!("1 0 0 1 40 {y} Tm (Left{i}) Tj ");
            if two {
                cmd += &format!("1 0 0 1 290 {y} Tm (Right{i}) Tj ");
            }
        }
        cmd += "ET";
        let pdf = hayro::hayro_syntax::Pdf::new(write(make_pdf(cmd.as_bytes()))).unwrap();
        let page = viewer::extract_page(
            &pdf.pages()[0],
            &hayro::hayro_interpret::InterpreterCache::new(),
        );
        let mut expected: Vec<_> = (0..keys.len()).map(|i| format!("Left{i}")).collect();
        if two {
            expected.extend((0..keys.len()).map(|i| format!("Right{i}")));
        }
        prop_assert_eq!(&page.text, &expected.join("\n"));
        for (line, want) in page.lines.iter().zip(expected) {
            prop_assert_eq!(&page.text[line.range.clone()], want);
        }
        for g in &page.glyphs {
            prop_assert!(page.text.get(g.range.clone()).is_some());
            prop_assert!(page.spans.iter().any(|s| s.range.contains(&g.range.start)));
        }
        let hits = page.find("Left0", 0);
        prop_assert_eq!(hits.len(), 1);
        prop_assert!(hits[0].rects[0][0] < 100.);
    }
}

#[test]
fn recovered_pdf_is_identified_and_can_be_saved_as_a_clean_copy() {
    let bytes = truncated();
    let worker = viewer::Worker::from_bytes(bytes.into(), || {});
    let event = worker
        .events
        .recv_timeout(std::time::Duration::from_secs(10))
        .unwrap();
    let viewer::Event::Loaded {
        recovered, bytes, ..
    } = event
    else {
        panic!("recovery did not return a document")
    };
    assert!(recovered);
    let clean = content::editable(&bytes).unwrap();
    assert_ne!(clean.xref_start, 0);
    assert_eq!(text(&bytes).unwrap(), "Synthetic");
    let mut doc = make_pdf(OPS);
    doc.get_dictionary_mut(doc.get_pages()[&1])
        .unwrap()
        .set("Contents", (99, 0));
    let mut broken = write(doc);
    broken.truncate(broken.windows(5).position(|w| w == b"xref\n").unwrap());
    assert!(content::editable(&broken).is_err());
}
