//! Compare complete RGBA buffers to fresh renders. Keep memory tests in this
//! process serialized so that the process-wide allowance is deterministic.
use hayro::{ImageCache, PixmapSettings, RenderCache, RenderSettings, hayro_syntax::Pdf};
use lopdf::{Document, Object, Stream, dictionary};
use std::sync::Mutex;

static SERIAL: Mutex<()> = Mutex::new(());
const MIB: usize = 1024 * 1024;

fn images(side: usize, samples: &[u8], commands: &[&str], alpha: bool) -> Pdf {
    let mut doc = Document::with_version("1.7");
    let pages = doc.new_object_id();
    let mut resources = lopdf::Dictionary::new();
    for (i, &value) in samples.iter().enumerate() {
        let mut dict = dictionary! {
            "Type"=>"XObject", "Subtype"=>"Image", "Width"=>side as i64, "Height"=>side as i64,
            "ColorSpace"=>"DeviceGray", "BitsPerComponent"=>8
        };
        if alpha {
            let mask = (0..side * side).map(|n| (n * 37) as u8).collect();
            let id = doc.add_object(Stream::new(dict.clone(), mask));
            dict.set("SMask", id);
        }
        let stream = Stream::new(dict, vec![value; side * side]).with_compression(false);
        resources.set(format!("Im{i}"), doc.add_object(stream));
    }
    let mut kids = Vec::new();
    for &cmd in commands {
        let content = doc.add_object(Stream::new(dictionary! {}, cmd.as_bytes().to_vec()));
        let page = doc.add_object(dictionary! {
            "Type"=>"Page", "Parent"=>pages,
            "Resources"=>dictionary! {"XObject"=>resources.clone()},
            "MediaBox"=>vec![0.into(),0.into(),64.into(),64.into()],
            "Contents"=>content
        });
        kids.push(Object::Reference(page));
    }
    doc.objects.insert(
        pages,
        Object::Dictionary(dictionary! {
            "Type"=>"Pages", "Count"=>kids.len() as i64, "Kids"=>kids
        }),
    );
    let root = doc.add_object(dictionary! {"Type"=>"Catalog","Pages"=>pages});
    doc.trailer.set("Root", root);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).unwrap();
    Pdf::new(bytes).unwrap()
}

fn paint(pdf: &Pdf, cache: &ImageCache, page: usize, scale: f32, interpolate: bool) -> Vec<u8> {
    let pix = hayro::render(
        pdf.pages().get(page).unwrap(),
        &RenderCache::with_images(cache),
        &mypdf_milestone0::render_fonts::settings(),
        &RenderSettings {
            force_image_interpolation: interpolate,
        },
        &PixmapSettings {
            x_scale: scale,
            y_scale: scale,
            bg_color: hayro::vello_cpu::color::palette::css::WHITE,
        },
    );
    pix.take_rgba8(hayro::vello_cpu::peniko::ImageAlphaType::AlphaPremultiplied)
}

#[test]
fn cached_pixels_follow_clip_translation_rotation_scaling_and_alpha() {
    let _serial = SERIAL.lock().unwrap();
    let pdf = images(
        128,
        &[18],
        &[
            "q 31 0 0 23 1 1 cm /Im0 Do Q",
            "q 12 19 22 30 re W n 31 0 0 23 10.25 21.5 cm /Im0 Do Q",
            "q 0 31 -23 0 45 3 cm /Im0 Do Q",
            "q -31 0 0 23 36 4 cm /Im0 Do Q",
        ],
        true,
    );
    let cache = ImageCache::default();
    let mut expected_hits = 0;
    for (index, scale, interpolate) in [
        (0, 1., false),
        (1, 1., false),
        (2, 1., false),
        (3, 1., false),
        (0, 1.37, false),
        (0, 1.37, true),
    ] {
        let expected = paint(&pdf, &ImageCache::default(), index, scale, interpolate);
        assert!(expected.iter().any(|&b| b < 200));
        for _ in 0..3 {
            assert!(paint(&pdf, &cache, index, scale, interpolate) == expected);
        }
        expected_hits += if index == 1 { 3 } else { 1 };
        assert_eq!(cache.usage().1, expected_hits);
    }
}

#[test]
fn distinct_scans_and_reopened_documents_cannot_alias() {
    let _serial = SERIAL.lock().unwrap();
    let cmds = ["64 0 0 64 0 0 cm /Im0 Do", "64 0 0 64 0 0 cm /Im1 Do"];
    let cache = ImageCache::default();
    for samples in [[22, 174], [17, 99]] {
        let pdf = images(64, &samples, &cmds, false);
        for (page, value) in samples.into_iter().enumerate() {
            for _ in 0..3 {
                let out = paint(&pdf, &cache, page, 1., false);
                assert_eq!(out[(32 * 64 + 32) * 4], value);
            }
        }
    }
    assert_eq!(cache.usage().1, 4);
    let mut commands = vec![];
    for n in 0..48 {
        commands.push(format!("64 0 0 64 0 0 cm /Im{n} Do"));
    }
    let scans = images(
        64,
        &[128; 48],
        &commands.iter().map(String::as_str).collect::<Vec<_>>(),
        false,
    );
    let once = ImageCache::default();
    for page in 0..48 {
        paint(&scans, &once, page, 1., false);
    }
    assert_eq!(once.usage(), (0, 0));
}

#[test]
fn a_shared_image_with_page_local_color_spaces_keeps_each_palette() {
    let _serial = SERIAL.lock().unwrap();
    let mut doc = Document::with_version("1.7");
    let pages = doc.new_object_id();
    let scan = doc.add_object(Stream::new(
        dictionary! {
            "Type"=>"XObject", "Subtype"=>"Image", "Width"=>1, "Height"=>1,
            "ColorSpace"=>"Palette", "BitsPerComponent"=>8
        },
        vec![0],
    ));
    let content = doc.add_object(Stream::new(
        dictionary! {},
        b"64 0 0 64 0 0 cm /Scan Do".to_vec(),
    ));
    let colors = [[255, 0, 0], [0, 0, 255]];
    let mut kids = vec![];
    for rgb in colors {
        let table = Object::string_literal([rgb, [255; 3]].concat());
        let palette = vec!["Indexed".into(), "DeviceRGB".into(), 1.into(), table];
        let page = doc.add_object(dictionary! {
            "Type"=>"Page", "Parent"=>pages, "Contents"=>content,
            "MediaBox"=>vec![0.into(),0.into(),64.into(),64.into()],
            "Resources"=>dictionary! {
                "XObject"=>dictionary! {"Scan"=>scan},
                "ColorSpace"=>dictionary! {"Palette"=>palette}
            }
        });
        kids.push(Object::Reference(page));
    }
    doc.objects.insert(
        pages,
        Object::Dictionary(dictionary! {
            "Type"=>"Pages", "Count"=>2, "Kids"=>kids
        }),
    );
    let root = doc.add_object(dictionary! {"Type"=>"Catalog","Pages"=>pages});
    doc.trailer.set("Root", root);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).unwrap();
    let pdf = Pdf::new(bytes).unwrap();
    let cache = ImageCache::default();
    for page in [0, 0, 1, 1, 0] {
        let pixels = paint(&pdf, &cache, page, 1., false);
        let center = (32 * 64 + 32) * 4;
        assert_eq!(pixels[center..center + 3], colors[page]);
    }
    assert_eq!(cache.usage(), (0, 0));
}

#[test]
fn inline_images_and_stencils_never_share_prepared_pixels() {
    let _serial = SERIAL.lock().unwrap();
    let pdf = images(
        1,
        &[],
        &[
            "64 0 0 64 0 0 cm BI /W 1 /H 1 /BPC 8 /CS /G ID a EI",
            "1 0 0 rg 64 0 0 64 0 0 cm BI /W 1 /H 1 /BPC 1 /IM true ID a EI",
        ],
        false,
    );
    let cache = ImageCache::default();
    for i in 0..2 {
        for _ in 0..3 {
            let out = paint(&pdf, &cache, i, 1., false);
            assert!(out.iter().any(|&b| b < 200));
        }
    }
    assert_eq!(cache.usage(), (0, 0));
}

#[test]
fn per_image_document_and_process_bounds_release_on_drop() {
    let _serial = SERIAL.lock().unwrap();
    let pdf = images(
        1024,
        &[20, 80, 160],
        &[
            "1024 0 0 1024 0 0 cm /Im0 Do",
            "1024 0 0 1024 0 0 cm /Im1 Do",
            "1024 0 0 1024 0 0 cm /Im2 Do",
        ],
        false,
    );
    let fill = |cache: &ImageCache| {
        for i in 0..3 {
            for _ in 0..2 {
                paint(&pdf, cache, i, 1., false);
            }
            assert!(cache.usage().0 <= 8 * MIB);
        }
    };
    let mut docs = Vec::new();
    for _ in 0..4 {
        let images = ImageCache::default();
        fill(&images);
        assert_eq!(images.usage(), (8 * MIB, 0));
        paint(&pdf, &images, 1, 1., false);
        assert_eq!(images.usage().1, 1);
        // The least recently used image has been evicted.
        paint(&pdf, &images, 0, 1., false);
        assert_eq!(images.usage().1, 1);
        docs.push(images);
    }
    let spare = ImageCache::default();
    fill(&spare);
    assert_eq!(spare.usage(), (0, 0));
    drop(docs.pop());
    fill(&spare);
    assert_eq!(spare.usage().0, 8 * MIB);
    drop(docs);
    let large = images(1025, &[70], &["1025 0 0 1025 0 0 cm /Im0 Do"], false);
    let skip = ImageCache::default();
    for _ in 0..3 {
        paint(&large, &skip, 0, 1., false);
    }
    assert_eq!(skip.usage(), (0, 0));
}
