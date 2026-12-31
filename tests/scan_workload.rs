//! Image-only PDFs with distinct full-page streams, separate from the
//! shared-image desktop benchmark. No real customer or scanner data.
use flate2::{Compression, write::ZlibEncoder};
use hayro::{ImageCache, PixmapSettings, RenderCache, RenderSettings, hayro_syntax::Pdf};
use lopdf::{Document, Object, Stream, dictionary};
use mypdf_milestone0::viewer::{self, Event, Worker};
use std::{
    io::Write,
    sync::Arc,
    time::{Duration, Instant},
};

// Ten broad bands encode the page index. Sampling the rendered pixels catches
// stale pages, accidental reuse of a different scan and inverted bit polarity.
fn scans(count: usize, width: usize, color: bool) -> Vec<u8> {
    assert!(count <= 1024 && width.is_multiple_of(80));
    let mut doc = Document::with_version("1.7");
    let pages = doc.new_object_id();
    let content = doc.add_object(Stream::new(
        dictionary! {},
        b"q 600 0 0 800 0 0 cm /Scan Do Q".to_vec(),
    ));
    let mut kids = Vec::new();
    let height = width * 4 / 3;
    let stride = width / 8;
    let mut data = vec![255u8; stride * height];
    for n in 0..count {
        let stream = if color {
            // A full-page DCT scan with a smooth gradient, paper texture and
            // a unique red/blue page code. Never depend on customer files.
            let mut rgb = vec![0; width * height * 3];
            for (y, row) in rgb.chunks_exact_mut(3 * width).enumerate() {
                for (x, pixel) in row.chunks_exact_mut(3).enumerate() {
                    let grain = ((x * 17 + y * 7 + n) % 13) as u8;
                    let sample = if (height / 4..height * 3 / 4).contains(&y) {
                        if n & (1 << (10 * x / width)) != 0 {
                            [220, 40 + grain, 30]
                        } else {
                            [30, 40 + grain, 220]
                        }
                    } else {
                        [
                            (210 * x / width) as u8 + grain,
                            (210 * y / height) as u8,
                            196,
                        ]
                    };
                    pixel.copy_from_slice(&sample);
                }
            }
            let mut jpeg = Vec::new();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 85)
                .encode(
                    &rgb,
                    width as u32,
                    height as u32,
                    image::ExtendedColorType::Rgb8,
                )
                .unwrap();
            Stream::new(
                dictionary! {
                    "Type"=>"XObject", "Subtype"=>"Image", "ColorSpace"=>"DeviceRGB",
                    "Width"=>width as i64,"Height"=>height as i64,"BitsPerComponent"=>8,
                    "Filter"=>"DCTDecode"
                },
                jpeg,
            )
        } else {
            for row in data
                .chunks_exact_mut(stride)
                .skip(height / 4)
                .take(height / 2)
            {
                for (bit, band) in row.chunks_exact_mut(stride / 10).enumerate() {
                    band.fill(if n & (1 << bit) == 0 { 255 } else { 0 });
                }
            }
            // A black header line makes even the all-zero first page nonblank.
            data[stride * height / 8..stride * height / 6].fill(0);
            let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
            encoder.write_all(&data).unwrap();
            Stream::new(
                dictionary! {
                    "Type" => "XObject", "Subtype" => "Image", "ColorSpace" => "DeviceGray",
                    "BitsPerComponent" => 1, "Width" => width as i64, "Height" => height as i64,
                    "Filter" => "FlateDecode"
                },
                encoder.finish().unwrap(),
            )
        };
        let image = doc.add_object(stream);
        kids.push(Object::Reference(doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "Contents" => content,
            "MediaBox" => vec![0.into(), 0.into(), 600.into(), 800.into()],
            "Resources" => dictionary! {"XObject" => dictionary! {"Scan" => image}}
        })));
    }
    doc.objects.insert(
        pages,
        dictionary! {"Type" => "Pages", "Count" => count as i64, "Kids" => kids}.into(),
    );
    let root = doc.add_object(dictionary! {"Type" => "Catalog", "Pages" => pages});
    doc.trailer.set("Root", root);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).unwrap();
    bytes
}

fn exercise(count: usize, width: usize, visits: usize, color: bool) {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("unique-scans.pdf");
    let input = scans(count, width, color);
    let expected = mypdf_milestone0::file_save::fingerprint(&input);
    std::fs::write(&path, input).unwrap();
    let start = Instant::now();
    let worker = Worker::open(path, || {});
    let deadline = start + Duration::from_secs(120);
    let mut indexed = 0;
    let mut rendered = 0;
    let mut finished = false;
    let mut source = None;
    let request = |n: usize| {
        let page = match n {
            0 => 0,
            1 => count - 1,
            2 => count / 2,
            _ => (n * 73) % count,
        };
        viewer::RasterKey {
            page,
            scale: if n.is_multiple_of(2) { 25 } else { 65 },
            thumbnail: n.is_multiple_of(2),
        }
    };
    while rendered < visits || !finished {
        match worker
            .events
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap()
        {
            Event::Loaded {
                bytes,
                pages,
                editing_warning,
                ..
            } => {
                assert_eq!(worker.disk_fingerprint(), Some(expected));
                assert_eq!(pages.len(), count);
                assert!(editing_warning.is_none(), "{editing_warning:?}");
                println!(
                    "pages={count} input_bytes={} loaded_ms={}",
                    bytes.len(),
                    start.elapsed().as_millis()
                );
                source = Some(Arc::downgrade(&bytes));
                assert!(worker.request(request(0)));
            }
            Event::Raster { key, image } => {
                assert_eq!(key, request(rendered));
                let [w, h] = image.size;
                if !color {
                    assert!(image[(w / 2, h * 14 / 100)].r() < 30);
                }
                for bit in 0..10 {
                    let pixel = image[((2 * bit + 1) * w / 20, h / 2)];
                    let set = key.page & (1 << bit) != 0;
                    if color {
                        let (bright, dark) = if set {
                            (pixel.r(), pixel.b())
                        } else {
                            (pixel.b(), pixel.r())
                        };
                        assert!(
                            bright > 170 && dark < 80 && pixel.g() < 90,
                            "{key:?}, bit {bit}: {pixel:?}"
                        );
                    } else {
                        assert_eq!(pixel.r() < 128, set, "{key:?}, bit {bit}");
                    }
                }
                if rendered == 0 {
                    println!("first_raster_ms={}", start.elapsed().as_millis());
                }
                rendered += 1;
                if rendered < visits {
                    assert!(worker.request(request(rendered)));
                }
            }
            Event::Indexed { page, text } => {
                assert_eq!(page, indexed);
                assert!(text.text.is_empty());
                indexed += 1;
            }
            Event::IndexedBatch { first, pages } => {
                assert_eq!(first, indexed);
                assert!(pages.iter().all(|p| p.text.is_empty()));
                indexed += pages.len();
            }
            Event::IndexFinished { limited } => {
                assert!(!limited);
                assert_eq!(indexed, count);
                finished = true;
            }
            Event::Failed(e) | Event::RasterFailed { error: e, .. } => panic!("{e}"),
            Event::PasswordNeeded(_) => panic!("unexpected password request"),
        }
    }
    drop(worker);
    let source = source.unwrap();
    while source.upgrade().is_some() {
        assert!(Instant::now() < deadline, "worker retained scan data");
        std::thread::sleep(Duration::from_millis(5));
    }
    println!(
        "indexed={indexed} rendered={rendered} closed_ms={}",
        start.elapsed().as_millis()
    );
}

#[test]
fn independent_scans_keep_their_pixels_and_release_the_source() {
    exercise(17, 480, 12, false);
}

#[test]
#[ignore = "full 1,000-page 2400 x 3200 scan workload, use --release --nocapture"]
fn thousand_distinct_scans() {
    exercise(1000, 2400, 40, false);
}

#[test]
fn jpeg_scans_keep_color_and_page_identity_across_zoom_changes() {
    exercise(5, 480, 10, true);
}

fn paint_scan(pdf: &Pdf, images: &ImageCache, scale: f32, interpolate: bool) -> Vec<u8> {
    hayro::render(
        &pdf.pages()[0],
        &RenderCache::with_images(images),
        &mypdf_milestone0::render_fonts::settings(),
        &RenderSettings {
            force_image_interpolation: interpolate,
        },
        &PixmapSettings {
            x_scale: scale,
            y_scale: scale,
            bg_color: hayro::vello_cpu::color::palette::css::WHITE,
        },
    )
    .take_rgba8(hayro::vello_cpu::peniko::ImageAlphaType::AlphaPremultiplied)
}

#[test]
fn zoom_reuses_full_resolution_samples_only_after_a_thumbnail_and_page() {
    for color in [false, true] {
        let pdf = Pdf::new(scans(1, 480, color)).unwrap();
        let cache = ImageCache::default();
        for (i, scale) in [0.17, 0.66, 0.72, 1.17, 0.4, 0.4, 0.4]
            .into_iter()
            .enumerate()
        {
            let interpolate = i == 3;
            let pixels = paint_scan(&pdf, &cache, scale, interpolate);
            let reference = paint_scan(&pdf, &ImageCache::default(), scale, interpolate);
            assert!(pixels == reference, "scale={scale}, color={color}");
            let (bytes, hits) = cache.usage();
            assert_eq!(hits, i.saturating_sub(2));
            if i < 2 {
                assert_eq!(bytes, 0);
            } else {
                let samples = 480 * 640 * if color { 3 } else { 1 };
                assert!(bytes >= samples && bytes <= 8 * 1024 * 1024);
                if i >= 5 {
                    // Repeated exact sizes also keep the prepared pixmap.
                    assert!(bytes > samples);
                }
            }
        }
    }
}

#[test]
fn oversized_rgb_samples_stay_out_of_the_cache_at_every_zoom() {
    // 1120 × 1493 × 3 bytes exceeds the 4 MiB source allowance, even
    // though all of the requested outputs would fit in the cache.
    let pdf = Pdf::new(scans(1, 1120, true)).unwrap();
    let cache = ImageCache::default();
    for scale in [0.18, 0.3, 0.52, 0.68] {
        let pixels = paint_scan(&pdf, &cache, scale, false);
        assert!(pixels == paint_scan(&pdf, &ImageCache::default(), scale, false));
        assert_eq!(cache.usage(), (0, 0));
    }
}

#[test]
#[ignore = "time 12 distinct zooms of an RGB scan, use --release --nocapture"]
fn rgb_zoom_workload() {
    let pdf = Pdf::new(scans(1, 960, true)).unwrap();
    for pass in 0..8 {
        let cache = ImageCache::default();
        let now = Instant::now();
        for i in 0..12 {
            let pixels = paint_scan(&pdf, &cache, 0.32 + i as f32 * 0.1, false);
            assert!(pixels[pixels.len() / 2 + 2] > 170);
        }
        let (bytes, hits) = cache.usage();
        println!(
            "pass={pass} us={} bytes={bytes} hits={hits}",
            now.elapsed().as_micros()
        );
    }
}

#[test]
#[ignore = "large full-color scan workload, use --release --nocapture"]
fn large_rgb_jpeg_scans() {
    exercise(16, 2400, 32, true);
}
