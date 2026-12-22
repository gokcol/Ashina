//! The display worker writes directly into its final RGBA allocation. The
//! export renderer independently calls Hayro's allocating reference path.
#[path = "support/load_pdf.rs"]
mod load_pdf;
use mypdf_milestone0::viewer::{Event, PageRenderer, RasterKey, Worker};
use std::{sync::Arc, time::Duration};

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
            for _ in 0..2 {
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
                worker.release_render_cache();
            }
        }
    }
}
