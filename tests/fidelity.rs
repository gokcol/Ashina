//! An isolated edit must leave the rest of the PDF intact. Use a synthetic
//! third-party-style document, with no Ashina-specific keys in its source.
use anyhow::Result;
use lopdf::{Document, Object, Stream, dictionary};
use mypdf_milestone0::{
    annotations, content, file_save, forms, navigation, properties, recovery, text_block,
    text_layer,
};
use std::{fs, path::Path, process::Command};

#[path = "fidelity/mixed.rs"]
mod mixed;

const EDIT: [f32; 4] = [40., 120., 220., 50.];

fn original() -> Result<Vec<u8>> {
    let mut doc = Document::with_version("1.7");
    let pages = doc.new_object_id();
    let front = doc.new_object_id();
    let back = doc.new_object_id();
    let font = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding"
    });
    let fonts = dictionary! {"F1" => font};
    let image = doc.add_object(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => 2, "Height" => 2,
            "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8
        },
        vec![200, 60, 20, 20, 120, 200, 30, 200, 40, 160, 60, 180],
    ));
    let layer =
        doc.add_object(dictionary! {"Type" => "OCG", "Name" => Object::string_literal("Art")});
    let resources = doc.add_object(dictionary! {
        "Font" => fonts.clone(), "XObject" => dictionary! {"Img" => image}, "Properties" => dictionary! {"Art" => layer}
    });
    let painting = doc.add_object(Stream::new(dictionary! {}, b"BT /F1 18 Tf 40 445 Td (Caf\xe9 \x80) Tj ET\n/OC /Art BDC q 80 0 0 80 280 380 cm /Img Do Q EMC\n".to_vec()));
    let dest = vec![Object::Reference(back), Object::Name(b"Fit".to_vec())];
    let link = doc.add_object(dictionary! {
        "Type" => "Annot", "Subtype" => "Link", "P" => front, "Rect" => vec![38.into(), 440.into(), 101.into(), 463.into()],
        "Dest" => dest.clone()
    });
    let note = doc.add_object(dictionary! {
        "Type" => "Annot", "Subtype" => "Text", "P" => front, "Rect" => vec![40.into(), 60.into(), 60.into(), 80.into()],
        "T" => Object::string_literal("Alex"), "Contents" => Object::string_literal("Check quantity")
    });
    let reply = doc.add_object(dictionary! {
        "Type" => "Annot", "Subtype" => "Text", "P" => front, "Rect" => vec![70.into(), 60.into(), 90.into(), 80.into()],
        "IRT" => note, "RT" => "R", "T" => Object::string_literal("Kai"), "Contents" => Object::string_literal("Checked")
    });
    let appearance = doc.add_object(Stream::new(dictionary! {
        "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), 150.into(), 26.into()],
        "Resources" => dictionary! {"Font" => fonts.clone()}
    }, b"BT /F1 12 Tf 4 8 Td (AB-123) Tj ET".to_vec()));
    let field = doc.new_object_id();
    let widget = doc.add_object(dictionary! {
        "Type" => "Annot", "Subtype" => "Widget", "Parent" => field, "P" => front, "F" => 4,
        "Rect" => vec![40.into(), 220.into(), 190.into(), 246.into()], "AP" => dictionary! {"N" => appearance}
    });
    let js = "if (!/^[A-Z]{2}-[0-9]{3}$/i.test(event.value)) event.rc=false; else event.value=event.value.toUpperCase();";
    doc.objects.insert(field, dictionary! {
        "FT" => "Tx", "T" => Object::string_literal("Code"), "V" => Object::string_literal("AB-123"),
        "Kids" => vec![widget.into()], "AA" => dictionary! {"V" => dictionary! {"S" => "JavaScript", "JS" => Object::string_literal(js)}}
    }.into());
    let form = doc.add_object(dictionary! {
        "Fields" => vec![field.into()], "DA" => Object::string_literal("/F1 12 Tf 0 g"), "DR" => dictionary! {"Font" => fonts}
    });
    doc.objects.insert(
        front,
        dictionary! {
            "Type" => "Page", "Parent" => pages, "Contents" => painting, "Resources" => resources,
            "Annots" => vec![link.into(), note.into(), reply.into(), widget.into()]
        }
        .into(),
    );
    doc.objects.insert(
        back,
        dictionary! {
            "Type" => "Page", "Parent" => pages, "Contents" => painting, "Resources" => resources,
            "Rotate" => 90, "CropBox" => vec![10.into(), 20.into(), 390.into(), 480.into()]
        }
        .into(),
    );
    doc.objects.insert(
        pages,
        dictionary! {
            "Type" => "Pages", "Kids" => vec![front.into(), back.into()], "Count" => 2,
            "MediaBox" => vec![0.into(), 0.into(), 400.into(), 500.into()]
        }
        .into(),
    );
    let outline = doc.new_object_id();
    let item = doc.add_object(
        dictionary! {"Title" => Object::string_literal("Appendix"), "Parent" => outline, "Dest" => dest},
    );
    doc.objects.insert(
        outline,
        dictionary! {"Type" => "Outlines", "First" => item, "Last" => item, "Count" => 1}.into(),
    );
    let xml = br#"<x:xmpmeta xmlns:x="adobe:ns:meta/">
        <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
            <rdf:Description rdf:about="" xmlns:test="urn:ashina:test" test:ref="revision-8"/>
        </rdf:RDF>
    </x:xmpmeta>"#;
    let metadata = doc.add_object(Stream::new(
        dictionary! {"Type" => "Metadata", "Subtype" => "XML"},
        xml.to_vec(),
    ));
    let catalog = doc.add_object(dictionary! {
        "Type" => "Catalog", "Pages" => pages, "Metadata" => metadata, "Outlines" => outline, "AcroForm" => form,
        "PageLabels" => dictionary! {"Nums" => vec![0.into(), dictionary! {"S" => "r"}.into()]},
        "OCProperties" => dictionary! {"OCGs" => vec![layer.into()], "D" => dictionary! {"Order" => vec![layer.into()], "ON" => vec![layer.into()]}}
    });
    let info = doc.add_object(dictionary! {"Title" => Object::string_literal("Fidelity"), "Custom" => Object::string_literal("Keep")});
    doc.trailer.set("Root", catalog);
    doc.trailer.set("Info", info);
    content::serialize(&mut doc)
}

fn unchanged_objects(before: &Document, bytes: &[u8], expected: Option<&str>) -> Result<()> {
    let added = usize::from(expected.is_some());
    let after = Document::load_mem(bytes)?;
    assert_eq!(before.get_pages(), after.get_pages());
    for key in [b"Root", b"Info"] {
        assert_eq!(before.trailer.get(key)?, after.trailer.get(key)?);
    }
    let page = before.get_pages()[&1];
    for (id, old) in &before.objects {
        let new = after.get_object(*id)?;
        if *id == page {
            let mut dict = new.as_dict()?.clone();
            let annots = dict.get_mut(b"Annots")?.as_array_mut()?;
            let count = old.as_dict()?.get(b"Annots")?.as_array()?.len();
            assert_eq!(annots.len(), count + added);
            annots.truncate(count);
            assert_eq!(&dict, old.as_dict()?);
        } else if let (Object::Stream(a), Object::Stream(b)) = (old, new) {
            // File offsets may change. The original encoded streams must not.
            assert_eq!(a.dict, b.dict, "dictionary {id:?}");
            assert_eq!(a.content, b.content, "stream {id:?}");
        } else {
            assert_eq!(old, new, "original object {id:?}");
        }
    }
    let layers = annotations::load(&after);
    assert_eq!(layers.len(), added);
    if expected.is_some() {
        assert_eq!(layers[0].kind.text(), expected);
        assert_eq!(layers[0].page, 0);
    }
    Ok(())
}

fn check_semantics(bytes: &[u8]) -> Result<()> {
    check_filled_semantics(bytes, "AB-123")
}

fn check_filled_semantics(bytes: &[u8], code: &str) -> Result<()> {
    let outline = navigation::outline(bytes)?;
    assert_eq!(outline.len(), 1);
    assert_eq!(outline[0].title, "Appendix");
    assert_eq!(outline[0].page, Some(1));
    let links = navigation::links(bytes)?;
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].target, navigation::Target::Page(1));
    let fields = forms::fields(bytes)?;
    assert_eq!(fields.len(), 1);
    let f = &fields[0];
    assert_eq!((&*f.name, &*f.value, f.widgets.len()), ("Code", code, 1));
    assert!(f.has_field_rules());
    assert!(forms::fill(bytes, f.id, "wrong").is_err());
    let filled = forms::fill(bytes, f.id, "tr-035")?;
    assert_eq!(forms::fields(&filled)?[0].value, "TR-035");
    Ok(())
}

#[test]
fn recovery_keeps_same_named_forms_separate_through_review_and_repeat_saves() -> Result<()> {
    use mypdf_milestone0::{health, viewer};
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("recovery");
    let source = original()?;
    let original_path = temp.path().join("reference.pdf");
    file_save::write_new(&original_path, &source)?;
    let appendix = viewer::render_page(&source, 1, 1.0)?;
    let forms = [
        (
            temp.path().join("a/report.pdf"),
            "İnceleme – 東京",
            "TR-035",
        ),
        (
            temp.path().join("b/report.pdf"),
            "Bericht – مراجعة",
            "DE-456",
        ),
    ];
    let store = recovery::Store::new(&root)?;
    for (i, (path, title, code)) in forms.iter().enumerate() {
        fs::create_dir_all(path.parent().unwrap())?;
        file_save::write_new(path, &source)?;
        let field = forms::fields(&source)?[0].id;
        let filled = forms::fill(&source, field, &code.to_lowercase())?;
        let mut info = properties::read(&filled)?.metadata;
        info.fields[0] = title.to_string();
        let updated = properties::update(&filled, &info)?;
        store.write(i as u64 + 1, path.clone(), 17, 1, &updated)?;
    }
    drop(store);
    let mut restored = recovery::Store::new(&root)?;
    let (entries, errors) = restored.scan()?;
    assert!(errors.is_empty());
    assert_eq!(entries.len(), forms.len());
    for (path, title, code) in forms {
        let entry = entries
            .iter()
            .find(|e| e.metadata.original == path)
            .unwrap();
        let recovered = restored.read(entry)?;
        let mut bytes = recovered.clone();
        let mut expected = file_save::fingerprint(&source);
        assert!(fs::read(&path)? == source);
        for _ in 0..3 {
            let marks = annotations::load(&Document::load_mem(&bytes)?);
            let session = annotations::Session::new(bytes.into(), marks, true);
            let pages = [
                viewer::PageSize {
                    width: 400.,
                    height: 500.,
                },
                viewer::PageSize {
                    width: 460.,
                    height: 380.,
                },
            ];
            let report = health::Report::current(&session.annotations, &pages, false)
                .inspect(session.source.clone(), |_| true)
                .unwrap();
            assert!(
                !report
                    .findings
                    .iter()
                    .any(|f| f.check == health::Check::Required)
            );
            expected = file_save::write(&path, &session.snapshot_bytes()?, Some(expected))?;
            bytes = fs::read(&path)?;
            assert_eq!(properties::read(&bytes)?.metadata.fields[0], title);
            check_filled_semantics(&bytes, code)?;
            assert!(viewer::render_page(&bytes, 1, 1.0)? == appendix);
        }
        assert!(restored.read(entry)? == recovered);
        if std::env::var_os("ASHINA_CHECK_POPPLER").is_some() {
            assert!(render(&path, 2)? == render(&original_path, 2)?);
        }
    }
    Ok(())
}

fn render(path: &Path, page: u32) -> Result<image::RgbImage> {
    let name = path.with_extension(format!("page-{page}"));
    let status = Command::new("pdftoppm")
        .args([
            "-cropbox",
            "-r",
            "72",
            "-png",
            "-singlefile",
            "-f",
            &page.to_string(),
        ])
        .arg(path)
        .arg(&name)
        .status()?;
    assert!(status.success());
    Ok(image::open(path.with_extension(format!("page-{page}.png")))?.to_rgb8())
}

fn check_pixels(source: &Path, untouched: &Path, saved: &Path, repeated: &Path) -> Result<()> {
    for page in [1, 2] {
        let before = render(source, page)?;
        assert!(
            before == render(untouched, page)?,
            "no-op export changed page {page}"
        );
        let after = render(saved, page)?;
        let again = render(repeated, page)?;
        assert_eq!(
            before.dimensions(),
            if page == 1 { (400, 500) } else { (460, 380) }
        );
        assert_eq!(before.dimensions(), after.dimensions());
        assert!(after == again, "second save changed page {page}");
        let mut changed = 0;
        let [left, top, width, height] = EDIT.map(|v| v as u32);
        for (x, y, pixel) in before.enumerate_pixels() {
            if pixel != after.get_pixel(x, y) {
                assert!(
                    page == 1
                        && (left..left + width).contains(&x)
                        && (top..top + height).contains(&y),
                    "unexpected difference at {page}/{x}/{y}"
                );
                changed += 1;
            }
        }
        println!("page {page}: {changed} modified pixels");
        if page == 1 {
            assert!(changed > 100, "expected a visible edit");
        }
    }
    Ok(())
}

#[test]
fn local_text_edit_save_as_recover_and_resave_preserve_unrelated_content() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let bytes = original()?;
    let before = Document::load_mem(&bytes)?;
    let source = dir.join("source.pdf");
    let saved = dir.join("saved.pdf");
    let repeated = dir.join("resaved.pdf");
    file_save::write(&source, &bytes, None)?;
    check_semantics(&bytes)?;
    let mut session =
        annotations::Session::new(bytes.clone().into(), annotations::load(&before), true);
    let untouched = annotations::export(&session.source, &session.annotations)?;
    unchanged_objects(&before, &untouched, None)?;
    let edit = text_layer::add(
        &session.source,
        1,
        "Draft",
        EDIT,
        16.,
        [0.; 3],
        &Default::default(),
        &[],
    )?;
    session.commit_document(edit)?;
    session.undo();
    assert_eq!(session.source.as_ref(), bytes);
    session.redo();
    let mut revision = text_block::Replacement {
        selection: text_block::Selection {
            runs: vec![],
            annotations: vec![(session.annotations[0].id.clone(), "Draft".into())],
        },
        text: "Reviewed".into(),
        rect: EDIT,
        size: 16.,
        color: [0.; 3],
        format: Default::default(),
        spans: vec![],
        layout: vec![],
    };
    session.commit_document(text_block::replace(&session.source, 1, &revision)?)?;
    session.undo();
    assert_eq!(session.annotations[0].kind.text(), Some("Draft"));
    session.redo();
    let result = annotations::export(&session.source, &session.annotations)?;
    file_save::write(&saved, &result, None)?;
    let reopened = fs::read(&saved)?;
    let root = dir.join("recovery");
    let store = recovery::Store::new(&root)?;
    store.write(1, saved.clone(), session.revision(), 0, &reopened)?;
    drop(store);
    let mut restored = recovery::Store::new(&root)?;
    let (copies, errors) = restored.scan()?;
    assert!(errors.is_empty());
    assert_eq!(copies.len(), 1);
    let recovered = restored.read(&copies[0])?;
    assert_eq!(recovered, reopened);
    let marks = annotations::load(&Document::load_mem(&recovered)?);
    let hash = file_save::write(&repeated, &recovered, None)?;
    file_save::write(
        &repeated,
        &annotations::export(&recovered, &marks)?,
        Some(hash),
    )?;
    // Reopen from disk each time. Alternate real edits so the final rendering
    // must match the first reviewed copy even after multiple rewrites.
    let mut object_counts = [None; 2];
    let control_page = mypdf_milestone0::viewer::render_page(&bytes, 1, 1.)?;
    for cycle in 0..100 {
        let current = fs::read(&repeated)?;
        let layers = annotations::load(&Document::load_mem(&current)?);
        assert_eq!(layers.len(), 1);
        let (from, to) = if cycle % 2 == 0 {
            ("Reviewed", "Draft")
        } else {
            ("Draft", "Reviewed")
        };
        assert_eq!(layers[0].kind.text(), Some(from));
        revision.selection.annotations = vec![(layers[0].id.clone(), from.into())];
        revision.text = to.into();
        let edited = text_block::replace(&current, 1, &revision)?;
        let next = annotations::export(&edited, &annotations::load(&Document::load_mem(&edited)?))?;
        file_save::write(&repeated, &next, Some(file_save::fingerprint(&current)))?;
        let actual = fs::read(&repeated)?;
        unchanged_objects(&before, &actual, Some(to))?;
        check_semantics(&actual)?;
        if (cycle + 1) % 10 == 0 {
            assert!(
                mypdf_milestone0::viewer::render_page(&actual, 1, 1.)? == control_page,
                "Untouched page changed on save {}",
                cycle + 1
            );
        }
        let count = Document::load_mem(&actual)?.objects.len();
        assert_eq!(
            *object_counts[cycle % 2].get_or_insert(count),
            count,
            "object growth at cycle {cycle}"
        );
    }
    assert_eq!(fs::read(&source)?, bytes);
    for pdf in [&reopened, &fs::read(&repeated)?] {
        unchanged_objects(&before, pdf, Some("Reviewed"))?;
        check_semantics(pdf)?;
        assert_eq!(
            properties::read(&bytes)?.metadata,
            properties::read(pdf)?.metadata
        );
    }
    if std::env::var_os("ASHINA_CHECK_POPPLER").is_some() {
        let noop = dir.join("noop.pdf");
        file_save::write(&noop, &untouched, None)?;
        check_pixels(&source, &noop, &saved, &repeated)?;
    }
    Ok(())
}

fn check_signature_in_poppler(path: &Path, whole_file: bool) -> Result<()> {
    if std::env::var_os("ASHINA_CHECK_POPPLER").is_none() {
        return Ok(());
    }
    // This is a disposable test identity. Verify the signed bytes offline,
    // without asking a certificate authority to vouch for the signer.
    let result = Command::new("pdfsig")
        .env("LC_ALL", "C")
        .args(["-nocert", "-no-ocsp"])
        .arg(path)
        .output()?;
    let report = String::from_utf8_lossy(&result.stdout);
    assert!(
        result.status.success() && report.contains("Signature is Valid"),
        "{report} {}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(
        report.contains("Total document signed"),
        whole_file,
        "{report}"
    );
    Ok(())
}

// External PDF writers may store both arrays outside their dictionaries.
// The array reference itself is neither a field nor a page annotation.
fn indirect_form_arrays(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut doc = Document::load_mem(bytes)?;
    let form = doc.catalog()?.get(b"AcroForm")?.as_reference()?;
    let page = doc.get_pages()[&1];
    for (owner, key) in [(form, "Fields"), (page, "Annots")] {
        let list = doc.get_dictionary(owner)?.get(key.as_bytes())?.clone();
        let id = doc.add_object(list);
        doc.get_dictionary_mut(owner)?.set(key, id);
    }
    content::serialize(&mut doc)
}

#[test]
fn editing_the_appendix_keeps_foreign_annotation_lists_intact() -> Result<()> {
    use annotations::{Annotation, Kind};
    let mut doc = Document::load_mem(&indirect_form_arrays(&original()?)?)?;
    let front = doc.get_pages()[&1];
    let list = doc.get_dictionary(front)?.get(b"Annots")?.clone();
    let mark = Annotation::new(1, [30., 40., 60., 70.], Kind::Rectangle, Default::default());
    // Even an unreadable list on a different page must not silently disappear.
    for value in [
        list.clone(),
        Object::Reference((999, 0)),
        Object::Integer(42),
    ] {
        doc.get_dictionary_mut(front)?.set("Annots", value.clone());
        let source = content::serialize(&mut doc)?;
        let saved = annotations::export(&source, std::slice::from_ref(&mark))?;
        let reopened = Document::load_mem(&saved)?;
        assert_eq!(reopened.get_dictionary(front)?.get(b"Annots")?, &value);
        if value == list {
            check_semantics(&saved)?;
            assert_eq!(doc.dereference(&list)?.1, reopened.dereference(&list)?.1);
        }
    }
    Ok(())
}

#[test]
fn editing_refuses_to_overwrite_a_damaged_annotation_list() -> Result<()> {
    use annotations::{Annotation, Kind};
    let mark = Annotation::new(0, [30., 40., 60., 70.], Kind::Rectangle, Default::default());
    for broken in [Object::Reference((999, 0)), Object::Integer(42)] {
        let mut doc = Document::load_mem(&original()?)?;
        let front = doc.get_pages()[&1];
        doc.get_dictionary_mut(front)?.set("Annots", broken);
        let source = content::serialize(&mut doc)?;
        assert!(annotations::export(&source, std::slice::from_ref(&mark)).is_err());
        assert!(annotations::append(&source, &mark).is_err());
    }
    Ok(())
}

#[test]
fn writing_to_empty_or_null_annotation_lists_only_changes_the_target_page() -> Result<()> {
    use annotations::{Annotation, Kind};
    let mut base = Document::load_mem(&original()?)?;
    base.catalog_mut()?.remove(b"AcroForm");
    let pages = base.get_pages();
    let mark = Annotation::new(0, [30., 40., 60., 70.], Kind::Rectangle, Default::default());
    for value in [
        Object::Null,
        Object::Reference(base.add_object(Object::Null)),
        Object::Reference(base.add_object(Object::Array(vec![]))),
    ] {
        let mut doc = base.clone();
        for page in pages.values() {
            doc.get_dictionary_mut(*page)?.set("Annots", value.clone());
        }
        let source = content::serialize(&mut doc)?;
        for output in [
            annotations::append(&source, &mark)?,
            annotations::export(&source, std::slice::from_ref(&mark))?,
        ] {
            let saved = Document::load_mem(&output)?;
            assert_eq!(annotations::load(&saved), std::slice::from_ref(&mark));
            assert_eq!(saved.get_dictionary(pages[&2])?.get(b"Annots")?, &value);
            assert_eq!(doc.dereference(&value)?.1, saved.dereference(&value)?.1);
        }
    }
    Ok(())
}

#[tokio::test]
async fn signing_refuses_to_overwrite_an_unreadable_field_or_annotation_list() -> Result<()> {
    use mypdf_milestone0::{identity, signing};
    let identity = identity::create("Review fixture", "fixture-password", true)?;
    let signer = identity::FileSigner::load(&identity.pkcs12, "fixture-password", None)?;
    let doc = Document::load_mem(&original()?)?;
    let form = doc.catalog()?.get(b"AcroForm")?.as_reference()?;
    let page = doc.get_pages()[&1];
    for (owner, key) in [(form, "Fields"), (page, "Annots")] {
        for broken in [Object::Integer(1), Object::Reference((999, 0))] {
            let mut damaged = doc.clone();
            damaged.get_dictionary_mut(owner)?.set(key, broken);
            let bytes = content::serialize(&mut damaged)?;
            let error = signing::sign(&bytes, &signer, "Reviewer", false)
                .await
                .unwrap_err();
            assert!(
                format!("{error:#}").contains(&format!("/{key} array")),
                "{error:#}"
            );
        }
    }
    Ok(())
}

#[tokio::test]
async fn placing_then_removing_a_signature_preserves_indirect_form_arrays() -> Result<()> {
    use mypdf_milestone0::{identity, signature_edit, signing, viewer};
    let source = indirect_form_arrays(&original()?)?;
    let identity = identity::create("Review fixture", "fixture-password", true)?;
    let signer = identity::FileSigner::load(&identity.pkcs12, "fixture-password", None)?;
    let request = signing::DesktopSigningRequest {
        field: "ReviewSignature".into(),
        rect: Some([40., 120., 240., 174.]),
        name: "Reviewer".into(),
        ..Default::default()
    };
    let signed = signing::sign_custom(&source, &signer, &request).await?;
    let fields = forms::fields(&signed)?;
    assert_eq!(fields.len(), 2);
    assert_eq!(fields[0].name, "Code");
    assert_eq!(fields[0].widgets.len(), 1);
    assert_eq!(fields[1].name, request.field);
    assert_eq!(navigation::links(&signed)?.len(), 1);
    let cleared = signature_edit::remove_signature(&signed, &request.field)?;
    assert!(cleared.starts_with(&signed));
    check_semantics(&cleared)?;
    let annotations = |bytes: &[u8]| -> Result<Vec<Object>> {
        let doc = Document::load_mem(bytes)?;
        let page = doc.get_dictionary(doc.get_pages()[&1])?;
        Ok(doc.dereference(page.get(b"Annots")?)?.1.as_array()?.clone())
    };
    assert_eq!(annotations(&source)?, annotations(&cleared)?);
    assert!(viewer::render_page(&source, 0, 1.)? == viewer::render_page(&cleared, 0, 1.)?);
    Ok(())
}

#[tokio::test]
async fn multilingual_signature_request_survives_review_clear_and_resigning() -> Result<()> {
    use mypdf_milestone0::{
        document, form_design, identity, signature_edit, signing, unicode_text, viewer,
    };
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("request.pdf");
    let kind = form_design::FieldType::Signature;
    let mut properties = form_design::Properties::new(kind, "承認 · אישור");
    properties.caption = "Lütfen imzalayın".into();
    let rect = [40., 120., 240., 174.];
    // The rotated control page also carries embedded, searchable text.
    // East Asian fonts are optional on some Windows installations.
    let mut writer =
        unicode_text::Writer::new(&unicode_text::Preferred::File(document::default_font()?))?;
    let labels = if writer.measure("契約番号", 14.).is_ok() {
        "שלום עולם\n契約番号"
    } else {
        "שלום עולם"
    };
    let base = content::add_text(
        &original()?,
        2,
        labels,
        [80., 150., 260., 90.],
        14.,
        [0.; 3],
    )?;
    let (bytes, id) = form_design::add(&base, 0, rect, kind, &properties)?;
    let source = indirect_form_arrays(&bytes)?;
    let appendix = viewer::render_page(&source, 1, 1.)?;
    let identity = identity::create("Review fixture", "fixture-password", true)?;
    let signer = identity::FileSigner::load(&identity.pkcs12, "fixture-password", None)?;
    let request = signing::DesktopSigningRequest {
        field: properties.name.clone(),
        rect: Some(rect),
        name: "Reviewer".into(),
        ..Default::default()
    };
    let signed = signing::sign_custom(&source, &signer, &request).await?;
    let mut prior = file_save::write(&path, &signed, None)?;
    let first = fs::read(&path)?;
    assert!(signature_edit::signed_revision(&first, &request.field)? == signed);
    signature_edit::unlock(&first)?;
    let code_id = forms::fields(&first)?[0].id;
    let review = forms::fill(&first, code_id, "tr-035")?;
    let updated = signature_edit::incremental_update(&first, &review)?;
    prior = file_save::write(&path, &updated, Some(prior))?;
    let reopened = fs::read(&path)?;
    assert!(reopened.starts_with(&signed));
    let reports = signing::verify(&reopened, None)?;
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].field, request.field);
    assert!(
        reports[0].crypto_valid && reports[0].digest_matches && !reports[0].covers_current_file
    );
    check_signature_in_poppler(&path, false)?;
    let cleared = signature_edit::remove_signature(&reopened, &request.field)?;
    prior = file_save::write(&path, &cleared, Some(prior))?;
    let restored = fs::read(&path)?;
    assert!(restored.starts_with(&reopened));
    assert!(signing::verify(&restored, None)?.is_empty());
    let fields = forms::fields(&restored)?;
    assert_eq!(fields.len(), 2);
    assert_eq!(fields[1].signable_widget().unwrap().id, id);
    assert_eq!(fields[1].signature_caption, properties.caption);
    let again = signing::sign_custom(&restored, &signer, &request).await?;
    file_save::write(&path, &again, Some(prior))?;
    let final_bytes = fs::read(&path)?;
    assert!(final_bytes.starts_with(&restored));
    check_signature_in_poppler(&path, true)?;
    for revision in [&reopened, &restored, &final_bytes] {
        let fields = forms::fields(revision)?;
        assert_eq!(fields.len(), 2);
        assert_eq!(fields[0].value, "TR-035");
        assert_eq!(fields[1].id, id);
        assert_eq!(fields[1].widgets.len(), 1);
        assert!(viewer::render_page(revision, 1, 1.)? == appendix);
    }
    let pdf = hayro::hayro_syntax::Pdf::new(final_bytes).unwrap();
    let text = viewer::extract_page(
        &pdf.pages()[1],
        &hayro::hayro_interpret::InterpreterCache::new(),
    );
    for label in labels.lines() {
        assert_eq!(
            text.find(label, 1).len(),
            1,
            "missing {label} in {:?}",
            text.text
        );
    }
    Ok(())
}

#[tokio::test]
async fn repeated_signed_review_preserves_original_signature_and_multilingual_thread() -> Result<()>
{
    use annotations::{Annotation, Kind};
    use mypdf_milestone0::{identity, review, signature_edit, signing};
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("review.pdf");
    let identity = identity::create("Review fixture", "fixture-password", true)?;
    let signer = identity::FileSigner::load(&identity.pkcs12, "fixture-password", None)?;
    let signed = signing::sign(&original()?, &signer, "ReviewSignature", false).await?;
    file_save::write(&path, &signed, None)?;
    check_signature_in_poppler(&path, true)?;
    let fields = forms::fields(&signed)?;
    let invisible = fields.iter().find(|f| f.name == "ReviewSignature").unwrap();
    assert!(matches!(
        invisible.kind,
        forms::FieldKind::Signature { signed: true }
    ));
    assert!(invisible.widgets.is_empty() && invisible.signable_widget().is_none());
    signature_edit::unlock(&signed)?;
    let content = "İstanbul, ığüşöç · Grüße aus Köln · 漢字 日本語 한글 · مرحبا بالعالم · שלום";
    let mut note = Annotation::new(
        0,
        [20., 35., 52., 67.],
        Kind::Note {
            text: content.into(),
        },
        Default::default(),
    );
    note.object.review = review::Review {
        author: "İpek Şahin".into(),
        created: 1_700_000_000,
        replies: vec![review::Reply {
            author: "李 明".into(),
            created: 1_700_000_001,
            text: content.into(),
        }],
        ..Default::default()
    };
    for n in 0..50 {
        let current = fs::read(&path)?;
        let mut marks = annotations::load(&Document::load_mem(&current)?);
        if n == 0 {
            assert!(marks.is_empty());
            marks.push(note.clone());
        } else {
            assert_eq!(marks, [note.clone()]);
        }
        note.object.review.resolved = n % 2 == 0;
        marks[0].object.review.resolved = note.object.review.resolved;
        let edited = annotations::export(&current, &marks)?;
        let update = signature_edit::incremental_update(&current, &edited)?;
        file_save::write(&path, &update, Some(file_save::fingerprint(&current)))?;
        let saved = fs::read(&path)?;
        assert!(saved.starts_with(&current), "revision {n} was rewritten");
        let reports = signing::verify(&saved, None)?;
        assert_eq!(reports.len(), 1);
        let sig = &reports[0];
        assert!(sig.crypto_valid && sig.digest_matches && sig.byte_range_valid);
        assert!(
            !sig.covers_current_file,
            "post-signing changes must remain visible"
        );
        assert_eq!(annotations::load(&Document::load_mem(&saved)?), marks);
        assert_eq!(navigation::outline(&saved)?[0].title, "Appendix");
        assert!(
            forms::fields(&saved)?
                .iter()
                .any(|f| f.name == "Code" && f.value == "AB-123")
        );
    }
    check_signature_in_poppler(&path, false)?;
    // Opt in to manual inspection in other readers. Only synthetic documents
    // leave the temporary directory, never the disposable signing identity.
    if let Some(dir) = std::env::var_os("ASHINA_REVIEW_OUTPUT") {
        let dir = Path::new(&dir);
        fs::create_dir_all(dir)?;
        file_save::write_new(&dir.join("signed.pdf"), &signed)?;
        file_save::write_new(&dir.join("reviewed.pdf"), &fs::read(&path)?)?;
    }
    Ok(())
}

fn four_stop_gradient() -> annotations::Gradient {
    use mypdf_milestone0::fill::GradientStop;
    annotations::Gradient {
        end: [0.9, 0.2, 0.1],
        angle: 75.,
        stops: vec![
            GradientStop {
                percent: 17,
                color: [1., 1., 0.],
            },
            GradientStop {
                percent: 66,
                color: [0., 1., 0.5],
            },
        ],
    }
}

#[test]
fn grouped_fills_and_multilingual_replies_survive_undo_and_repeated_saves() -> Result<()> {
    use annotations::{Annotation, FillPattern, Kind, Session, Style};
    use mypdf_milestone0::review::Reply;
    let bytes = original()?;
    let mut session = Session::new(bytes.clone().into(), vec![], true);
    let mut marks = vec![];
    for (i, pattern) in [FillPattern::Gradient, FillPattern::Crosshatch]
        .into_iter()
        .enumerate()
    {
        let x = 50. + 150. * i as f32;
        let mut a = Annotation::new(
            0,
            [x, 142., x + 96., 230.],
            Kind::Rectangle,
            Style {
                fill_pattern: pattern,
                fill: Some([0.2, 0.5, 0.75]),
                opacity: 0.65,
                ..Default::default()
            },
        );
        a.object.group = Some("a".repeat(32));
        a.rotate_by(15.);
        a.flip_horizontal();
        if i == 0 {
            a.style.gradient = Some(four_stop_gradient());
            a.object.review.author = "Öykü".into();
            a.object.review.created = 1700000000;
            a.object.review.replies.push(Reply {
                author: "李明".into(),
                created: 1700000300,
                text: "İnceleme · Пример · こんにちは · مراجعة".into(),
            });
        } else {
            a.style.hatch_spacing = Some(5.5);
        }
        marks.push(a);
    }
    session.commit(marks.clone())?;
    let mut changed = marks.clone();
    changed[0].style.gradient.as_mut().unwrap().stops[1].percent = 82;
    changed[1].style.hatch_spacing = Some(8.);
    session.commit(changed.clone())?;
    session.undo();
    assert_eq!(session.annotations, marks);
    session.redo();
    assert_eq!(session.annotations, changed);

    let temp = tempfile::tempdir()?;
    let saved = temp.path().join("test.pdf");
    let mut baseline = None;
    let mut count = None;
    for _ in 0..4 {
        let output = annotations::export(&session.source, &session.annotations)?;
        baseline = Some(file_save::write(&saved, &output, baseline)?);
        let reopened = fs::read(&saved)?;
        check_semantics(&reopened)?;
        let doc = Document::load_mem(&reopened)?;
        let reloaded = annotations::load(&doc);
        assert_eq!(reloaded, changed);
        assert_eq!(
            *count.get_or_insert(doc.objects.len()),
            doc.objects.len(),
            "stale appearances accumulated"
        );
        session = Session::new(reopened.into(), reloaded, true);
    }
    if std::env::var_os("ASHINA_CHECK_POPPLER").is_some() {
        let source = temp.path().join("source.pdf");
        let once = temp.path().join("once.pdf");
        fs::write(&source, &bytes)?;
        fs::write(&once, annotations::export(&bytes, &changed)?)?;
        assert!(render(&source, 2)? == render(&saved, 2)?);
        let first = render(&once, 1)?;
        assert!(first == render(&saved, 1)?);
        let before = render(&source, 1)?;
        for left in [50, 200] {
            let altered = (left..left + 96)
                .flat_map(|x| (142..230).map(move |y| (x, y)))
                .filter(|&(x, y)| before.get_pixel(x, y) != first.get_pixel(x, y))
                .count();
            assert!(altered > 500, "missing fill at {left}");
        }
    }
    Ok(())
}

// Both pages use the same streams, including an indirect Contents array.
// Treat page two as a control, not a second copy to be edited.
fn shared_content(ops: &[u8]) -> Result<Vec<u8>> {
    let mut doc = Document::load_mem(&original()?)?;
    let pages = doc.get_pages();
    let painting = doc.get_dictionary(pages[&1])?.get(b"Contents")?.clone();
    let extra = doc.add_object(Stream::new(dictionary! {}, ops.to_vec()));
    let array = doc.add_object(Object::Array(vec![painting, extra.into()]));
    for page in pages.values() {
        doc.get_dictionary_mut(*page)?.set("Contents", array);
    }
    content::serialize(&mut doc)
}

#[test]
fn native_edit_preserves_positioned_numbers_and_shared_streams() -> Result<()> {
    use mypdf_milestone0::{document, text_geometry};
    let bytes =
        shared_content(b"BT /F1 18 Tf 40 325 Td [-700 (1) -400 (234) -400] TJ (EUR) Tj ET")?;
    let before = text_geometry::runs(&bytes, 1)?;
    let edited = document::replace_run(&bytes, 1, "1234", "1235")?;
    let after = text_geometry::runs(&edited, 1)?;
    assert_eq!(after[1].text, "1235");
    assert_eq!(
        after[1].layout.as_ref().unwrap().origin,
        before[1].layout.as_ref().unwrap().origin
    );
    assert_eq!(after[2].rect, before[2].rect, "the currency label moved");
    assert_eq!(document::text_runs(&edited, 2)?[1].text, "1234");
    check_semantics(&edited)?;
    Ok(())
}

#[test]
fn native_edit_keeps_indent_when_the_word_length_changes() -> Result<()> {
    use mypdf_milestone0::{document, text_geometry};
    let source = shared_content(
        b"BT /F1 18 Tf 40 325 Td [-500 (Ne) 60 (w) -125] TJ 0 -32 Td (Fixed) Tj ET",
    )?;
    let original = text_geometry::runs(&source, 1)?;
    let mut saved = source;
    for (before, after) in [("New", "Confirmed"), ("Confirmed", "OK")] {
        saved = document::replace_run(&saved, 1, before, after)?;
        let runs = text_geometry::runs(&saved, 1)?;
        assert_eq!(runs[1].text, after);
        assert_eq!(
            runs[1].layout.as_ref().unwrap().origin,
            original[1].layout.as_ref().unwrap().origin
        );
        assert_eq!(runs[2].rect, original[2].rect);
        let doc = Document::load_mem(&saved)?;
        let ops = doc.get_and_decode_page_content(doc.get_pages()[&1])?;
        let parts = ops.operations[runs[1].operator_index].operands[0].as_array()?;
        assert_eq!(parts.first().unwrap().as_i64()?, -500);
        assert_eq!(parts.last().unwrap().as_i64()?, -125);
        assert_eq!(document::text_runs(&saved, 2)?[1].text, "New");
    }
    Ok(())
}

#[test]
fn native_edit_keeps_inline_art_and_reopens_in_independent_reader() -> Result<()> {
    use mypdf_milestone0::document;
    for image in [
        &b"BI /W 2 /H 1 /CS /RGB /BPC 8 ID\n\x20\xff\x01\x02\x03\x04\nEI"[..],
        b"BI /W 2 /H 1 /CS /RGB /BPC 8 /F /AHx ID\n20ff01020304>\nEI",
        b"BI /W 4 /H 1 /CS /G /BPC 8 /F [/A85] ID\nz~>\nEI",
        b"BI /W 8 /H 1 /IM true ID\r\n\x00\nEI",
    ] {
        let ops = [
            &b"q 75 0 0 40 260 260 cm "[..],
            image,
            b" Q\nBT /F1 18 Tf 40 325 Td (Status A) Tj ET",
        ]
        .concat();
        let source = shared_content(&ops)?;
        let edited = document::replace_run(&source, 1, "Status A", "Status B")?;
        let saved = annotations::export(&edited, &[])?;
        assert_eq!(document::text_runs(&saved, 1)?[1].text, "Status B");
        assert_eq!(document::text_runs(&saved, 2)?[1].text, "Status A");
        check_semantics(&saved)?;
        if std::env::var_os("ASHINA_CHECK_POPPLER").is_some() {
            let dir = tempfile::tempdir()?;
            let original = dir.path().join("original.pdf");
            let output = dir.path().join("edited.pdf");
            fs::write(&original, &source)?;
            fs::write(&output, &saved)?;
            let before = render(&original, 1)?;
            let after = render(&output, 1)?;
            assert_eq!(before.dimensions(), after.dimensions());
            assert_ne!(before.get_pixel(270, 218).0, [255; 3]);
            let mut changes = 0;
            for (x, y, pixel) in before.enumerate_pixels() {
                if after.get_pixel(x, y) != pixel {
                    assert!(
                        (88..125).contains(&x) && (155..185).contains(&y),
                        "changed outside edit at {x},{y} on {:?}",
                        String::from_utf8_lossy(image)
                    );
                    changes += 1;
                }
            }
            assert!(changes > 0);
            assert_eq!(render(&original, 2)?.as_raw(), render(&output, 2)?.as_raw());
        }
    }
    Ok(())
}

proptest::proptest! {
    #[test]
    fn inline_pixels_survive_content_round_trip(
        pixels in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..256),
        lead in proptest::sample::select(vec![0, 9, 10, 12, 13, 32, 255u8]),
        separator in proptest::sample::select(vec![" ", "\n", "\r\n"]),
    ) {
        use lopdf::content::Content;
        // An apparent end marker inside the samples must not truncate a row.
        let samples = [&[lead][..], &pixels, b" EI "].concat();
        let header = format!("q BI /W {} /H 1 /BPC 8 /CS /G ID{separator}", samples.len());
        let bytes = [header.as_bytes(), &samples, b"\nEI Q"].concat();
        let encoded = Content::decode_strict(&bytes).unwrap().encode().unwrap();
        let ops = Content::decode_strict(&encoded).unwrap().operations;
        proptest::prop_assert_eq!(ops.len(), 3);
        proptest::prop_assert_eq!(&ops[1].operands[0].as_stream().unwrap().content, &samples);
        proptest::prop_assert_eq!(&ops[2].operator, "Q");
    }
}

#[test]
fn native_edit_refuses_to_discard_unparsed_page_tail() -> Result<()> {
    let source =
        shared_content(b"BT /F1 18 Tf 40 325 Td (Status A) Tj ET\n[broken\n0 0 55 55 re f")?;
    assert!(mypdf_milestone0::document::replace_run(&source, 1, "Status A", "Status B").is_err());
    assert!(content::add_text(&source, 1, "new", EDIT, 14., [0.; 3]).is_err());
    Ok(())
}

#[test]
fn native_edit_protects_neighboring_words_and_clipping_paths() -> Result<()> {
    use mypdf_milestone0::document;
    let parts = shared_content(b"BT /F1 18 Tf 40 325 Td (item) Tj 0.2 g ( price) Tj ET")?;
    let error = document::replace_run(&parts, 1, "item", "expanded description").unwrap_err();
    assert!(error.to_string().contains("complete line"), "{error}");
    let mask = shared_content(b"q BT /F1 18 Tf 40 325 Td 7 Tr (mask) Tj ET 0 0 250 350 re f Q")?;
    assert!(document::replace_run(&mask, 1, "mask", "change").is_err());
    let safe =
        shared_content(b"q BT 7 Tr ET Q BT /F1 18 Tf 40 325 Td (item) Tj 0 -20 Td (price) Tj ET")?;
    document::replace_run(&safe, 1, "item", "expanded description")?;
    Ok(())
}

#[test]
fn native_edit_stops_when_a_stream_would_be_skipped() -> Result<()> {
    use mypdf_milestone0::document;
    let original = shared_content(b"BT /F1 18 Tf 40 325 Td (Source) Tj ET")?;
    for broken in [
        Object::Reference((999, 0)),
        Object::Integer(13),
        Object::Array(vec![]),
    ] {
        let mut doc = Document::load_mem(&original)?;
        let contents = doc
            .get_dictionary(doc.get_pages()[&1])?
            .get(b"Contents")?
            .as_reference()?;
        doc.get_object_mut(contents)?.as_array_mut()?.push(broken);
        let input = content::serialize(&mut doc)?;
        assert!(document::replace_run(&input, 1, "Source", "Updated").is_err());
    }
    let inline =
        shared_content(b"BT /F1 18 Tf 40 325 Td (Source) Tj ET BI /F /Unknown ID opaque EI Q")?;
    assert!(document::replace_run(&inline, 1, "Source", "Updated").is_err());
    Ok(())
}
