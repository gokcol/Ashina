use super::*;
use anyhow::{Context, Result, ensure};
use mypdf_milestone0::{clipboard_text, text_geometry, viewer};

fn inspect(bytes: &[u8], expected: &str) -> Result<InlineText> {
    let runs = text_geometry::runs(bytes, 1)?;
    let items = context::run_candidates((1, 0, 0), &runs);
    let item = items.first().context("no selectable text")?;
    let line = line_at(
        item.clone(),
        &items,
        PageSize {
            width: 595.,
            height: 842.,
        },
    );
    let pdf =
        hayro::hayro_syntax::Pdf::new(bytes.to_vec()).map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let page = viewer::extract_page(
        &pdf.pages()[0],
        &hayro::hayro_interpret::InterpreterCache::new(),
    );
    ensure!(
        line.text == expected && page.text == expected,
        "expected {expected:?}, editor {:?}, viewer {:?}, runs {:?}",
        line.text,
        page.text,
        items
            .iter()
            .map(|i| (&i.original, &i.geometry))
            .collect::<Vec<_>>()
    );
    ensure!(!line.changed(), "selecting text dirtied the original");
    let hits = page.find(expected, 0);
    ensure!(
        hits.len() == 1 && !hits[0].rects.is_empty(),
        "search failed"
    );
    if expected.starts_with("رقم ") && expected.ends_with(" ABC") {
        let arabic = page.find("رقم", 0);
        let latin = page.find("ABC", 0);
        ensure!(
            arabic[0].rects[0][0] > latin[0].rects[0][0],
            "search highlights are reversed"
        );
    }
    ensure!(
        clipboard_text::from_page(&page, 0..page.text.len())
            .context("copy failed")?
            .text
            == expected,
        "clipboard mismatch"
    );
    ensure!(
        page.glyphs
            .windows(2)
            .all(|pair| pair[0].range.end <= pair[1].range.start),
        "invalid glyph offsets"
    );
    Ok(line)
}

fn edit(bytes: &[u8], old: &str, new: &str) -> Result<Vec<u8>> {
    let line = inspect(bytes, old)?;
    let saved = match line.target {
        InlineTarget::Block(b) => text_block::replace(
            bytes,
            1,
            &block_replacement(*b, new.into(), line.rect, line.size, line.color),
        )?,
        InlineTarget::Run(i) => document::replace_text_object(
            bytes,
            1,
            document::text_runs(bytes, 1)?[i].operator_index,
            old,
            new,
        )?,
        _ => anyhow::bail!("unexpected annotation"),
    };
    inspect(&saved, new)?;
    Ok(saved)
}

#[test]
#[ignore = "set ASHINA_TEXT_CORPUS to a directory of independent one-line PDF samples and cases.json"]
fn external_corpus() -> Result<()> {
    let dir = std::path::PathBuf::from(std::env::var("ASHINA_TEXT_CORPUS")?);
    let cases: std::collections::BTreeMap<String, [String; 2]> =
        serde_json::from_slice(&std::fs::read(dir.join("cases.json"))?)?;
    let mut failures = Vec::new();
    let out = tempfile::tempdir()?;
    for (name, [old, new]) in cases {
        ensure!(name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
        let bytes = std::fs::read(dir.join(format!("{name}.pdf")))?;
        match edit(&bytes, &old, &new) {
            Ok(bytes) => {
                eprintln!("{name} OK");
                let file = out.path().join(format!("{name}.pdf"));
                std::fs::write(&file, &bytes)?;
                if let Some(root) = std::env::var_os("ASHINA_TEXT_OUTPUT") {
                    let target = std::path::PathBuf::from(root).join(format!("{name}.pdf"));
                    std::fs::File::create_new(&target)
                        .and_then(|mut f| std::io::Write::write_all(&mut f, &bytes))?;
                }
                inspect(&std::fs::read(file)?, &new)?;
            }
            Err(e) => {
                eprintln!("{name} FAILED {e:#}");
                failures.push(name);
            }
        }
    }
    ensure!(failures.is_empty(), "{failures:?}");
    Ok(())
}

use crate::desktop::test_config as config;

fn printed(text: &str) -> Result<Vec<u8>> {
    content::add_text(
        &convert::blank(595., 842.)?,
        1,
        text,
        [55., 70., 480., 90.],
        18.,
        [0.; 3],
    )
}

#[test]
fn vertically_offset_arabic_marks_stay_on_their_line() {
    // Some Windows fonts paint these marks separately, with the two
    // origins further apart than the normal baseline tolerance.
    let actual: std::sync::Arc<str> = "رَقْم 123".into();
    let items: Vec<_> = [
        ("123", 55., 85., 88.),
        (" م", 85., 96., 88.),
        ("\u{652}", 96.5, 96.5, 85.),
        ("ق", 96., 101., 88.),
        ("\u{64e}", 103.6, 103.6, 90.6),
        ("ر", 101., 110., 88.),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (text, x, end, y))| InlineText {
        key: (1, 0, 0),
        target: InlineTarget::Run(i),
        geometry: Some(document::RunLayout {
            vertical: false,
            actual_text: Some(actual.clone()),
            text: text.into(),
            origin: [x, y],
            end: [end, y],
            direction: [1., 0.],
            space_width: 5.,
        }),
        original: text.into(),
        text: text.into(),
        rect: [x, y - 15., end, y + 3.],
        size: 18.,
        color: [0.; 3],
        font: "Arial".into(),
        focus: true,
    })
    .collect();
    let page = PageSize {
        width: 595.,
        height: 842.,
    };
    for item in &items {
        let line = line_at(item.clone(), &items, page);
        assert_eq!(line.text, &*actual);
        assert!(!line.changed());
        let InlineTarget::Block(block) = line.target else {
            panic!("expected line")
        };
        assert_eq!(block.layout.len(), 1);
        assert_eq!(block.selection.runs.len(), items.len());
    }
    let mut other = items[4].clone();
    other.geometry.as_mut().unwrap().actual_text = Some(actual.as_ref().into());
    assert!(!same_text_baseline(&items[2], &other));
}

#[test]
fn partial_edits_survive_two_saves_and_keep_only_current_actual_text() -> Result<()> {
    for (old, new) in [
        ("رقم 123 ABC", "رقم 456 ABC"),
        ("שלום עולם", "שלום עולם!"),
        ("تقرير جديد", "تقرير جديد!"),
        ("ABC رقم 123", "ABC رقم 456"),
        ("سلام 123", "سلام 456"),
        ("رقم 123 ABC", "رقم 888 ABC"),
        ("رَقْم 123", "رَقْم 456"),
        ("שלום (123)", "שלום (456)"),
    ] {
        let saved = edit(&printed(old)?, old, new)?;
        let saved = edit(&saved, new, old)?;
        let doc = lopdf::Document::load_mem(&saved)?;
        let ops = doc
            .get_and_decode_page_content(doc.get_pages()[&1])?
            .operations;
        let descriptions: Vec<_> = ops
            .iter()
            .filter_map(|op| op.operands.get(1)?.as_dict().ok()?.get(b"ActualText").ok())
            .collect();
        assert_eq!(
            descriptions,
            vec![&mypdf_milestone0::annotations::text_string(old)]
        );
    }
    Ok(())
}

#[test]
fn changing_digits_preserves_rtl_style_ownership() -> Result<()> {
    let old = "رقم 123 ABC";
    let red = [1., 0., 0.];
    let blue = [0., 0., 1.];
    let spans = vec![
        mypdf_milestone0::rich_text::Span {
            range: 0.."رقم".len(),
            font: None,
            size: 18.,
            color: red,
        },
        mypdf_milestone0::rich_text::Span {
            range: "رقم".len()..old.len(),
            font: None,
            size: 18.,
            color: blue,
        },
    ];
    let data = mypdf_milestone0::rich_text::add(
        &convert::blank(595., 842.)?,
        1,
        old,
        [50., 80., 450., 80.],
        &spans,
    )?;
    let updated = edit(&data, old, "رقم 456 ABC")?;
    let line = inspect(&updated, "رقم 456 ABC")?;
    let InlineTarget::Block(b) = line.target else {
        anyhow::bail!("expected block")
    };
    for (s, color) in [("رقم", red), ("456", blue), ("ABC", blue)] {
        let offset = line.text.find(s).unwrap();
        assert_eq!(
            b.spans
                .iter()
                .find(|s| s.range.contains(&offset))
                .unwrap()
                .color,
            color
        );
    }
    Ok(())
}

proptest::proptest! {
    #![proptest_config(config::cases(12))]
    #[test]
    fn edit_and_copy_mixed_script_identifiers(prefix in proptest::sample::select(vec!["رقم","דו״ח","تقرير","מספר"]), n in 100u32..899) {
        let old=format!("{prefix} {n} ABC");
        let new=format!("{prefix} {} ABC",n+1);
        let original=printed(&old).unwrap();
        let saved=edit(&original,&old,&new).unwrap();
        proptest::prop_assert_ne!(&original,&saved);
        inspect(&original,&old).unwrap();
    }
}

// Independent of Ashina's writer. These standard Type 0 fonts carry no
// embedded font or ToUnicode stream, only a named Unicode CMap.
fn cid_page(name: &str, collection: &str, encoding: &str, text: &str) -> Result<Vec<u8>> {
    use lopdf::{Document, Object, Stream, dictionary};
    let mut doc = Document::load_mem(&convert::blank(595., 842.)?)?;
    let id = doc.get_pages()[&1];
    let cid=doc.add_object(dictionary!{
        "Type"=>"Font","Subtype"=>"CIDFontType0","BaseFont"=>name,
        "CIDSystemInfo"=>dictionary!{"Registry"=>Object::string_literal("Adobe"),"Ordering"=>Object::string_literal(collection),"Supplement"=>0},
        "DW"=>1000,
    });
    let font = doc.add_object(dictionary! {
        "Type"=>"Font","Subtype"=>"Type0","BaseFont"=>name,
        "DescendantFonts"=>vec![cid.into()],"Encoding"=>encoding,
    });
    let chunks = text
        .encode_utf16()
        .map(|c| format!("<{c:04X}>"))
        .collect::<Vec<_>>()
        .join(" -15 ");
    let stream = doc.add_object(Stream::new(
        dictionary! {},
        format!("BT /CJK 18 Tf 90 740 Td [{chunks}] TJ ET").into_bytes(),
    ));
    let page = doc.get_dictionary_mut(id)?;
    page.set("Resources", dictionary! {"Font"=>dictionary!{"CJK"=>font}});
    page.set("Contents", stream);
    let mut data = vec![];
    doc.save_to(&mut data)?;
    Ok(data)
}

#[test]
fn vertical_cjk_preserves_tj_adjustments_and_refuses_unrepresentable_edits() -> Result<()> {
    let bytes = cid_page("HeiseiMin-W3", "Japan1", "UniJIS-UCS2-V", "東京支店")?;
    let data = edit(&bytes, "東京支店", "大阪支店")?;
    let doc = lopdf::Document::load_mem(&data)?;
    let ops = doc
        .get_and_decode_page_content(doc.get_pages()[&1])?
        .operations;
    let args = ops.iter().find(|op| op.operator == "TJ").unwrap().operands[0].as_array()?;
    assert_eq!(args.len(), 7);
    assert_eq!(args[0].as_str()?, [0x59, 0x27]);
    assert!(
        args.iter()
            .skip(1)
            .step_by(2)
            .all(|v| v.as_i64().ok() == Some(-15))
    );
    let rect = text_geometry::runs(&data, 1)?[0].rect.unwrap();
    assert!(rect[3] - rect[1] > 2. * (rect[2] - rect[0]));
    for bad in ["東京", "😀京支店", "\u{fffd}京支店"] {
        assert!(document::replace_run(&bytes, 1, "東京支店", bad).is_err());
    }
    inspect(&bytes, "東京支店")?;
    Ok(())
}

#[test]
fn unicode_cid_maps_preserve_their_orientation() -> Result<()> {
    for (name, collection, map, old, new) in [
        ("HeiseiMin-W3", "Japan1", "UniJIS", "東京支店", "大阪支店"),
        (
            "HYSMyeongJo-Medium",
            "Korea1",
            "UniKS",
            "서울지점",
            "부산지점",
        ),
        ("STSong-Light", "GB1", "UniGB", "北京报告", "上海报告"),
        ("MSung-Light", "CNS1", "UniCNS", "臺北報告", "上海報告"),
    ] {
        for encoding in ["UCS2", "UTF16"] {
            for dir in ["H", "V"] {
                let cmap = format!("{map}-{encoding}-{dir}");
                let bytes = cid_page(name, collection, &cmap, old)?;
                let run = text_geometry::runs(&bytes, 1)?.remove(0);
                ensure!(
                    run.layout
                        .as_ref()
                        .is_some_and(|r| r.vertical == (dir == "V")),
                    "{cmap} failed"
                );
                let output =
                    document::replace_run(&bytes, 1, old, new).with_context(|| cmap.clone())?;
                inspect(&output, new).with_context(|| cmap.clone())?;
                let after = text_geometry::runs(&output, 1)?.remove(0);
                let before = run.layout.unwrap();
                let after = after.layout.unwrap();
                assert_eq!(after.origin, before.origin, "{cmap}");
                assert_eq!(after.end, before.end, "lost TJ spacing in {cmap}");
            }
        }
    }
    Ok(())
}

proptest::proptest! {
    #![proptest_config(config::cases(8))]
    #[test]
    fn existing_vertical_identifiers_are_still_searchable(
        old in "[東京大阪京都支店]{2,9}",
        first in proptest::sample::select(vec!['東','京','都','大','阪'])
    ){
        let new=format!("{first}{}",&old['東'.len_utf8()..]);
        let pdf=cid_page("HeiseiMin-W3","Japan1","UniJIS-UCS2-V",&old).unwrap();
        let saved=edit(&pdf,&old,&new).unwrap();
        let reloaded=inspect(&saved,&new).unwrap();
        proptest::prop_assert!(reloaded.geometry.unwrap().vertical);
    }
}

#[test]
fn existing_text_input_commits_then_undo_and_redo_restore_exact_bytes() -> Result<()> {
    for (source, old, new) in [
        (printed("رقم 123 ABC")?, "رقم 123 ABC", "رقم 456 ABC"),
        (printed("שלום עולם")?, "שלום עולם", "שלום חבר"),
        #[cfg(target_os = "macos")]
        (printed("東京支店")?, "東京支店", "大阪支店"),
        #[cfg(target_os = "macos")]
        (
            cid_page("HeiseiMin-W3", "Japan1", "UniJIS-UCS2-H", "東京支店")?,
            "東京支店",
            "大阪支店",
        ),
        (
            cid_page("HeiseiMin-W3", "Japan1", "UniJIS-UCS2-V", "東京支店")?,
            "東京支店",
            "大阪支店",
        ),
    ] {
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.open_memory(PathBuf::from("Multilingual.pdf"), source.clone(), &ctx);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while app.tabs[0].session.is_none() {
            app.events(&ctx);
            ensure!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let mut draft = inspect(&source, old)?;
        draft.key = (
            app.tabs[0].id,
            app.tabs[0].session.as_ref().unwrap().revision(),
            0,
        );
        let original_runs = text_geometry::runs(&source, 1)?;
        app.content.inspection = Some(Inspection {
            key: draft.key,
            text: Ok(original_runs.clone()),
            images: Ok(vec![]),
            fields: Ok(vec![]),
            designed: Ok(vec![]),
            guides: Default::default(),
        });
        app.content.existing = Some(draft);
        let frame = |app: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(900., 1200.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        overlay(
                            &mut app.content,
                            editing::Mode::Edit,
                            &app.tabs[0],
                            ui,
                            0,
                            Rect::from_min_size(pos2(20., 20.), vec2(595., 842.) * 1.25),
                            1.25,
                        );
                    });
                },
            )
        };
        let first = frame(&mut app, vec![]);
        let _ = frame(&mut app, vec![]);
        assert!(
            first
                .textures_delta
                .set
                .iter()
                .any(|(id, _)| matches!(id,egui::TextureId::Managed(n) if *n!=0)),
            "missing script preview for {old}"
        );
        let _ = frame(
            &mut app,
            vec![
                egui::Event::Key {
                    key: egui::Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::COMMAND,
                },
                egui::Event::Text(new.into()),
            ],
        );
        assert_eq!(app.content.existing.as_ref().unwrap().text, new);
        app.finish_existing_text(&ctx);
        while app.content.busy {
            app.content_events(&ctx);
            ensure!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        ensure!(app.content.existing.is_none(), "{:?}", app.status);
        let saved = app.tabs[0].session.as_ref().unwrap().source.clone();
        inspect(&saved, new)?;
        if original_runs[0].font == "CJK" {
            let after = text_geometry::runs(&saved, 1)?;
            assert_eq!(after.len(), 1, "the original operator should be reused");
            assert_eq!(after[0].font, original_runs[0].font);
            let a = original_runs[0].layout.as_ref().unwrap();
            let b = after[0].layout.as_ref().unwrap();
            assert_eq!((a.origin, a.end), (b.origin, b.end));
        }
        app.editor_undo(false);
        assert_eq!(
            app.tabs[0].session.as_ref().unwrap().source.as_ref(),
            source.as_slice()
        );
        app.editor_undo(true);
        assert_eq!(
            app.tabs[0].session.as_ref().unwrap().source.as_ref(),
            saved.as_ref()
        );
    }
    Ok(())
}

#[test]
fn partial_actual_text_edits_and_unsafe_controls_are_rejected() -> Result<()> {
    let source = printed("رقم 123 ABC")?;
    let runs = document::text_runs(&source, 1)?;
    assert!(runs.len() > 1);
    let one = &runs[0];
    let error = document::replace_text_object(&source, 1, one.operator_index, &one.text, "456")
        .unwrap_err();
    assert!(error.to_string().contains("complete line"));
    let safe = printed("Simple")?;
    for bad in ["\u{202e}123", "x\u{fffd}", "\u{2069}"] {
        assert!(document::replace_run(&safe, 1, "Simple", bad).is_err());
    }
    inspect(&source, "رقم 123 ABC")?;
    Ok(())
}

#[test]
fn saved_multilingual_edit_survives_an_independent_metadata_rewrite() -> Result<()> {
    use mypdf_milestone0::{file_save, properties};
    let tmp = tempfile::tempdir()?;
    let cases = [
        (printed("رَقْم 123")?, "رَقْم 123", "رَقْم 546"),
        (printed("שלום (123)")?, "שלום (123)", "שלום (546)"),
        (printed("رقم 123 ABC")?, "رقم 123 ABC", "رقم 546 ABC"),
        #[cfg(target_os = "macos")]
        (
            cid_page("HeiseiMin-W3", "Japan1", "UniJIS-UCS2-V", "東京支店")?,
            "東京支店",
            "大阪支店",
        ),
    ];
    for (i, (original, old, new)) in cases.into_iter().enumerate() {
        let changed = edit(&original, old, new)?;
        let file = tmp.path().join(format!("roundtrip-{i}.pdf"));
        let stamp = file_save::write(&file, &changed, None)?;
        let reopened = std::fs::read(&file)?;
        let mut metadata = properties::read(&reopened)?.metadata;
        metadata.fields[0] = "Round trip".into();
        file_save::write(
            &file,
            &properties::update(&reopened, &metadata)?,
            Some(stamp),
        )?;
        let final_bytes = std::fs::read(&file)?;
        inspect(&final_bytes, new)?;
        let render = |b: &[u8]| viewer::render_page(b, 0, 1.);
        let actual = render(&final_bytes)?;
        ensure!(render(&original)? != actual, "Edit disappeared: {new}");
        ensure!(
            render(&changed)? == actual,
            "Rendering changed after saving: {new}"
        );
    }
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
fn vertical_kana_marks_share_a_cell_after_shaping() -> Result<()> {
    let text = "か\u{3099}東京";
    let spans = [mypdf_milestone0::rich_text::Span {
        range: 0..text.len(),
        font: None,
        size: 20.,
        color: [0.; 3],
    }];
    let preview = mypdf_milestone0::unicode_text::preview::line(text, &spans, true, 1.)?;
    assert_eq!(
        preview.cells,
        vec![(0..2, [0., 20.]), (2..3, [20., 40.]), (3..4, [40., 60.])]
    );
    Ok(())
}
