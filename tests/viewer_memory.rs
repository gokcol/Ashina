//! The display worker writes directly into its final RGBA allocation. The
//! export renderer independently calls Hayro's allocating reference path.
#[path = "support/load_pdf.rs"]
mod load_pdf;
use mypdf_milestone0::viewer::{Event, PageRenderer, RasterKey, Worker};
use std::{sync::Arc, time::Duration};

#[test]
fn sleep_discards_decoded_content_and_rebuilds_only_the_requested_page() {
    let mut doc = lopdf::Document::load_mem(&load_pdf::report(8, 64)).unwrap();
    for page in doc.get_pages().into_values() {
        let stream_id = doc.get_page_contents(page)[0];
        let stream = doc
            .get_object_mut(stream_id)
            .unwrap()
            .as_stream_mut()
            .unwrap();
        let mut content = vec![b' '; 128 * 1024];
        content.extend_from_slice(&stream.content);
        stream.set_content(content);
        stream.compress().unwrap();
    }
    let mut buffer = Vec::new();
    doc.save_to(&mut buffer).unwrap();
    let mut pdf = hayro::hayro_syntax::Pdf::new(buffer).unwrap();
    assert_eq!(pdf.release_page_streams(), 0);
    let cache = hayro::hayro_interpret::InterpreterCache::new();
    for page in pdf.pages().iter() {
        let text = mypdf_milestone0::viewer::extract_page(page, &cache);
        assert!(!text.text.is_empty());
    }
    drop(cache);
    let expected = pdf.pages()[3].page_stream().unwrap().to_vec();
    let total = pdf.release_page_streams();
    assert!(total >= 1024 * 1024);
    assert_eq!(pdf.release_page_streams(), 0);
    assert_eq!(pdf.pages()[3].page_stream().unwrap(), expected);
    let one = pdf.release_page_streams();
    assert!((expected.len()..total).contains(&one));
}

#[test]
fn sleeping_and_waking_preserve_every_display_pixel() {
    let mut doc = lopdf::Document::load_mem(&load_pdf::report(2, 256)).unwrap();
    let second = doc.get_pages()[&2];
    let page = doc.get_object_mut(second).unwrap().as_dict_mut().unwrap();
    page.set("Rotate", 90);
    page.set("CropBox", vec![9.into(), 17.into(), 387.into(), 482.into()]);
    let mut buffer = Vec::new();
    doc.save_to(&mut buffer).unwrap();
    let bytes: Arc<[u8]> = buffer.into();
    let reference = PageRenderer::new(&bytes).unwrap();
    let worker = Worker::from_bytes(bytes.clone(), || {});
    let next = || worker.events.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(matches!(next(), Event::Loaded { .. }));
    let mut indexed = 0;
    loop {
        match next() {
            Event::Indexed { text, .. } => {
                assert!(!text.text.is_empty());
                indexed += 1;
            }
            Event::IndexedBatch { pages, .. } => indexed += pages.len(),
            Event::IndexFinished { limited: false } => break,
            _ => panic!("indexing failed"),
        }
    }
    assert_eq!(indexed, 2);
    for page in 0..2 {
        for scale in [27, 100, 137, 202] {
            let key = RasterKey {
                page,
                scale,
                thumbnail: scale == 27,
            };
            let (size, pixels) = reference.render(page, key.factor()).unwrap();
            // First sight, admission, cache hit, then a cold render after sleep.
            for pass in 0..4 {
                assert!(worker.request(key));
                let Event::Raster {
                    key: received,
                    image,
                } = next()
                else {
                    panic!("waking a tab must not reload or reindex it");
                };
                assert_eq!(received, key);
                assert_eq!(image.size, size);
                assert!(
                    image.as_raw() == pixels.as_slice(),
                    "page {page} at {scale}%"
                );
                if pass == 2 {
                    worker.release_render_cache();
                }
            }
        }
    }
}

#[test]
fn export_window_rollover_preserves_text_and_scan_pixels() {
    let bytes = load_pdf::report(35, 192);
    let source = PageRenderer::new(&bytes).unwrap();
    let mut batch = source.batch();
    for page in 0..35 {
        let scale = [0.47, 0.73, 1.0][page % 3];
        let expected = PageRenderer::new(&bytes)
            .unwrap()
            .render(page, scale)
            .unwrap();
        assert!(
            batch.render(page, scale).unwrap() == expected,
            "page {page}"
        );
    }
}

#[test]
fn png_and_jpeg_batches_match_single_page_exports_byte_for_byte() {
    use mypdf_milestone0::convert::{Format, export_images};
    let bytes = load_pdf::report(18, 384);
    let pages: Vec<_> = (0..18).collect();
    for format in [Format::Png, Format::Jpeg] {
        let dir = tempfile::tempdir().unwrap();
        let all = dir.path().join("batch");
        export_images(&bytes, &pages, format, 72., &all).unwrap();
        for page in [0, 2, 15, 16, 17] {
            let single = dir.path().join(page.to_string());
            export_images(&bytes, &[page], format, 72., &single).unwrap();
            let name = format!("page-{}.{}", page + 1, format.extension());
            let expected = std::fs::read(single.join(&name)).unwrap();
            let actual = std::fs::read(all.join(&name)).unwrap();
            assert!(expected == actual, "{name}");
        }
    }
}
