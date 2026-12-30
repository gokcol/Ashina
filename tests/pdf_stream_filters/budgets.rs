//! Exercise the production limits with ordinary small streams and deliberately
//! small test budgets. No large allocation or high compression ratio is needed.
use super::{encode, pdf};
use hayro::hayro_syntax::object::stream::{MAX_DECODED_BYTES, checked_image_samples};
use lopdf::{DecompressError, Document, Error, LoadOptions, Object, Stream, dictionary};
use mypdf_milestone0::{header_footer, redact, viewer, watermark};

#[test]
fn image_budget_allows_scans_and_rejects_invalid_sizes_before_allocation() {
    let pixels = 4960 * 7016;
    assert_eq!(checked_image_samples(4960, 7016, 4), Some(pixels * 4));
    assert_eq!(
        checked_image_samples(8192, 8192, 4),
        Some(MAX_DECODED_BYTES)
    );
    assert_eq!(checked_image_samples(8192, 8193, 1), None);
    assert_eq!(checked_image_samples(8192, 8192, 5), None);
    assert_eq!(checked_image_samples(2, 2, usize::MAX), None);
    assert_eq!(checked_image_samples(2, 0, 1), None);
    assert_eq!(checked_image_samples(2, 2, 0), None);
}

#[test]
fn flatten_refuses_a_missing_image_instead_of_baking_blank_pixels() {
    let image = |data| {
        pdf(Stream::new(
            dictionary! {
                "Type"=>"XObject","Subtype"=>"Image","Width"=>16,"Height"=>16,
                "BitsPerComponent"=>8,"ColorSpace"=>"DeviceGray"
            },
            data,
        ))
    };
    let valid = image(vec![42; 256]);
    assert!(redact::flatten_document(&valid, 72.).is_ok());
    let truncated = image(vec![42; 4]);
    let err = redact::flatten_document(&truncated, 72.).unwrap_err();
    assert!(err.to_string().contains("image"), "{err}");
}

#[test]
fn rendering_never_exports_only_the_decodable_part_of_a_page() {
    let mut doc = Document::load_mem(&pdf(Stream::new(dictionary! {}, vec![42]))).unwrap();
    let page = doc.get_pages()[&1];
    let good = doc.add_object(Stream::new(dictionary! {}, b"q Q".to_vec()));
    let bad = doc.add_object(Stream::new(
        dictionary! {"Filter"=>"ASCIIHexDecode"},
        b"Z>".to_vec(),
    ));
    doc.get_dictionary_mut(page)
        .unwrap()
        .set("Contents", vec![good.into(), bad.into()]);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).unwrap();
    let error = viewer::render_page(&bytes, 0, 1.).unwrap_err();
    assert!(error.to_string().contains("page content"), "{error}");
}

#[test]
fn lenient_loading_does_not_skip_over_budget_objects_or_repair_around_xref_limits() {
    let limit = Some(64 * 1024 * 1024);
    assert_eq!(LoadOptions::default().max_decompressed_size, limit);
    assert_eq!(
        LoadOptions::with_password("example").max_decompressed_size,
        limit
    );
    let mut doc = Document::load_mem(&pdf(Stream::new(dictionary! {}, vec![42]))).unwrap();
    let label =
        doc.add_object(dictionary! {"Label"=>Object::string_literal("document".repeat(64))});
    doc.catalog_mut().unwrap().set("Label", label);
    let mut modern = Vec::new();
    doc.save_modern(&mut modern).unwrap();
    let loaded = Document::load_mem(&modern).unwrap();
    assert!(loaded.get_dictionary(label).is_ok());
    let object_size = loaded
        .objects
        .values()
        .filter_map(|o| o.as_stream().ok())
        .find(|s| s.dict.has_type(b"ObjStm"))
        .unwrap()
        .get_plain_content()
        .unwrap()
        .len();
    assert!(object_size > 512);
    // The first budget rejects the tiny cross-reference table, the second
    // fits that table but stops one byte short of the complete object stream.
    for cap in [1, object_size - 1] {
        let options = LoadOptions::with_max_decompressed_size(cap);
        assert!(matches!(
            Document::load_mem_with_options(&modern, options),
            Err(Error::Decompress(DecompressError::MemoryLimitExceeded { limit })) if limit == cap
        ));
    }
    let options = LoadOptions::with_max_decompressed_size(object_size);
    assert!(
        Document::load_mem_with_options(&modern, options)
            .unwrap()
            .get_dictionary(label)
            .is_ok()
    );
}

#[test]
fn page_limit_includes_all_streams_and_their_separators() {
    let mut doc = Document::new();
    let part = doc.add_object(Stream::new(
        dictionary! {"Filter"=>"FlateDecode"},
        encode::flate(b"q Q", 6),
    ));
    let page = doc.add_object(dictionary! {"Contents"=>vec![part.into(), part.into()]});
    assert_eq!(
        doc.get_page_content_with_limit(page, 8).unwrap(),
        b"q Q\nq Q\n"
    );
    for cap in [0, 4, 7] {
        assert!(matches!(
            doc.get_page_content_with_limit(page, cap),
            Err(Error::Decompress(DecompressError::MemoryLimitExceeded { limit })) if limit == cap
        ));
    }
}

#[test]
fn invalid_predictor_sizes_stop_filtering_and_stamp_edits() {
    for (predictor, columns, colors) in [(12, 7, 1), (12, i64::MAX, 4), (2, 1, 257)] {
        let stream = Stream::new(
            dictionary! {
                "Filter"=>"FlateDecode",
                "DecodeParms"=> dictionary! {"Predictor"=>predictor,"Columns"=>columns,"Colors"=>colors}
            },
            encode::flate(b"q Q", 6),
        );
        assert!(matches!(
            stream.get_plain_content(),
            Err(Error::Decompress(DecompressError::Predictor(_)))
        ));
        let mut doc = Document::load_mem(&pdf(stream.clone())).unwrap();
        let page = doc.get_pages()[&1];
        let id = doc.add_object(stream);
        doc.get_dictionary_mut(page).unwrap().set("Contents", id);
        let mut bytes = Vec::new();
        doc.save_to(&mut bytes).unwrap();
        assert!(header_footer::summary(&bytes).is_err());
        assert!(watermark::count(&bytes).is_err());
    }
}
