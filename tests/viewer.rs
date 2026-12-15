use mypdf_milestone0::{
    document, identity, signing,
    viewer::{self, Event, PageSize, Worker},
};
use std::time::{Duration, Instant};

fn fixture() -> Vec<u8> {
    document::fixture(&document::default_font().unwrap()).unwrap()
}

#[test]
fn unicode_search_has_geometry_on_cropped_rotated_pages() {
    let pdf = hayro::hayro_syntax::Pdf::new(fixture()).unwrap();
    let cache = hayro::hayro_interpret::InterpreterCache::new();
    let mut bounds = vec![];
    for (i, page) in pdf.pages().iter().enumerate() {
        let text = viewer::extract_page(page, &cache);
        assert!(text.text.contains(document::ORIGINAL), "{}", text.text);
        let hits = text.find("SÖZLEŞME", i);
        assert_eq!(hits.len(), 1, "{}", text.text);
        assert_eq!(&text.text[hits[0].range.clone()], "sözleşme");
        assert!(!hits[0].rects.is_empty());
        let (w, h) = page.render_dimensions();
        for r in &hits[0].rects {
            assert!(r[0] >= 0.0 && r[1] >= 0.0 && r[2] <= w && r[3] <= h);
        }
        let r = hits[0].rects.iter().fold(
            [
                f32::INFINITY,
                f32::INFINITY,
                f32::NEG_INFINITY,
                f32::NEG_INFINITY,
            ],
            |a, b| {
                [
                    a[0].min(b[0]),
                    a[1].min(b[1]),
                    a[2].max(b[2]),
                    a[3].max(b[3]),
                ]
            },
        );
        bounds.push(r);
    }
    let portrait = bounds[0];
    let rotated = bounds[1];
    assert!(((portrait[2] - portrait[0]) - (rotated[3] - rotated[1])).abs() < 0.1);
    assert!(((portrait[3] - portrait[1]) - (rotated[2] - rotated[0])).abs() < 0.1);
}

#[test]
fn search_maps_lowercase_expansions_to_original_utf8() {
    let text = viewer::PageText {
        text: "İstanbul Straße Σίσυφος".into(),
        glyphs: vec![],
        ..Default::default()
    };
    let hits = text.find("İSTANBUL", 0);
    assert_eq!(hits.len(), 1);
    assert_eq!(&text.text[hits[0].range.clone()], "İstanbul");
    assert!(text.find("", 0).is_empty());
    assert!(text.find("missing", 0).is_empty());
}

#[test]
fn phrase_search_crosses_pdf_line_breaks_and_normalizes_spaces() {
    let text = viewer::PageText {
        text: "first\n\tsecond   third".into(),
        ..Default::default()
    };
    let hits = text.find(" FIRST second  ", 0);
    assert_eq!(hits.len(), 1);
    assert_eq!(&text.text[hits[0].range.clone()], "first\n\tsecond");
}

#[test]
fn background_search_returns_page_matches_and_identifies_stale_results() {
    let search = viewer::SearchWorker::new(|| {});
    let pages = vec![
        Some(std::sync::Arc::new(viewer::PageText {
            text: "Alpha beta".into(),
            ..Default::default()
        })),
        None,
        Some(std::sync::Arc::new(viewer::PageText {
            text: "Beta gamma".into(),
            ..Default::default()
        })),
    ];
    assert!(search.request(pages.clone(), "alpha".into()));
    let old = search.results.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(old.1[0].page, 0);
    search.invalidate();
    assert_ne!(old.0, search.generation());
    assert!(search.request(pages, "BETA".into()));
    let latest = search.results.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(latest.0, search.generation());
    assert_eq!(latest.1.iter().map(|h| h.page).collect::<Vec<_>>(), [0, 2]);
}

#[test]
fn worker_loads_indexes_and_renders_without_a_window() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("sample.pdf");
    let original = fixture();
    std::fs::write(&path, &original).unwrap();
    let worker = Worker::open(path, || {});
    let deadline = Instant::now() + Duration::from_secs(20);
    let (mut indexed, mut raster) = (0, false);
    while indexed < 2 || !raster {
        assert!(Instant::now() < deadline);
        match worker.events.recv_timeout(Duration::from_secs(5)).unwrap() {
            Event::Loaded {
                bytes,
                pages,
                signed,
                ..
            } => {
                assert_eq!(&*bytes, original);
                assert_eq!(
                    worker.disk_fingerprint(),
                    Some(mypdf_milestone0::file_save::fingerprint(&original))
                );
                assert!(!signed);
                assert_eq!(pages.len(), 2);
                assert!(worker.request(viewer::raster_key(1, pages[1], 0.25, false)));
            }
            Event::Indexed { text, .. } => {
                assert!(!text.find("invoice", 0).is_empty());
                indexed += 1;
            }
            Event::IndexedBatch { .. } => panic!("first page should arrive independently"),
            Event::Raster { image, key } => {
                assert_eq!(key.page, 1);
                assert_eq!(image.pixels.len(), image.size[0] * image.size[1]);
                assert!(image.pixels.iter().all(|p| p.a() == 255));
                raster = true;
            }
            Event::Failed(e) | Event::RasterFailed { error: e, .. } => panic!("{e}"),
            Event::PasswordNeeded(_) => panic!("an unprotected PDF asked for a password"),
            Event::IndexFinished { limited } => assert!(!limited),
        }
    }
}

#[test]
fn invalid_pdf_is_reported_as_a_recoverable_error() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("invalid.pdf");
    std::fs::write(&path, b"not a PDF").unwrap();
    let worker = Worker::open(path, || {});
    assert!(matches!(
        worker.events.recv_timeout(Duration::from_secs(5)).unwrap(),
        Event::Failed(_)
    ));
}

#[tokio::test]
async fn save_copy_is_exact_and_preserves_signed_revisions() {
    let temp = tempfile::tempdir().unwrap();
    let created = identity::create("Viewer synthetic test", "test-passphrase", true).unwrap();
    let signer = identity::FileSigner::load(&created.pkcs12, "test-passphrase", None).unwrap();
    let signed = signing::sign(&fixture(), &signer, "ViewerSignature", false)
        .await
        .unwrap();
    let destination = temp.path().join("copy.pdf");
    viewer::save_copy(&destination, &signed).unwrap();
    assert_eq!(std::fs::read(&destination).unwrap(), signed);
    let report = signing::verify(&std::fs::read(destination).unwrap(), None).unwrap();
    assert!(report[0].crypto_valid && report[0].digest_matches && report[0].byte_range_valid);
}

#[test]
fn save_never_clobbers_an_existing_or_concurrently_created_destination() {
    let temp = tempfile::tempdir().unwrap();
    let destination = temp.path().join("keep.pdf");
    std::fs::write(&destination, b"existing document").unwrap();
    assert!(viewer::save_copy(&destination, &fixture()).is_err());
    assert_eq!(std::fs::read(&destination).unwrap(), b"existing document");
    let concurrent = temp.path().join("race.pdf");
    let a = concurrent.clone();
    let b = concurrent.clone();
    let first = std::thread::spawn(move || viewer::save_copy(&a, b"first"));
    let second = std::thread::spawn(move || viewer::save_copy(&b, b"second"));
    let one = first.join().unwrap().is_ok();
    let two = second.join().unwrap().is_ok();
    assert_ne!(one, two);
    assert_eq!(
        std::fs::read(concurrent).unwrap(),
        if one {
            b"first".as_slice()
        } else {
            b"second".as_slice()
        }
    );
    assert_eq!(
        std::fs::read_dir(temp.path()).unwrap().count(),
        2,
        "Temporary files should be cleaned up"
    );
}

#[cfg(unix)]
#[test]
fn save_does_not_follow_destination_symlinks() {
    let temp = tempfile::tempdir().unwrap();
    let target = temp.path().join("original.pdf");
    std::fs::write(&target, b"original").unwrap();
    let link = temp.path().join("link.pdf");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    assert!(viewer::save_copy(&link, b"replacement").is_err());
    assert_eq!(std::fs::read(target).unwrap(), b"original");
}

#[test]
fn raster_requests_obey_the_memory_and_dimension_budget() {
    let size = PageSize {
        width: 80_000.0,
        height: 70_000.0,
    };
    let key = viewer::raster_key(0, size, 8.0, false);
    // Quantization rounds up; the worker clamps the exact final allocation again.
    assert!(key.factor() < 0.1);
}

#[path = "support/load_pdf.rs"]
mod load_pdf;

#[test]
fn unviewed_documents_finish_indexing_with_bounded_read_ahead() {
    let worker = Worker::from_bytes(load_pdf::report(37, 64).into(), || {});
    let mut indexed = 0;
    loop {
        match worker.events.recv_timeout(Duration::from_secs(10)).unwrap() {
            Event::Loaded { pages, .. } => assert_eq!(pages.len(), 37),
            Event::Indexed { page, .. } => {
                assert_eq!(page, indexed);
                indexed += 1;
            }
            Event::IndexedBatch { first, pages } => {
                assert_eq!(first, indexed);
                assert_eq!(pages.len(), 2);
                indexed += pages.len();
            }
            Event::IndexFinished { limited } => {
                assert!(!limited);
                assert_eq!(indexed, 37);
                break;
            }
            _ => panic!("unexpected event on a background document"),
        }
    }
}

#[test]
fn scan_index_delivers_each_page_in_order_and_services_thumbnail_requests() {
    let worker = Worker::from_bytes(load_pdf::report(257, 512).into(), || {});
    let mut indexed = 0;
    let mut rendered = false;
    let mut finished = false;
    let deadline = Instant::now() + Duration::from_secs(60);
    let verify = |page: usize, text: viewer::PageText| {
        assert_eq!(text.text.trim(), format!("Synthetic page {}", page + 1));
    };
    while !rendered || !finished {
        match worker
            .events
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap()
        {
            Event::Loaded { pages, .. } => {
                assert_eq!(pages.len(), 257);
                assert!(worker.request(viewer::raster_key(256, pages[256], 0.3, true)));
            }
            Event::Indexed { page, text } => {
                assert_eq!(indexed, page);
                verify(page, text);
                indexed += 1;
            }
            Event::IndexedBatch { first, pages } => {
                assert_eq!(indexed, first);
                // The worker must pass the initial two pages through the
                // bounded queue before it can read ahead in larger batches.
                assert!(first >= 2 && (2..=24).contains(&pages.len()));
                for text in pages {
                    verify(indexed, text);
                    indexed += 1;
                }
            }
            Event::IndexFinished { limited } => {
                assert!(!limited);
                assert_eq!(indexed, 257);
                finished = true;
            }
            Event::Raster { key, image } => {
                assert!(key.thumbnail && key.page == 256 && !image.pixels.is_empty());
                rendered = true;
            }
            _ => panic!("unexpected worker error"),
        }
    }
}

#[test]
fn large_disk_load_publishes_the_matching_baseline_before_the_first_event() {
    use mypdf_milestone0::{convert, file_save};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("large.pdf");
    let mut input = convert::blank(400., 600.).unwrap();
    let offset = input.windows(9).rposition(|s| s == b"startxref").unwrap();
    input.splice(offset..offset, std::iter::repeat_n(b' ', 4 * 1024 * 1024));
    std::fs::write(&path, &input).unwrap();
    let worker = Worker::open(path, || {});
    let Event::Loaded { bytes, .. } = worker.events.recv_timeout(Duration::from_secs(15)).unwrap()
    else {
        panic!("expected a loaded PDF")
    };
    let baseline = worker.disk_fingerprint();
    assert_eq!(baseline, Some(file_save::fingerprint(&input)));
    assert_eq!(&*bytes, &input);
}

#[test]
fn password_prompt_preserves_the_original_disk_version() {
    use mypdf_milestone0::{convert, file_save, security};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("protected.pdf");
    let blank = convert::blank(400., 600.).unwrap();
    let protected = security::protect(&blank, "test-only-pass").unwrap();
    std::fs::write(&path, &protected).unwrap();
    let worker = Worker::open(path.clone(), || {});
    let Event::PasswordNeeded(input) = worker.events.recv_timeout(Duration::from_secs(15)).unwrap()
    else {
        panic!("expected the password prompt")
    };
    assert_eq!(&*input, protected);
    assert_eq!(
        worker.disk_fingerprint(),
        Some(file_save::fingerprint(&protected))
    );
    let external = convert::blank(600., 400.).unwrap();
    std::fs::write(&path, &external).unwrap();
    assert!(file_save::write(&path, &protected, worker.disk_fingerprint()).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), external);
}
