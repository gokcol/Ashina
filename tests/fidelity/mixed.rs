//! One page with a native text edit, regenerated form appearance and a
//! translucent gradient. Check each renderer against its own earlier output.
use super::*;
use annotations::{Annotation, FillPattern, Kind, Style};
use mypdf_milestone0::{document, identity, signature_edit, signing, viewer};

fn check_changes(before: &image::RgbImage, after: &image::RgbImage) {
    assert_eq!(before.dimensions(), (400, 500));
    assert_eq!(after.dimensions(), before.dimensions());
    let mut text = 0;
    let mut widget = 0;
    let mut gradient = 0;
    for (x, y, pixel) in before.enumerate_pixels() {
        if pixel != after.get_pixel(x, y) {
            match (x, y) {
                (39..=115, 154..=181) => text += 1,
                (39..=190, 253..=280) => widget += 1,
                (237..=343, 197..=303) => gradient += 1,
                _ => panic!("Unexpected change outside the three edits at {x},{y}"),
            }
        }
    }
    assert!(text > 10, "Missing native text change");
    assert!(widget > 50, "Stale field appearance");
    assert!(gradient > 500, "Missing gradient change");
}

fn check_pages(
    paths: &[std::path::PathBuf; 4],
    render: impl Fn(&Path, u32) -> Result<image::RgbImage>,
) -> Result<()> {
    let [original, first, second, last] = paths;
    let control = render(original, 2)?;
    for path in &paths[1..] {
        assert!(render(path, 2)? == control, "Rotated page changed");
    }
    let first = render(first, 1)?;
    check_changes(&render(original, 1)?, &first);
    check_changes(&first, &render(second, 1)?);
    assert!(
        render(last, 1)? == first,
        "Returning to the first values changed the rendering"
    );
    Ok(())
}

#[tokio::test]
async fn signed_mixed_edits_preserve_fonts_and_all_untouched_pixels() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let paths = ["source", "first", "second", "last"]
        .map(|name| dir.path().join(format!("mixed-{name}.pdf")));
    let label = "İzmir · Grüße";
    let source = shared_content(b"BT /F1 18 Tf 40 325 Td (Item A) Tj ET")?;
    let labelled = content::add_text(&source, 1, label, [40., 90., 220., 34.], 14., [0.; 3])?;
    let source = indirect_form_arrays(&labelled)?;
    let original = Document::load_mem(&source)?;
    let font_streams = original
        .objects
        .values()
        .filter_map(|obj| obj.as_dict().ok())
        .filter_map(|dict| {
            dict.get(b"FontFile2")
                .or_else(|_| dict.get(b"FontFile3"))
                .or_else(|_| dict.get(b"ToUnicode"))
                .ok()
        })
        .map(Object::as_reference)
        .collect::<Result<Vec<_>, _>>()?;
    assert!(
        font_streams.len() >= 2,
        "Expected a font program and Unicode map"
    );
    let identity = identity::create("Review fixture", "fixture-password", true)?;
    let signer = identity::FileSigner::load(&identity.pkcs12, "fixture-password", None)?;
    let signed = signing::sign(&source, &signer, "ReviewSignature", false).await?;
    file_save::write_new(&paths[0], &signed)?;
    signature_edit::unlock(&signed)?;
    let field = forms::fields(&signed)?
        .into_iter()
        .find(|f| f.name == "Code")
        .unwrap()
        .id;
    let mut shape = Annotation::new(
        0,
        [240., 200., 340., 300.],
        Kind::Rectangle,
        Style {
            fill_pattern: FillPattern::Gradient,
            fill: Some([0.2, 0.5, 0.75]),
            gradient: Some(four_stop_gradient()),
            opacity: 0.65,
            ..Default::default()
        },
    );
    let mut from = "Item A";
    for (pair, (to, code, percent)) in paths.windows(2).zip([
        ("Item B", "TR-035", 66),
        ("Item C", "DE-456", 88),
        ("Item B", "TR-035", 66),
    ]) {
        let previous = fs::read(&pair[0])?;
        let edited = document::replace_run(&previous, 1, from, to)?;
        let filled = forms::fill(&edited, field, &code.to_lowercase())?;
        shape.style.gradient.as_mut().unwrap().stops[1].percent = percent;
        let reviewed = annotations::export(&filled, std::slice::from_ref(&shape))?;
        let next = signature_edit::incremental_update(&previous, &reviewed)?;
        file_save::write_new(&pair[1], &next)?;
        let bytes = fs::read(&pair[1])?;
        assert!(bytes.starts_with(&previous));
        let signatures = signing::verify(&bytes, None)?;
        assert_eq!(signatures.len(), 1);
        let sig = &signatures[0];
        assert!(
            sig.crypto_valid
                && sig.digest_matches
                && sig.byte_range_valid
                && !sig.covers_current_file
        );
        let fields = forms::fields(&bytes)?;
        let f = fields.iter().find(|f| f.id == field).unwrap();
        assert!(f.has_field_rules());
        assert_eq!(f.value, code);
        let runs = document::text_runs(&bytes, 1)?;
        assert!(runs.iter().any(|r| r.text == label));
        assert!(runs.iter().any(|r| r.text == to));
        assert_eq!(document::text_runs(&bytes, 2)?[1].text, "Item A");
        let doc = Document::load_mem(&bytes)?;
        assert_eq!(annotations::load(&doc), [shape.clone()]);
        for id in &font_streams {
            let before = original.get_object(*id)?.as_stream()?;
            let after = doc.get_object(*id)?.as_stream()?;
            assert!(
                before.dict == after.dict && before.content == after.content,
                "Embedded font resource {id:?} changed"
            );
        }
        from = to;
    }
    check_pages(&paths, |path, page| {
        let ([w, h], pixels) = viewer::render_page(&fs::read(path)?, page as usize - 1, 1.)?;
        let rgba = image::RgbaImage::from_raw(w as u32, h as u32, pixels).unwrap();
        Ok(image::DynamicImage::ImageRgba8(rgba).into_rgb8())
    })?;
    if std::env::var_os("ASHINA_CHECK_POPPLER").is_some() {
        check_pages(&paths, render)?;
        check_signature_in_poppler(&paths[3], false)?;
    }
    if let Some(dir) = std::env::var_os("ASHINA_REVIEW_OUTPUT") {
        fs::create_dir_all(&dir)?;
        for path in paths {
            file_save::write_new(
                &Path::new(&dir).join(path.file_name().unwrap()),
                &fs::read(path)?,
            )?;
        }
    }
    Ok(())
}
