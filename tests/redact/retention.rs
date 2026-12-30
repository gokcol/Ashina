//! A black rectangle on screen is not sufficient. Reopen the actual PDF and
//! inspect decoded objects, including those reachable only by indirect refs.
use super::*;
use mypdf_milestone0::pages;

fn images(pdf: &[u8]) -> Vec<Vec<u8>> {
    let doc = Document::load_mem(pdf).unwrap();
    doc.objects
        .values()
        .filter_map(|o| {
            let s = o.as_stream().ok()?;
            (s.dict.get(b"Subtype").ok()?.as_name().ok()? == b"Image")
                .then(|| s.get_plain_content().unwrap())
        })
        .collect()
}

fn source() -> Vec<u8> {
    document::fixture(&document::default_font().unwrap()).unwrap()
}

fn inherit(doc: &mut Document) {
    let ids = doc.get_pages();
    let pages = doc
        .get_dictionary(ids[&1])
        .unwrap()
        .get(b"Parent")
        .unwrap()
        .as_reference()
        .unwrap();
    for page in ids.into_values() {
        let resources = doc
            .get_dictionary_mut(page)
            .unwrap()
            .remove(b"Resources")
            .unwrap();
        doc.get_dictionary_mut(pages)
            .unwrap()
            .set("Resources", resources);
    }
}

#[test]
fn replaced_pixels_are_absent_from_single_shared_and_inherited_resources() {
    let sample = source();
    let original = images(&sample).remove(0);
    assert_eq!(original.len(), 48);
    let mut doc = content::editable(&sample).unwrap();
    let second = doc.get_pages()[&2];
    doc.get_dictionary_mut(second).unwrap().remove(b"Contents");
    let shared = content::serialize(&mut doc).unwrap();
    inherit(&mut doc);
    let inherited = content::serialize(&mut doc).unwrap();
    for pdf in [pages::extract(&sample, &[0]).unwrap(), shared, inherited] {
        let [x, y, r, b] = content::images(&pdf, 1).unwrap()[0].rect;
        for edge in [(x + r) / 2., r + 2.] {
            for method in [Method::Precise, Method::Flatten] {
                let area = Area {
                    page: 0,
                    rect: [x - 2., y - 2., edge, b + 2.],
                };
                let (result, report) = redact::apply(
                    &pdf,
                    &[area],
                    &Options {
                        method,
                        ..Default::default()
                    },
                )
                .unwrap();
                assert!(!report.shared_content);
                assert_eq!(pixel(&result, 0, [x + 5., y + 5.]), [0; 3]);
                assert!(
                    !images(&result).contains(&original),
                    "{method:?}, edge {edge}"
                );
            }
        }
    }
}

#[test]
fn intentional_reuse_is_reported_and_the_unmarked_page_still_renders() {
    let mut doc = content::editable(&source()).unwrap();
    inherit(&mut doc);
    let original = content::serialize(&mut doc).unwrap();
    let before = viewer::render_page(&original, 1, 1.).unwrap();
    let area = Area {
        page: 0,
        rect: content::images(&original, 1).unwrap()[0].rect,
    };
    for method in [Method::Precise, Method::Flatten] {
        let (saved, report) = redact::apply(
            &original,
            &[area],
            &Options {
                method,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(report.shared_content);
        assert_eq!(viewer::render_page(&saved, 1, 1.).unwrap(), before);
        let area2 = Area {
            page: 1,
            rect: content::images(&original, 2).unwrap()[0].rect,
        };
        let (both, report) = redact::apply(
            &original,
            &[area, area2],
            &Options {
                method,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(!report.shared_content);
        assert!(!images(&both).contains(&images(&original)[0]));
    }
}

#[test]
fn deleting_replacing_or_adjusting_a_private_image_drops_the_old_source() {
    let pdf = pages::extract(&source(), &[0]).unwrap();
    let image = content::images(&pdf, 1).unwrap().remove(0);
    let original = images(&pdf).remove(0);
    let png = content::image_png(&pdf, 1, image.index).unwrap();
    let mut raster = content::decode_image(&png).unwrap();
    raster.get_pixel_mut(0, 0)[0] = 128;
    let mut bytes = std::io::Cursor::new(vec![]);
    raster
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    let replacement = bytes.into_inner();
    for change in [
        content::ImageEdit::Delete,
        content::ImageEdit::Replace(replacement.clone()),
        content::ImageEdit::Appearance {
            original: image.name.clone(),
            replacement: "AshinaImTest".into(),
            png: Some(replacement),
        },
    ] {
        let saved = content::edit_image(&pdf, 1, image.index, &change).unwrap();
        assert!(!images(&saved).contains(&original));
    }
}

fn with_text(commands: &[u8]) -> Document {
    let mut doc = content::editable(&convert::blank(500., 500.).unwrap()).unwrap();
    let font =
        doc.add_object(dictionary! {"Type"=>"Font", "Subtype"=>"Type1", "BaseFont"=>"Helvetica"});
    let stream = doc.add_object(Stream::new(dictionary! {}, commands.to_vec()));
    let page = doc.get_dictionary_mut(doc.get_pages()[&1]).unwrap();
    page.set("Contents", stream);
    page.set("Resources", dictionary! {"Font"=>dictionary!{"F"=>font}});
    doc
}

const BOX: Area = Area {
    page: 0,
    rect: [15., 160., 300., 220.],
};

#[test]
fn glyph_widths_and_kerning_become_one_gap_without_moving_kept_text() {
    let mut doc =
        with_text(b"BT /F 16 Tf 30 300 Td [(Before ) (Sam) -10 (p) 25 (le) ( After)] TJ ET");
    let bytes = content::serialize(&mut doc).unwrap();
    let rect = find(&bytes, 0, "Sample").1.unwrap();
    let (saved, report) =
        redact::apply(&bytes, &[Area { page: 0, rect }], &Options::default()).unwrap();
    assert_eq!(report.glyphs, 6);
    assert!(close(
        find(&saved, 0, "After").1.unwrap(),
        find(&bytes, 0, "After").1.unwrap()
    ));
    let doc = content::editable(&saved).unwrap();
    let ops = doc
        .get_and_decode_page_content(doc.get_pages()[&1])
        .unwrap();
    let tj = ops
        .operations
        .iter()
        .find(|op| op.operator == "TJ")
        .unwrap();
    let parts = tj.operands[0].as_array().unwrap();
    assert_eq!(parts.len(), 3, "{parts:?}");
    assert!(parts[1].as_float().is_ok());
}

#[test]
fn inline_links_are_removed_even_without_an_indirect_annotation() {
    let mut doc = with_text(b"");
    let link = dictionary! {"Type"=>"Annot", "Subtype"=>"Link",
    "Rect"=>vec![30.into(),300.into(),130.into(),320.into()],
    "A"=>dictionary!{"S"=>"URI", "URI"=>Object::string_literal("mailto:sample@example.org")}};
    doc.get_dictionary_mut(doc.get_pages()[&1])
        .unwrap()
        .set("Annots", vec![link.into()]);
    let pdf = content::serialize(&mut doc).unwrap();
    for method in [Method::Precise, Method::Flatten] {
        let (saved, report) = redact::apply(
            &pdf,
            &[BOX],
            &Options {
                method,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(report.annotations, 1);
        assert!(!String::from_utf8_lossy(&saved).contains("sample@example.org"));
    }
}

#[test]
fn indirect_field_arrays_and_related_annotations_do_not_pin_removed_values() {
    let mut doc = with_text(b"");
    let rect: Vec<Object> = vec![30.into(), 300.into(), 130.into(), 320.into()];
    let outside: Vec<Object> = vec![30.into(), 20.into(), 130.into(), 40.into()];
    let field = doc.new_object_id();
    let widget = doc.add_object(
        dictionary! {"Type"=>"Annot","Subtype"=>"Widget","Parent"=>field, "Rect"=>rect.clone()},
    );
    let kids = doc.add_object(vec![widget.into()]);
    doc.set_object(field,dictionary!{"T"=>Object::string_literal("Field"),
                   "FT"=>"Tx","Kids"=>kids,"V"=>Object::string_literal("SampleValue"),"DV"=>Object::string_literal("SampleDefault")});
    let note = doc.add_object(dictionary! {"Type"=>"Annot","Subtype"=>"Text","Rect"=>rect,
    "Contents"=>Object::string_literal("SampleNote")});
    let popup = doc.add_object(
        dictionary! {"Type"=>"Annot", "Subtype"=>"Popup","Parent"=>note,"Rect"=>outside.clone()},
    );
    let reply = doc.add_object(
        dictionary! {"Type"=>"Annot","Subtype"=>"Text","Rect"=>outside,
        "IRT"=>note, "Contents"=>Object::string_literal("KeptReply")},
    );
    let fields = doc.add_object(vec![field.into()]);
    doc.catalog_mut()
        .unwrap()
        .set("AcroForm", dictionary! {"Fields"=>fields});
    doc.get_dictionary_mut(doc.get_pages()[&1]).unwrap().set(
        "Annots",
        vec![widget.into(), note.into(), popup.into(), reply.into()],
    );
    let source = content::serialize(&mut doc).unwrap();
    for method in [Method::Precise, Method::Flatten] {
        let (saved, _) = redact::apply(
            &source,
            &[BOX],
            &Options {
                method,
                ..Default::default()
            },
        )
        .unwrap();
        let doc = content::editable(&saved).unwrap();
        for id in [field, widget, popup, note] {
            assert!(!doc.objects.contains_key(&id));
        }
        assert!(
            doc.get_object(fields)
                .unwrap()
                .as_array()
                .unwrap()
                .is_empty()
        );
        assert!(!doc.get_dictionary(reply).unwrap().has(b"IRT"));
        let plain = String::from_utf8_lossy(&saved);
        assert!(plain.contains("KeptReply"));
        assert!(!plain.contains("Sample"));
    }
}

#[test]
fn redacted_accessibility_strings_and_page_previews_do_not_survive() {
    let mut doc = with_text(b"/Span << /ActualText (LogicalCopy) /MCID 0 >> BDC BT /F 16 Tf 30 300 Td (Sample) Tj ET EMC");
    let id = doc.get_pages()[&1];
    let element = doc.add_object(dictionary!{"Type"=>"StructElem", "S"=>"P", "Pg"=>id,
        "ActualText"=>Object::string_literal("LogicalCopy"),"Alt"=>Object::string_literal("AlternateCopy"),
        "E"=>Object::string_literal("ExpandedCopy"), "K"=>0});
    doc.catalog_mut().unwrap().set(
        "StructTreeRoot",
        dictionary! {"Type"=>"StructTreeRoot","K"=>element},
    );
    let thumb = doc.add_object(Stream::new(dictionary! {}, b"ThumbnailCopy".to_vec()));
    let page = doc.get_dictionary_mut(id).unwrap();
    page.set("Thumb", thumb);
    page.set(
        "PieceInfo",
        dictionary! {"Example"=>dictionary!{"Private"=>Object::string_literal("PieceCopy")}},
    );
    let source = content::serialize(&mut doc).unwrap();
    for method in [Method::Precise, Method::Flatten] {
        let (saved, _) = redact::apply(
            &source,
            &[BOX],
            &Options {
                method,
                ..Default::default()
            },
        )
        .unwrap();
        let doc = content::editable(&saved).unwrap();
        assert!(!doc.objects.contains_key(&thumb));
        assert!(!String::from_utf8_lossy(&saved).contains("Copy"));
        assert!(!String::from_utf8_lossy(&doc.get_page_content(id)).contains("LogicalCopy"));
        assert!(find(&saved, 0, "Sample").1.is_none());
    }
}

#[test]
fn paths_optional_layers_and_empty_marks_never_claim_precise_removal() {
    for (commands, layer) in [
        ("", false),
        ("15 290 m 240 320 l S", false),
        (
            "15 290 m 240 320 l S BT /F 16 Tf 30 300 Td (Sample) Tj ET",
            false,
        ),
        ("BT /F 16 Tf 30 300 Td (Sample) Tj ET", true),
    ] {
        let mut doc = with_text(commands.as_bytes());
        if layer {
            doc.catalog_mut()
                .unwrap()
                .set("OCProperties", dictionary! {});
        }
        let source = content::serialize(&mut doc).unwrap();
        let error = redact::apply(&source, &[BOX], &Options::default()).unwrap_err();
        assert!(error.to_string().contains("Flatten"), "{error:#}");
    }
}

#[test]
fn separate_text_commands_do_not_disclose_individual_gaps() {
    let mut doc = with_text(
        b"BT /F 16 Tf 30 300 Td (Before ) Tj (S) Tj (a) Tj (m) Tj (p) Tj (le) Tj ( After) Tj ET",
    );
    let pdf = content::serialize(&mut doc).unwrap();
    let rect = find(&pdf, 0, "Sample").1.unwrap();
    let (saved, _) = redact::apply(&pdf, &[Area { page: 0, rect }], &Options::default()).unwrap();
    let doc = content::editable(&saved).unwrap();
    let ops = doc
        .get_and_decode_page_content(doc.get_pages()[&1])
        .unwrap();
    let mut replacements = ops.operations.iter().filter(|op| op.operator == "TJ");
    let parts = replacements.next().unwrap().operands[0].as_array().unwrap();
    assert_eq!(parts.len(), 1);
    assert!(parts[0].as_float().is_ok());
    assert!(replacements.next().is_none());
    assert!(close(
        find(&saved, 0, "After").1.unwrap(),
        find(&pdf, 0, "After").1.unwrap()
    ));
}

#[test]
fn inherited_named_descriptions_are_scrubbed_at_the_source() {
    let mut doc = with_text(b"/Span /Name BDC BT /F 16 Tf 30 300 Td (Sample) Tj ET EMC");
    let property = doc
        .add_object(dictionary! {"ActualText"=>Object::string_literal("LogicalSample"),"MCID"=>0});
    let props = doc.add_object(dictionary! {"Name"=>property});
    let page = doc.get_pages()[&1];
    let mut res = content::resources(&doc, page).unwrap();
    res.set("Properties", props);
    let resources = doc.add_object(res);
    doc.get_dictionary_mut(page)
        .unwrap()
        .set("Resources", resources);
    inherit(&mut doc);
    let pdf = content::serialize(&mut doc).unwrap();
    for method in [Method::Precise, Method::Flatten] {
        let (saved, _) = redact::apply(
            &pdf,
            &[BOX],
            &Options {
                method,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(!String::from_utf8_lossy(&saved).contains("LogicalSample"));
    }
}
