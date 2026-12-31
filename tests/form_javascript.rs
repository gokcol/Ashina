//! Whole-document tests for the restricted JavaScript field event pipeline.
use lopdf::{Document, Object, ObjectId, Stream, dictionary};
use mypdf_milestone0::{
    content, convert,
    form_data::{self, DataFormat},
    form_design::{self, FieldType, Properties},
    forms, viewer,
};

fn action(code: &str) -> Object {
    dictionary! {"S"=>"JavaScript","JS"=>Object::string_literal(code)}.into()
}

fn fields(names: &[&str]) -> (Document, Vec<ObjectId>) {
    let mut bytes = convert::blank(595., 842.).unwrap();
    let mut ids = vec![];
    for (i, name) in names.iter().enumerate() {
        let y = 50. + i as f32 * 36.;
        let (next, id) = form_design::add(
            &bytes,
            0,
            [45., y, 310., y + 26.],
            FieldType::Text,
            &Properties::new(FieldType::Text, name),
        )
        .unwrap();
        ids.push(id);
        bytes = next;
    }
    (Document::load_mem(&bytes).unwrap(), ids)
}

fn value(bytes: &[u8], name: &str) -> String {
    forms::fields(bytes)
        .unwrap()
        .into_iter()
        .find(|f| f.name == name)
        .unwrap()
        .value
}

fn order(doc: &mut Document, ids: &[ObjectId]) {
    let form = doc
        .catalog()
        .unwrap()
        .get(b"AcroForm")
        .unwrap()
        .as_reference()
        .unwrap();
    doc.get_dictionary_mut(form).unwrap().set(
        "CO",
        ids.iter()
            .copied()
            .map(Object::Reference)
            .collect::<Vec<_>>(),
    );
}

fn appearance(bytes: &[u8], id: ObjectId) -> Vec<u8> {
    let doc = Document::load_mem(bytes).unwrap();
    let normal = doc
        .get_dictionary(id)
        .unwrap()
        .get(b"AP")
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"N")
        .unwrap();
    doc.dereference(normal)
        .unwrap()
        .1
        .as_stream()
        .unwrap()
        .get_plain_content()
        .unwrap()
}

#[test]
fn invoice_keeps_rate_codes_and_labels_through_restyling_and_recalculation() -> anyhow::Result<()> {
    // Some PDF producers store field names, option pairs and even the two
    // strings in a pair in separate indirect objects. The human-readable
    // label belongs on the widget, the numeric export code in the formula.
    let (mut doc, ids) = fields(&["Hours", "Rate", "Total"]);
    let [hours, rate, total] = ids[..] else {
        unreachable!()
    };
    let name = doc.add_object(Object::string_literal("Rate"));
    let code = doc.add_object(Object::string_literal("125"));
    let label = doc.add_object(Object::string_literal("Weekend"));
    let weekend = doc.add_object(Object::Array(vec![code.into(), label.into()]));
    let choices = doc.add_object(Object::Array(vec![
        Object::Array(vec![
            Object::string_literal("75"),
            Object::string_literal("Weekday"),
        ]),
        weekend.into(),
    ]));
    let r = doc.get_dictionary_mut(rate)?;
    r.set("T", name);
    r.set("FT", "Ch");
    r.set("Ff", 1 << 17);
    r.set("Opt", choices);
    r.set("DV", Object::string_literal("75"));
    r.set("V", Object::string_literal("75"));
    r.set(
        "AA",
        dictionary! {"F"=>action("event.value = event.value + ' rate';")},
    );
    doc.get_dictionary_mut(total)?.set(
        "AA",
        dictionary! {
            "C"=>action("AFSimple_Calculate('PRD', new Array('Hours', 'Rate'));"),
            "F"=>action("AFNumber_Format(2,0,0,0,'$',true);")
        },
    );
    let original = content::serialize(&mut doc)?;
    let (filled, report) =
        form_data::import(&original, b"Rate,Hours\nWeekend,8\n", DataFormat::Csv)?;
    assert_eq!(report.filled, 2, "{report:?}");
    assert_eq!(value(&filled, "Rate"), "125");
    assert_eq!(value(&filled, "Total"), "1000");
    let mut style = form_design::describe(&filled)?
        .into_iter()
        .find(|f| f.id == rate)
        .unwrap()
        .properties;
    assert_eq!(style.options, ["Weekday", "Weekend"]);
    assert_eq!(style.default_value, "Weekday");
    style.tooltip = "Applicable hourly rate".into();
    let restyled = form_design::update(&filled, rate, rate, &style)?;
    assert_eq!(appearance(&restyled, rate), appearance(&filled, rate));
    let reopened = Document::load_mem(&restyled)?;
    assert_eq!(
        reopened.get_dictionary(rate)?.get(b"Opt")?.as_reference()?,
        choices
    );

    style.options.swap(0, 1);
    let reordered = form_design::update(&restyled, rate, rate, &style)?;
    let edited = forms::fill(&reordered, hours, "6")?;
    assert_eq!(value(&edited, "Rate"), "125");
    assert_eq!(value(&edited, "Total"), "750");
    let reopened = Document::load_mem(&edited)?;
    let selected = reopened.get_dictionary(rate)?.get(b"I")?.as_array()?;
    assert_eq!(selected, &[Object::Integer(0)]);
    let (flat, _) = form_design::flatten(&edited)?;
    let pdf = hayro::hayro_syntax::Pdf::new(flat).unwrap();
    let text = viewer::extract_page(
        &pdf.pages()[0],
        &hayro::hayro_interpret::InterpreterCache::new(),
    )
    .text;
    assert!(
        text.contains("Weekend rate") && text.contains("$750.00"),
        "{text}"
    );
    let (cleared, _) = form_design::clear(&edited)?;
    assert_eq!(value(&cleared, "Rate"), "75");
    assert_eq!(value(&cleared, "Total"), "0");
    assert_eq!(value(&forms::fill(&cleared, hours, "4")?, "Total"), "300");
    Ok(())
}

#[test]
fn ordered_invoice_keeps_raw_values_and_formats_widget_appearances() {
    // Object order is deliberately different from the calculation order.
    let (mut doc, ids) = fields(&["Quantity", "Cost", "Grand", "Tax", "Subtotal"]);
    let [qty, cost, grand, tax, subtotal] = ids[..] else {
        unreachable!()
    };
    doc.get_dictionary_mut(qty).unwrap().set(
        "AA",
        dictionary! {
            "V"=>action("AFRange_Validate(true, 1, true, 100);")
        },
    );
    doc.get_dictionary_mut(cost).unwrap().set(
        "AA",
        dictionary! {
            "K"=>action(r#"AFNumber_Keystroke(2,0,0,0,"",true);"#),
            "F"=>action(r#"AFNumber_Format(2,0,0,0,"$",true);"#),
        },
    );
    let mut stream = Stream::new(
        dictionary! {},
        br#"// quantity times unit price
        var q = this.getField("Quantity");
        var price = Number(getField('Cost').value);
        event.value = q.value * price;"#
            .to_vec(),
    );
    stream.compress().unwrap();
    let script = doc.add_object(stream);
    let indirect = doc.add_object(dictionary! {"S"=>"JavaScript","JS"=>script});
    let actions = doc.add_object(dictionary! {"C"=>indirect});
    doc.get_dictionary_mut(subtotal).unwrap().set("AA", actions);
    doc.get_dictionary_mut(tax).unwrap().set(
        "AA",
        dictionary! {
            "C"=>action(r#"event.value = Math.round(this.getField('Subtotal').value * 20) / 100;"#)
        },
    );
    let d = doc.get_dictionary_mut(grand).unwrap();
    d.set("Ff", 1);
    d.set(
        "AA",
        dictionary! {
            "C"=>action(r#"AFSimple_Calculate("SUM", new Array("Subtotal","Tax"));"#),
            "F"=>action(r#"AFNumber_Format(2, 0, 0, 0, "$", true);"#)
        },
    );
    order(&mut doc, &[subtotal, tax, grand, grand]);
    let blank = content::serialize(&mut doc).unwrap();
    assert_eq!(value(&blank, "Grand"), "");
    assert!(forms::fill(&blank, qty, "0").is_err());
    assert!(forms::fill(&blank, qty, "101").is_err());
    assert!(forms::fill(&blank, cost, "oops").is_err());
    let pdf = forms::fill(&blank, qty, "3").unwrap();
    let pdf = forms::fill(&pdf, cost, "1,250.00").unwrap();
    assert_eq!(value(&pdf, "Cost"), "1250");
    assert_eq!(value(&pdf, "Subtotal"), "3750");
    assert_eq!(value(&pdf, "Tax"), "750");
    assert_eq!(value(&pdf, "Grand"), "4500");
    let reopened = Document::load_mem(&pdf).unwrap();
    let programs: Vec<_> = reopened
        .objects
        .values()
        .filter_map(|obj| {
            obj.as_dict()
                .ok()?
                .get(b"FontFile2")
                .ok()?
                .as_reference()
                .ok()
        })
        .collect();
    assert_eq!(programs.len(), 5);
    assert!(programs.iter().all(|id| *id == programs[0]));
    assert!(forms::fill(&pdf, grand, "0").is_err());
    assert!(forms::fill(&pdf, subtotal, "0").is_err());
    let (mut reference, reference_ids) = fields(&["Amount"]);
    let expected = forms::fill(
        &content::serialize(&mut reference).unwrap(),
        reference_ids[0],
        "$4,500.00",
    )
    .unwrap();
    assert_eq!(
        appearance(&pdf, grand),
        appearance(&expected, reference_ids[0])
    );
    let csv = String::from_utf8(form_data::export(&pdf, DataFormat::Csv, "invoice.pdf").unwrap())
        .unwrap();
    assert!(csv.contains("4500") && !csv.contains('$'));
    // Moving and resizing a field rebuilds its appearance. It should
    // continue to display currency, not the underlying raw number.
    let rect = [65., 300., 355., 331.];
    let moved = form_design::place(&pdf, grand, rect).unwrap();
    let moved_reference = form_design::place(&expected, reference_ids[0], rect).unwrap();
    assert_eq!(value(&moved, "Grand"), "4500");
    assert_eq!(
        appearance(&moved, grand),
        appearance(&moved_reference, reference_ids[0])
    );
    let updated = forms::fill(&pdf, qty, "4").unwrap();
    assert_eq!(value(&updated, "Grand"), "6000");
    assert_ne!(appearance(&updated, grand), appearance(&pdf, grand));
    let (flat, _) = form_design::flatten(&updated).unwrap();
    assert!(forms::fields(&flat).unwrap().is_empty());
    assert!(
        viewer::render_page(&flat, 0, 1.)
            .unwrap()
            .1
            .iter()
            .any(|c| *c < 128)
    );
    let (cleared, _) = form_design::clear(&updated).unwrap();
    assert_eq!(value(&cleared, "Grand"), "0");
    assert_eq!(form_design::clear(&cleared).unwrap().1, 0);
}

#[test]
fn validation_allows_only_matching_codes_and_script_text_is_data() {
    let (mut doc, ids) = fields(&["Code", "Echo"]);
    let validate = "if (!/^[A-Z]{2}-[0-9]{3}$/i.test(event.value)) {app.alert('Invalid code');event.rc=false;} else { event.value = event.value.toUpperCase(); }";
    doc.get_dictionary_mut(ids[0])
        .unwrap()
        .set("AA", dictionary! {"V"=>action(validate)});
    doc.get_dictionary_mut(ids[1]).unwrap().set("AA",dictionary!{"C"=>action("event.value = event.source.valueAsString + ' / ' + event.target.name;")});
    let bytes = content::serialize(&mut doc).unwrap();
    for input in ["A-000", "TT-222x", "000", "AB-111; app.alert()"] {
        let e = forms::fill(&bytes, ids[0], input).unwrap_err();
        assert!(format!("{e:#}").contains("rejected"), "{e:#}");
    }
    let filled = forms::fill(&bytes, ids[0], "tr-035").unwrap();
    assert_eq!(value(&filled, "Code"), "TR-035");
    assert_eq!(value(&filled, "Echo"), "TR-035 / Echo");
}

#[test]
fn unsupported_or_over_budget_programs_cannot_apply_or_modify_other_fields() {
    let (template, ids) = fields(&["Code", "Other"]);
    for code in [
        "while(true){}",
        "for(;;){}",
        "eval('1')",
        "this.getField('Other').value = 'altered';",
        "if(false){app.launchURL('https://invalid.example');}",
        "fetch('x')",
        "this.submitForm('x');",
        "event.value.constructor('return this')()",
        "event.value = this.getField('Other')['value'];",
        "event.value = new Function('return 2')()",
        "event.value = /(?=test)/.test('test');",
        "event.value = event.value.repeat(100000);",
        "event.value = process.env.HOME;",
        &format!("event.value={}1{};", "(".repeat(100), ")".repeat(100)),
        &"a".repeat(8200),
        &";".repeat(1100),
    ] {
        let mut doc = template.clone();
        doc.get_dictionary_mut(ids[0])
            .unwrap()
            .set("AA", dictionary! {"V"=>action(code)});
        let bytes = content::serialize(&mut doc).unwrap();
        assert!(forms::fields(&bytes).unwrap()[0].reason.is_some(), "{code}");
        assert!(forms::fill(&bytes, ids[0], "X").is_err(), "{code}");
        assert_eq!(
            value(&forms::fill(&bytes, ids[1], "OK").unwrap(), "Other"),
            "OK"
        );
    }
}

#[test]
fn failed_calculations_or_formats_never_return_a_partial_edit() {
    let (base, ids) = fields(&["Input", "Total"]);
    for code in [
        "event.value=1/0;",
        "event.value=this.getField('Missing').value;",
        "event.value=NaN;",
        "event.value=app.openDoc('x');",
        "event.value = this.getField('Input').valueAsString + this.getField('Input').valueAsString;",
    ] {
        let mut doc = base.clone();
        doc.get_dictionary_mut(ids[1])
            .unwrap()
            .set("AA", dictionary! {"C"=>action(code)});
        let bytes = content::serialize(&mut doc).unwrap();
        assert!(
            forms::fill(&bytes, ids[0], &"a".repeat(4097)).is_err(),
            "{code}"
        );
        assert_eq!(value(&bytes, "Input"), "");
    }
    let mut doc = base;
    doc.get_dictionary_mut(ids[0]).unwrap().set(
        "AA",
        dictionary! {"F"=>action("event.value=Number(event.value).toFixed(500);")},
    );
    assert!(forms::fill(&content::serialize(&mut doc).unwrap(), ids[0], "3").is_err());
}

#[test]
fn document_scripts_are_inert_and_protected_fields_are_never_exposed() {
    let (mut doc, ids) = fields(&["Public", "Private", "Copy"]);
    doc.catalog_mut().unwrap().set(
        "OpenAction",
        action("this.getField('Public').value='changed';"),
    );
    doc.get_dictionary_mut(ids[1]).unwrap().set("Ff", 1 << 13);
    doc.get_dictionary_mut(ids[1])
        .unwrap()
        .set("V", Object::string_literal("secret"));
    doc.get_dictionary_mut(ids[2]).unwrap().set("AA",dictionary!{"C"=>action("event.value = this.getField('Private') === null ? 'hidden' : 'exposed';")});
    let pdf = content::serialize(&mut doc).unwrap();
    let new = forms::fill(&pdf, ids[0], "ok").unwrap();
    assert_eq!(value(&new, "Public"), "ok");
    assert_eq!(value(&new, "Copy"), "hidden");
    assert_eq!(value(&new, "Private"), "secret");
}

#[test]
fn chained_actions_large_streams_and_unexpected_triggers_are_blocked() {
    let (mut doc, ids) = fields(&["Bad", "Large", "OnFocus"]);
    let mut chained = action("event.rc=true;");
    chained
        .as_dict_mut()
        .unwrap()
        .set("Next", action("event.rc=false;"));
    doc.get_dictionary_mut(ids[0])
        .unwrap()
        .set("AA", dictionary! {"V"=>chained});
    let mut stream = Stream::new(dictionary! {}, vec![b' '; 100_000]);
    stream.compress().unwrap();
    let js = doc.add_object(stream);
    doc.get_dictionary_mut(ids[1]).unwrap().set(
        "AA",
        dictionary! {"F"=>dictionary!{"S"=>"JavaScript","JS"=>js}},
    );
    doc.get_dictionary_mut(ids[2])
        .unwrap()
        .set("AA", dictionary! {"Fo"=>action("event.value=42;")});
    let bytes = content::serialize(&mut doc).unwrap();
    for f in forms::fields(&bytes).unwrap() {
        assert!(f.reason.is_some());
        assert!(forms::fill(&bytes, f.id, "foo").is_err());
    }
}

#[test]
fn importing_inputs_discards_stale_totals_and_honors_field_rules() {
    let (mut doc, ids) = fields(&["Total", "Price", "Tax"]);
    doc.get_dictionary_mut(ids[0]).unwrap().set(
        "AA",
        dictionary! {
            "C"=>action("AFSimple_Calculate('SUM', ['Price','Tax']);"),
        },
    );
    doc.get_dictionary_mut(ids[1]).unwrap().set(
        "AA",
        dictionary! {
            "K"=>action("AFNumber_Keystroke(2,2,0,0,'',false);"),
            "V"=>action("AFRange_Validate(true, 0, false, 0);"),
            "F"=>action("AFNumber_Format(2,2,0,0,' EUR',false);")
        },
    );
    let blank = content::serialize(&mut doc).unwrap();
    let (filled, report) = form_data::import(
        &blank,
        b"Tax,Price,Total\n10,\"1.234,50\",99999\n",
        DataFormat::Csv,
    )
    .unwrap();
    assert_eq!(report.filled, 2);
    assert!(report.rejected.is_empty());
    assert_eq!(value(&filled, "Total"), "1244.5");
    let (same, report) =
        form_data::import(&filled, b"Price,Total\n-20,50\n", DataFormat::Csv).unwrap();
    assert_eq!(report.rejected.len(), 1);
    assert_eq!(same, filled);
    for format in [DataFormat::Csv, DataFormat::Fdf, DataFormat::Xfdf] {
        let data = form_data::export(&filled, format, "Test.pdf").unwrap();
        let (roundtrip, report) = form_data::import(&blank, &data, format).unwrap();
        assert_eq!(report.filled, 2);
        assert!(report.rejected.is_empty());
        assert_eq!(value(&roundtrip, "Total"), "1244.5");
    }
}

#[test]
fn separate_widgets_indirect_utf16_and_checkbox_sources() {
    let (mut doc, ids) = fields(&["Name", "Label"]);
    let name = ids[0];
    let mut annot = doc.get_dictionary(name).unwrap().clone();
    for key in [b"T".as_slice(), b"FT", b"V", b"Ff"] {
        annot.remove(key);
    }
    annot.set("Parent", name);
    annot.set(
        "AA",
        dictionary! {"K"=>action("if (event.willCommit) event.value = event.value.trim();")},
    );
    let widget = doc.add_object(annot);
    let page = *doc.get_pages().get(&1).unwrap();
    let annotations = doc
        .get_dictionary_mut(page)
        .unwrap()
        .get_mut(b"Annots")
        .unwrap()
        .as_array_mut()
        .unwrap();
    let index = annotations
        .iter()
        .position(|o| o.as_reference().ok() == Some(name))
        .unwrap();
    annotations[index] = widget.into();
    doc.objects.insert(
        name,
        dictionary! {
            "FT"=>"Tx","T"=>Object::string_literal("Name"),"Kids"=>vec![Object::Reference(widget)],
            "AA"=>dictionary!{"V"=>action("event.rc=event.value.length > 1;")}
        }
        .into(),
    );
    let (bytes, check) = form_design::add(
        &content::serialize(&mut doc).unwrap(),
        0,
        [40., 160., 58., 178.],
        FieldType::Checkbox,
        &Properties::new(FieldType::Checkbox, "Include"),
    )
    .unwrap();
    let mut doc = Document::load_mem(&bytes).unwrap();
    let source = "// İşlem\n event.value = getField('Include').value == 'Off' ? '' : 'Adı ' + getField('Name').valueAsString;";
    let utf16: Vec<u8> = std::iter::once(0xfeff)
        .chain(source.encode_utf16())
        .flat_map(u16::to_be_bytes)
        .collect();
    let js = doc.add_object(Object::string_literal(utf16));
    doc.get_dictionary_mut(ids[1]).unwrap().set(
        "AA",
        dictionary! {"C"=>dictionary!{"S"=>"JavaScript","JS"=>js}},
    );
    let blank = content::serialize(&mut doc).unwrap();
    assert!(forms::fill(&blank, name, " a ").is_err());
    let filled = forms::fill(&blank, name, "  Ece  ").unwrap();
    assert_eq!(value(&filled, "Name"), "Ece");
    assert_eq!(value(&filled, "Label"), "");
    assert!(!appearance(&filled, widget).is_empty());
    let checked = forms::fill(&filled, check, "Yes").unwrap();
    assert_eq!(value(&checked, "Label"), "Adı Ece");
    let off = forms::fill(&checked, check, "Off").unwrap();
    assert_eq!(value(&off, "Label"), "");
}

#[test]
fn date_design_edits_retain_custom_validation_and_hidden_values_stay_private() {
    let (mut doc, ids) = fields(&["Date", "Hidden"]);
    let aa = doc.add_object(dictionary! {
        "F"=>action("AFDate_FormatEx('mm/dd/yyyy');"),
        "K"=>action("AFDate_KeystrokeEx('mm/dd/yyyy');"),
        "V"=>action("event.rc = getField('Hidden') === null && event.value !== '01.01.2026';")
    });
    doc.get_dictionary_mut(ids[0]).unwrap().set("AA", aa);
    let hidden = doc.get_dictionary_mut(ids[1]).unwrap();
    hidden.set("F", 2);
    hidden.set("V", Object::string_literal("restricted"));
    let bytes = content::serialize(&mut doc).unwrap();
    let mut p = Properties::new(FieldType::Date, "Date");
    p.date_format = "dd.mm.yyyy".into();
    let redesigned = form_design::update(&bytes, ids[0], ids[0], &p).unwrap();
    let error = forms::fill(&redesigned, ids[0], "1.1.2026").unwrap_err();
    assert!(format!("{error:#}").contains("rejected"));
    let filled = forms::fill(&redesigned, ids[0], "2.1.2026").unwrap();
    assert_eq!(value(&filled, "Date"), "02.01.2026");
    assert_eq!(value(&filled, "Hidden"), "restricted");
}

#[test]
fn rejected_import_rolls_back_only_that_entry_including_its_calculations() {
    let (mut doc, ids) = fields(&["Quantity", "Total", "Code", "Memo"]);
    doc.get_dictionary_mut(ids[1]).unwrap().set(
        "AA",
        dictionary! {
        "C"=>action("event.value = Number(this.getField('Quantity').value) * 2;"),
        "F"=>action("if (event.value == 12) {event.rc=false;}")},
    );
    doc.get_dictionary_mut(ids[2]).unwrap().set(
        "AA",
        dictionary! {
        "V"=>action("event.rc = event.value == this.getField('Total').value;")},
    );
    let input = content::serialize(&mut doc).unwrap();
    let (filled, report) = form_data::import(
        &input,
        b"Quantity,Code,Quantity,Memo,Total\n3,6,6,Off,999\n",
        DataFormat::Csv,
    )
    .unwrap();
    assert_eq!(report.filled, 3);
    assert_eq!(report.rejected.len(), 1);
    assert_eq!(report.rejected[0].0, "Quantity");
    assert_eq!(value(&filled, "Quantity"), "3");
    assert_eq!(value(&filled, "Code"), "6");
    assert_eq!(value(&filled, "Total"), "6");
    assert_eq!(value(&filled, "Memo"), "Off");
    let expected = forms::fill(&input, ids[0], "3").unwrap();
    assert_eq!(appearance(&filled, ids[1]), appearance(&expected, ids[1]));
}

#[test]
fn hundreds_of_repeated_actions_are_independent_and_still_bounded() {
    let (mut doc, ids) = fields(&["First"]);
    let template = doc.get_dictionary(ids[0]).unwrap().clone();
    let page = doc.get_pages()[&1];
    let form = doc
        .catalog()
        .unwrap()
        .get(b"AcroForm")
        .unwrap()
        .as_reference()
        .unwrap();
    let mut widgets = Vec::new();
    for i in 0..258 {
        let mut d = template.clone();
        d.set("T", Object::string_literal(format!("Line{i}")));
        d.set(
            "AA",
            dictionary! {
                "K"=>action("AFNumber_Keystroke(2,1,0,0,'',true);"),
                "F"=>action("AFNumber_Format(2,1,0,0,'',true);")
            },
        );
        widgets.push(Object::Reference(doc.add_object(d)));
    }
    doc.get_dictionary_mut(page)
        .unwrap()
        .set("Annots", widgets.clone());
    doc.get_dictionary_mut(form).unwrap().set("Fields", widgets);
    let input = content::serialize(&mut doc).unwrap();
    let all = forms::fields(&input).unwrap();
    assert_eq!(all.iter().filter(|f| f.has_field_rules()).count(), 256);
    assert!(forms::fill(&input, all[257].id, "7").is_err());
    assert!(forms::fill(&input, all[180].id, "abc").is_err());
    let saved = forms::fill(&input, all[180].id, "4.5").unwrap();
    assert_eq!(value(&saved, "Line180"), "4.5");
    assert_eq!(value(&saved, "Line0"), "");
    for (i, f) in all.iter().enumerate() {
        doc.get_dictionary_mut(f.id).unwrap().set(
            "AA",
            dictionary! {"V"=>action(&format!("event.rc = event.value != '{i}';"))},
        );
    }
    let unique = content::serialize(&mut doc).unwrap();
    let fields = forms::fields(&unique).unwrap();
    assert_eq!(fields.iter().filter(|f| f.has_field_rules()).count(), 128);
    assert!(forms::fill(&unique, fields[128].id, "1").is_err());
}

#[test]
fn saved_invoice_matches_independently_filled_reference_at_two_zooms() -> anyhow::Result<()> {
    use mypdf_milestone0::{file_save, properties};
    let (mut doc, ids) = fields(&["Rate", "Total"]);
    let blank = content::serialize(&mut doc)?;
    let reference = forms::fill(&forms::fill(&blank, ids[0], "7")?, ids[1], "324,00")?;
    doc.get_dictionary_mut(ids[1])?.set("AA",dictionary! {
        "C"=>action("event.value = AFMakeNumber('302,80') * (1 + this.getField('Rate').value / 100);"),
        "F"=>action("AFNumber_Format(2,2,0,0,'',true);")
    });
    let input = content::serialize(&mut doc)?;
    let filled = forms::fill(&input, ids[0], "7")?;
    let tmp = tempfile::tempdir()?;
    let file = tmp.path().join("invoice.pdf");
    let first = file_save::write(&file, &filled, None)?;
    let mut metadata = properties::read(&filled)?.metadata;
    metadata.fields[0] = "Invoice QA".into();
    let updated = properties::update(&std::fs::read(&file)?, &metadata)?;
    file_save::write(&file, &updated, Some(first))?;
    let reopened = std::fs::read(&file)?;
    assert!((value(&reopened, "Total").parse::<f64>()? - 323.996).abs() < 1e-10);
    for scale in [1., 2.] {
        let (dimensions, pixels) = viewer::render_page(&reopened, 0, scale)?;
        let (expected_size, expected) = viewer::render_page(&reference, 0, scale)?;
        assert_eq!(dimensions, expected_size);
        assert!(
            pixels == expected,
            "Saved page differs from literal 324,00 at {scale}x"
        );
        let original = viewer::render_page(&blank, 0, scale)?.1;
        let mut changes = [0, 0];
        for (i, (a, b)) in original
            .chunks_exact(4)
            .zip(pixels.chunks_exact(4))
            .enumerate()
        {
            if a != b {
                let x = (i % dimensions[0]) as f32 / scale;
                let y = (i / dimensions[0]) as f32 / scale;
                let row = usize::from(y >= 86.);
                let top = 50. + 36. * row as f32;
                assert!(
                    (45. ..=310.).contains(&x) && (top..=top + 26.).contains(&y),
                    "Outside field at {x},{y}"
                );
                changes[row] += 1;
            }
        }
        assert!(
            changes.iter().all(|n| *n > 10),
            "Expected visible edits to both fields"
        );
    }
    Ok(())
}

/// One document crosses form calculation, signing, review, recovery, and
/// subsequent incremental saves. All signing material is temporary test data.
#[tokio::test]
async fn calculated_invoice_keeps_appearances_and_signature_through_recovery_and_review()
-> anyhow::Result<()> {
    use mypdf_milestone0::{
        annotations::{self, Annotation, Kind},
        file_save, identity, recovery, signature_edit, signing,
    };
    let (mut doc, ids) = fields(&["Units", "Price", "Amount"]);
    let [qty, price, amount] = ids[..] else {
        unreachable!()
    };
    doc.get_dictionary_mut(qty)?.set(
        "AA",
        dictionary! {"V"=>action("AFRange_Validate(true,1,true,999);")},
    );
    doc.get_dictionary_mut(amount)?.set("AA",dictionary!{
        "C"=>action("event.value = this.getField('Units').value * this.getField('Price').value;"),
        "F"=>action("AFNumber_Format(2,0,0,0,'$',true);")
    });
    order(&mut doc, &[amount]);
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("signed-invoice.pdf");
    let source = content::serialize(&mut doc)?;
    let filled = forms::fill(&forms::fill(&source, qty, "3")?, price, "1250")?;
    let original_appearance = appearance(&filled, amount);
    let id = identity::create("Invoice QA", "test-invoice-only", true)?;
    let signer = identity::FileSigner::load(&id.pkcs12, "test-invoice-only", None)?;
    let signed = signing::sign(&filled, &signer, "InvoiceReview", true).await?;
    let signed_path = tmp.path().join("original.pdf");
    file_save::write(&signed_path, &signed, None)?;
    let root = tmp.path().join("recovery");
    let store = recovery::Store::new(&root)?;
    store.write(7, signed_path.clone(), 1, 0, &signed)?;
    drop(store);
    let mut store = recovery::Store::new(&root)?;
    let (entries, warnings) = store.scan()?;
    assert!(warnings.is_empty());
    assert_eq!(entries.len(), 1);
    let recovered = store.read(&entries[0])?;
    assert_eq!(recovered, signed);
    let mut baseline = file_save::write(&path, &recovered, None)?;
    signature_edit::unlock(&recovered)?;
    let mut note = Annotation::new(
        0,
        [390., 320., 414., 344.],
        Kind::Note {
            text: "Review · 修正 · مراجعة".into(),
        },
        Default::default(),
    );
    note.object.review.author = "İpek Şahin".into();
    for i in 0..5 {
        let current = std::fs::read(&path)?;
        assert!(forms::fill(&current, qty, "0").is_err());
        let next = forms::fill(&current, qty, &(4 + i).to_string())?;
        let expected = appearance(&next, amount);
        assert_ne!(expected, original_appearance);
        note.object.review.resolved = i % 2 == 1;
        let edited = annotations::export(&next, std::slice::from_ref(&note))?;
        let update = signature_edit::incremental_update(&current, &edited)?;
        baseline = file_save::write(&path, &update, Some(baseline))?;
        let reopened = std::fs::read(&path)?;
        assert!(reopened.starts_with(&current));
        assert_eq!(value(&reopened, "Amount"), ((4 + i) * 1250).to_string());
        assert_eq!(appearance(&reopened, amount), expected);
        assert_eq!(
            annotations::load(&Document::load_mem(&reopened)?),
            [note.clone()]
        );
        let reports = signing::verify(&reopened, None)?;
        assert_eq!(reports.len(), 1);
        let sig = &reports[0];
        assert!(sig.crypto_valid && sig.digest_matches && sig.byte_range_valid);
        assert!(!sig.covers_current_file);
    }
    assert_eq!(std::fs::read(signed_path)?, signed);
    Ok(())
}
