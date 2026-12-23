use mypdf_milestone0::{
    convert, document,
    rich_text::{self, LineLayout, Span},
    text_block::{self, Replacement, Selection},
    text_geometry, text_style,
};

fn row(start: usize, left: f32, baseline: f32) -> LineLayout {
    LineLayout {
        start,
        left,
        baseline,
    }
}

fn close(a: f32, b: f32) {
    assert!((a - b).abs() < 0.1, "{a} != {b}");
}

#[test]
fn long_multilingual_edits_preserve_style_offsets_across_byte_length_changes() {
    let before = "İß文שس".repeat(800);
    let spans: Vec<_> = before
        .char_indices()
        .enumerate()
        .map(|(n, (i, c))| Span {
            range: i..i + c.len_utf8(),
            font: None,
            size: 10. + (n % 7) as f32,
            color: [0.; 3],
        })
        .collect();
    for (start, end, replacement) in [
        (0, 50, "簡単"),
        (1301, 2707, "عربي\nGökçöl"),
        (2003, 2003, "e\u{301}"),
        (25, 3031, ""),
        (4000, 4000, "字"),
    ] {
        let mut after = before.clone();
        let offset = |i: usize| spans.get(i).map_or(before.len(), |s| s.range.start);
        after.replace_range(offset(start)..offset(end), replacement);
        let edited = rich_text::edited(&before, &after, &spans);
        let expected = spans[..start]
            .iter()
            .map(|s| s.size)
            .chain(
                replacement
                    .chars()
                    .map(|_| spans[start.min(spans.len() - 1)].size),
            )
            .chain(spans[end..].iter().map(|s| s.size));
        let mut cursor = 0;
        let mut actual = vec![];
        for span in edited {
            assert_eq!(span.range.start, cursor);
            cursor = span.range.end;
            actual.extend(after[span.range].chars().map(|_| span.size));
        }
        assert_eq!(cursor, after.len());
        assert!(expected.eq(actual));
    }
}

#[test]
fn positioned_replacement_keeps_indents_gaps_and_mixed_styles_after_reopen() {
    let regular = &text_style::fonts()[0];
    let bold = text_style::fonts()
        .iter()
        .find(|font| font.family == regular.family && font.bold && !font.italic)
        .unwrap();
    let text = "Lead BOLD\nIndented\nFinal";
    let spans = vec![
        Span {
            range: 0..5,
            font: Some(regular.path.clone()),
            size: 16.,
            color: [0.; 3],
        },
        Span {
            range: 5..9,
            font: Some(bold.path.clone()),
            size: 22.,
            color: [0.7, 0.1, 0.2],
        },
        Span {
            range: 9..text.len(),
            font: Some(regular.path.clone()),
            size: 16.,
            color: [0.; 3],
        },
    ];
    let layout = vec![row(0, 0., 18.), row(10, 28., 61.), row(19, 10., 107.)];
    let rect = [40., 80., 460., 150.];
    let source = rich_text::add_positioned(
        &convert::blank(595., 842.).unwrap(),
        1,
        text,
        rect,
        &spans,
        &layout,
    )
    .unwrap();
    let before = text_geometry::runs(&source, 1).unwrap();
    let edited = "Lead STRONG\nIndented\nFinal";
    let replacement = Replacement {
        selection: Selection {
            runs: before
                .iter()
                .enumerate()
                .map(|(i, run)| (i, run.text.clone()))
                .collect(),
            annotations: vec![],
        },
        spans: rich_text::edited(text, edited, &spans),
        layout: rich_text::edited_layout(text, edited, &layout, 20.8),
        text: edited.into(),
        rect,
        size: 16.,
        color: [0.; 3],
        format: Default::default(),
    };
    let output = text_block::replace(&source, 1, &replacement).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preserved-layout.pdf");
    lopdf::Document::load_mem(&output)
        .unwrap()
        .save(&path)
        .unwrap();
    let reopened = std::fs::read(path).unwrap();
    let runs = text_geometry::runs(&reopened, 1).unwrap();
    let find = |text| runs.iter().find(|run| run.text == text).unwrap();
    let lead = find("Lead ");
    let strong = find("STRONG");
    let indented = find("Indented");
    let final_line = find("Final");
    close(lead.layout.as_ref().unwrap().origin[1], 98.);
    close(strong.layout.as_ref().unwrap().origin[1], 98.);
    close(strong.size, 22.);
    assert!(strong.base_font.to_ascii_lowercase().contains("bold"));
    close(strong.color[0], 0.7);
    for (run, x, y) in [(indented, 68., 141.), (final_line, 50., 187.)] {
        let origin = run.layout.as_ref().unwrap().origin;
        close(origin[0], x);
        close(origin[1], y);
        let original = before.iter().find(|old| old.text == run.text).unwrap();
        for (a, b) in original.rect.unwrap().into_iter().zip(run.rect.unwrap()) {
            close(a, b);
        }
    }
    assert!(
        !document::text_runs(&reopened, 1)
            .unwrap()
            .iter()
            .any(|r| r.text == "BOLD")
    );
}

#[test]
fn positioned_soft_wraps_keep_indent_and_shift_following_original_baselines() {
    let text = "Alpha beta gamma delta epsilon zeta eta theta\nTail";
    let spans = vec![Span {
        range: 0..text.len(),
        font: None,
        size: 14.,
        color: [0.; 3],
    }];
    let layout = vec![
        row(0, 20., 18.),
        row(text.find('\n').unwrap() + 1, 40., 80.),
    ];
    let measured = rich_text::required_positioned_height(text, 150., &spans, &layout).unwrap();
    assert!(measured > 85.);
    let output = rich_text::add_positioned(
        &convert::blank(595., 842.).unwrap(),
        1,
        text,
        [40., 60., 150., measured],
        &spans,
        &layout,
    )
    .unwrap();
    let runs = text_geometry::runs(&output, 1).unwrap();
    let tail = runs.iter().find(|run| run.text == "Tail").unwrap();
    let wrapped: Vec<_> = runs
        .iter()
        .filter(|run| run.text != "Tail" && !run.text.is_empty())
        .collect();
    assert!(wrapped.len() > 1);
    for (index, run) in wrapped.iter().enumerate() {
        let origin = run.layout.as_ref().unwrap().origin;
        close(origin[0], 60.);
        close(origin[1], 78. + index as f32 * 18.2);
    }
    let tail_origin = tail.layout.as_ref().unwrap().origin;
    close(tail_origin[0], 80.);
    close(measured, tail_origin[1] - 60. + 14. * 0.3);
    close(tail_origin[1], 140. + (wrapped.len() - 1) as f32 * 18.2);
    assert!(
        rich_text::add_positioned(
            &convert::blank(595., 842.).unwrap(),
            1,
            text,
            [40., 60., 150., 85.],
            &spans,
            &layout,
        )
        .is_err(),
        "extra wrapped rows must not silently exceed the block"
    );
}

#[test]
fn line_layout_remapping_handles_unicode_insertions_and_deleted_breaks() {
    let before = "İlk\nİkinci\nSon";
    let layout = vec![row(0, 0., 16.), row(5, 24., 48.), row(13, 8., 91.)];
    let same_lines = "İlk düzenleme\nİkinci\nSon";
    let mapped = rich_text::edited_layout(before, same_lines, &layout, 24.);
    assert_eq!(
        mapped
            .iter()
            .map(|line| (line.left, line.baseline))
            .collect::<Vec<_>>(),
        vec![(0., 16.), (24., 48.), (8., 91.)]
    );
    assert_eq!(
        mapped.iter().map(|line| line.start).collect::<Vec<_>>(),
        vec![
            0,
            same_lines.find("İkinci").unwrap(),
            same_lines.find("Son").unwrap()
        ]
    );
    let inserted = "İlk\nYeni\nİkinci\nSon";
    let mapped = rich_text::edited_layout(before, inserted, &layout, 24.);
    assert_eq!(
        mapped,
        vec![
            row(0, 0., 16.),
            row(5, 0., 40.),
            row(10, 24., 72.),
            row(18, 8., 115.)
        ]
    );
    let restored = rich_text::edited_layout(inserted, before, &mapped, 24.);
    assert_eq!(restored, layout);
    assert_eq!(
        rich_text::edited_layout(before, "", &layout, 24.),
        vec![layout[0]]
    );
    assert!(rich_text::edited_layout(before, inserted, &[], 24.).is_empty());
}

#[test]
fn positioned_output_rejects_stale_or_non_finite_line_origins() {
    let text = "One\nTwo";
    let spans = vec![Span {
        range: 0..text.len(),
        font: None,
        size: 14.,
        color: [0.; 3],
    }];
    let blank = convert::blank(595., 842.).unwrap();
    for layout in [
        vec![row(0, 0., 14.)],
        vec![row(0, 0., 14.), row(3, 0., 38.)],
        vec![row(0, 0., 14.), row(4, f32::NAN, 38.)],
        vec![row(0, 0., 14.), row(4, 0., 10.)],
    ] {
        assert!(
            rich_text::add_positioned(&blank, 1, text, [40., 60., 150., 80.], &spans, &layout)
                .is_err()
        );
    }
}

#[test]
fn replacing_first_word_of_original_line_keeps_its_origin() {
    let source = "Lead\n東京 12\nTail";
    let lines = [
        row(0, 0., 15.),
        row(5, 37., 64.),
        row(source.find("Tail").unwrap(), 10., 110.),
    ];
    for new in [
        "Lead\n京都 12\nTail",
        "Lead\nX東京 12\nTail",
        "Lead\n 12\nTail",
    ] {
        let mapped = rich_text::edited_layout(source, new, &lines, 18.);
        assert_eq!(mapped[1], lines[1]);
        assert_eq!(mapped[2], row(new.find("Tail").unwrap(), 10., 110.));
    }
}

#[test]
fn a_color_change_inside_a_word_never_creates_a_line_break() {
    use mypdf_milestone0::unicode_text::{Preferred, Writer};
    let text = "Extra ordinary";
    let mut font = Writer::new(&Preferred::File(document::default_font().unwrap())).unwrap();
    let w = font.measure("Extra ord", 16.).unwrap() + 0.5;
    let spans = [
        Span {
            range: 0..9,
            font: None,
            size: 16.,
            color: [0.; 3],
        },
        Span {
            range: 9..text.len(),
            font: None,
            size: 16.,
            color: [1., 0., 0.],
        },
    ];
    let output = rich_text::add(
        &convert::blank(300., 400.).unwrap(),
        1,
        text,
        [20., 20., w, 120.],
        &spans,
    )
    .unwrap();
    let runs = text_geometry::runs(&output, 1).unwrap();
    let y = |label: &str| {
        runs.iter()
            .find(|r| r.text == label)
            .unwrap()
            .layout
            .as_ref()
            .unwrap()
            .origin[1]
    };
    close(y("ord"), y("inary"));
    assert!(y("ord") > y("Extra "));
}

#[test]
fn subset_names_and_font_substitutions_keep_weight_slant_and_family() {
    let face = |name| &text_style::fonts()[text_style::pdf_face_index(name).unwrap()];
    for (name, equivalent) in [
        ("ABDXYZ+Cambria-BoldItalic", "TimesNewRomanPS-BoldItalicMT"),
        ("ESXHOP+Consolas-Bold", "Courier-Bold"),
        ("HDFOOO+DejaVuSansMono-BoldOblique", "Courier-BoldOblique"),
        ("HelveticaNeue-DemiOblique", "Arial-BoldItalicMT"),
        ("NotoSerif-Black", "Times-Bold"),
    ] {
        let chosen = face(name);
        assert_eq!(chosen.ui_name(), face(equivalent).ui_name());
        assert!(chosen.bold);
    }
    assert!(face("HelveticaNeue-DemiOblique").italic);
    assert_ne!(face("Consolas").family, face("Helvetica").family);
    assert_ne!(face("Cambria").family, face("Helvetica").family);
}

#[test]
fn live_multilingual_rows_match_exported_baselines_across_soft_and_hard_breaks() {
    use mypdf_milestone0::unicode_text::preview;
    let text = "رقم 123 رقم 456 رقم 789 رقم 321\n\nשלום עולם\n最後";
    let text = if cfg!(target_os = "macos") {
        text
    } else {
        text.trim_end_matches("最後")
    };
    let spans = [Span {
        range: 0..text.len(),
        font: None,
        size: 17.,
        color: [0.1, 0.2, 0.4],
    }];
    let lines = [
        row(0, 12., 21.),
        row(text.find('\n').unwrap() + 1, 4., 51.),
        row(text.find("שלום").unwrap(), 17., 79.),
        row(text.rfind('\n').unwrap() + 1, 0., 123.),
    ];
    let rows = preview::block(text, &spans, 128., text_style::Alignment::Left, &lines, 2.).unwrap();
    assert!(rows.len() > 4);
    let mut indices = vec![];
    for r in &rows {
        if let Some(p) = &r.preview {
            assert!(p.image.data().iter().any(|b| *b != 0));
            for (range, _) in &p.cells {
                indices.extend(r.start + range.start..r.start + range.end);
            }
        }
    }
    let expected = text
        .chars()
        .enumerate()
        .filter(|(_, c)| *c != '\n')
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    assert_eq!(indices, expected);
    let pdf = rich_text::add_positioned(
        &convert::blank(300., 500.).unwrap(),
        1,
        text,
        [24., 30., 128., 360.],
        &spans,
        &lines,
    )
    .unwrap();
    let runs = text_geometry::runs(&pdf, 1).unwrap();
    for row in rows.iter().filter(|r| r.preview.is_some()) {
        assert!(
            runs.iter()
                .filter_map(|r| r.layout.as_ref())
                .any(|g| (g.origin[1] - 30. - row.baseline).abs() < 0.1),
            "missing saved row at {}",
            row.baseline
        );
    }
}

#[test]
fn exact_width_word_and_a_space_preserve_the_logical_break() {
    use mypdf_milestone0::unicode_text::{Preferred, Writer, preview};
    let text = "Exact fit";
    let size = 18.;
    let mut writer = Writer::new(&Preferred::File(document::default_font().unwrap())).unwrap();
    let width = writer.measure("Exact", size).unwrap();
    let spans = [Span {
        range: 0..text.len(),
        font: None,
        size,
        color: [0.; 3],
    }];
    let height = rich_text::required_height(text, width, &spans).unwrap();
    close(height, size * 2.6);
    let rows = preview::block(text, &spans, width, text_style::Alignment::Left, &[], 2.).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1].start, "Exact ".len());
    let saved = rich_text::add(
        &convert::blank(595., 842.).unwrap(),
        1,
        text,
        [40., 60., width, height],
        &spans,
    )
    .unwrap();
    let runs = text_geometry::runs(&saved, 1).unwrap();
    assert_eq!(
        runs.iter().map(|r| r.text.as_str()).collect::<String>(),
        text
    );
}

#[test]
fn draft_widths_match_fresh_layout_after_resizing_restyling_and_fallback() {
    use mypdf_milestone0::unicode_text::WordWidths;
    let mut cache = WordWidths::default();
    let mut samples = vec![
        "First office Café 2026",
        "İstanbul\nFirst office",
        "مرحباً First שלום",
        "office\t12\n\nlast",
    ];
    if cfg!(target_os = "macos") {
        samples.push("First 日本語 你好 First office");
    }
    for text in samples {
        let mut span = Span {
            range: 0..text.len(),
            size: 14.,
            font: None,
            color: [0.; 3],
        };
        for (width, size) in [(180., 14.), (65., 11.3), (110., 15.5), (65., 9.)] {
            span.size = size;
            let styles = std::slice::from_ref(&span);
            let expected = rich_text::measure_positioned(text, width, styles, &[], None).unwrap();
            let cached =
                rich_text::measure_positioned(text, width, styles, &[], Some(&mut cache)).unwrap();
            assert_eq!(cached, expected);
        }
    }
    let word = "office ";
    for face in text_style::fonts()
        .iter()
        .filter(|f| f.family.to_lowercase().contains("arial"))
        .take(6)
    {
        let span = Span {
            range: 0..word.len(),
            size: 18.,
            font: Some(face.path.clone()),
            color: [0.; 3],
        };
        let styles = std::slice::from_ref(&span);
        assert_eq!(
            rich_text::measure_positioned(word, 51., styles, &[], Some(&mut cache)).unwrap(),
            rich_text::measure_positioned(word, 51., styles, &[], None).unwrap()
        );
    }
}

#[test]
fn large_draft_still_matches_the_writer_after_the_width_cache_fills() {
    let mut cache = mypdf_milestone0::unicode_text::WordWidths::default();
    let mut text = (0..750).map(|i| format!("token{i} ")).collect::<String>();
    text.push_str(&"xyz".repeat(70));
    for (width, size) in [(355., 12.), (111., 11.), (378., 9.5)] {
        let styles = [Span {
            range: 0..text.len(),
            size,
            font: None,
            color: [0.; 3],
        }];
        let fresh = rich_text::measure_positioned(&text, width, &styles, &[], None).unwrap();
        let draft =
            rich_text::measure_positioned(&text, width, &styles, &[], Some(&mut cache)).unwrap();
        assert_eq!(fresh, draft);
        text.push('x');
    }
}

#[test]
#[ignore = "opt-in paragraph measurement timings, use --release --nocapture"]
fn paragraph_edit_measurements() {
    use mypdf_milestone0::unicode_text::WordWidths;
    let text = (0..30)
        .map(|n| format!("Section {n} includes text, figures and tables. "))
        .collect::<String>();
    let samples = [text.clone(), format!("{text}x")];
    let mut cache = WordWidths::default();
    let mut times = [vec![], vec![]];
    for i in 0..200 {
        let text = &samples[i % 2];
        let span = Span {
            range: 0..text.len(),
            size: 12.,
            font: None,
            color: [0.; 3],
        };
        let width = 355. + (i % 40) as f32;
        let mut previous = None;
        for mode in [i % 2, 1 - i % 2] {
            let begin = std::time::Instant::now();
            let m = rich_text::measure_positioned(
                text,
                width,
                std::slice::from_ref(&span),
                &[],
                (mode == 1).then_some(&mut cache),
            )
            .unwrap();
            times[mode].push(begin.elapsed().as_micros());
            if let Some(before) = previous {
                assert_eq!(m, before);
            }
            previous = Some(m);
        }
    }
    for (name, mut t) in ["fresh", "draft"].into_iter().zip(times) {
        t.sort_unstable();
        println!("{name} samples=200 p50_us={} p95_us={}", t[99], t[189]);
    }
}
