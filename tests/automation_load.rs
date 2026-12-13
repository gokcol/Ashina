#![cfg(not(any(target_os = "ios", target_os = "android")))]
#[path = "support/load_pdf.rs"]
mod load_pdf;

use mypdf_milestone0::{
    automation::{Flow, Step},
    content, properties, security, workflows,
};
use std::time::Instant;

fn run_report(pages: u32, side: u32, repetitions: usize) -> anyhow::Result<()> {
    let recipe = Flow {
        steps: vec![
            Step::PageNumbers,
            Step::Watermark {
                text: "Internal".into(),
                percent: 20,
            },
            Step::SetAuthor {
                text: "Automation QA".into(),
            },
            Step::Rotate {
                pages: format!("1,{pages}"),
                clockwise: true,
            },
        ],
        ..Flow::default()
    };
    let pdf = load_pdf::report(pages, side);
    for _ in 0..repetitions {
        let input = pdf.clone();
        let start = Instant::now();
        let out = recipe.run(input, Default::default())?;
        println!(
            "pages={pages} input={} output={} elapsed_ms={}",
            pdf.len(),
            out.bytes.len(),
            start.elapsed().as_millis()
        );
        assert_eq!(out.changes, 4);
        let doc = content::editable(&out.bytes)?;
        let ids = doc.get_pages();
        // The same scan must stay reachable from each page after the writers
        // have added separate overlay resources. Check the image stream itself.
        let mut shared_scan = None;
        for id in ids.values() {
            let resources = doc
                .dereference(doc.get_dictionary(*id)?.get(b"Resources")?)?
                .1
                .as_dict()?;
            let images = doc.dereference(resources.get(b"XObject")?)?.1.as_dict()?;
            let scan = images.get(b"Scan")?.as_reference()?;
            assert_eq!(*shared_scan.get_or_insert(scan), scan);
        }
        let image = doc.get_object(shared_scan.unwrap())?.as_stream()?;
        assert_eq!(image.content.len(), (side * side) as usize);
        assert_eq!(ids.len(), pages as usize);
        for page in [1, pages] {
            assert_eq!(
                doc.get_dictionary(ids[&page])?.get(b"Rotate")?.as_i64()?,
                90
            );
            assert!(
                doc.extract_text(&[page])?
                    .contains(&format!("Synthetic page {page}"))
            );
        }
        assert!(!doc.get_dictionary(ids[&2])?.has(b"Rotate"));
        assert_eq!(
            properties::read(&out.bytes)?.metadata.fields[1],
            "Automation QA"
        );
    }
    Ok(())
}

#[test]
fn automation_preserves_shared_page_resources() -> anyhow::Result<()> {
    run_report(8, 128, 1)
}

#[test]
#[ignore = "opt-in large PDF stress test, run with --release --nocapture"]
fn large_automation_report() -> anyhow::Result<()> {
    run_report(300, 4096, 5)
}

#[test]
fn cancelled_batches_stop_before_parsing_and_all_writers_reject_protection() -> anyhow::Result<()> {
    use workflows::BatchOptions;
    let protected = security::protect(&load_pdf::report(3, 64), "synthetic-only")?;
    let cancel = mypdf_milestone0::ocr::Cancellation::default();
    cancel.cancel();
    for recipe in [
        BatchOptions {
            numbers: true,
            ..Default::default()
        },
        BatchOptions {
            watermark: "Internal".into(),
            ..Default::default()
        },
        BatchOptions {
            compression: Some(0),
            ..Default::default()
        },
        BatchOptions {
            ocr: true,
            ..Default::default()
        },
    ] {
        let err = workflows::process(b"broken", &recipe, &cancel).unwrap_err();
        assert_eq!(err.to_string(), cancel.check().unwrap_err().to_string());
        assert!(workflows::process(&protected, &recipe, &Default::default()).is_err());
    }
    Ok(())
}
