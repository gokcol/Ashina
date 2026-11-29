use super::*;
use mypdf_milestone0::form_design::{self, FieldType, Properties};

fn run(command: &str, input: &Path, output: &Path, details: Value) -> Result<Value> {
    let mut request = details;
    request["command"] = json!(command);
    request["input"] = json!(input);
    request["output"] = json!(output);
    perform(request)
}

#[test]
fn desktop_pdf_round_trips_through_android_commands() -> Result<()> {
    let root = std::env::temp_dir().join(format!("ashina-android-test-{}", std::process::id()));
    std::fs::create_dir_all(&root)?;
    let result = roundtrip(&root);
    let _ = std::fs::remove_dir_all(root);
    result
}

fn roundtrip(root: &Path) -> Result<()> {
    let paths: Vec<_> = (0..10)
        .map(|index| root.join(format!("{index}.pdf")))
        .collect();
    let source = convert::text_to_pdf("Acme review report\nComplete the fields below.", false)?;
    let (with_form, text_id) = form_design::add(
        &source,
        0,
        [42., 130., 240., 160.],
        FieldType::Text,
        &Properties::new(FieldType::Text, "Reviewer"),
    )?;
    let (with_form, checkbox_id) = form_design::add(
        &with_form,
        0,
        [42., 181., 62., 201.],
        FieldType::Checkbox,
        &Properties::new(FieldType::Checkbox, "Approved"),
    )?;
    let mut choice = Properties::new(FieldType::Dropdown, "Language");
    choice.options = vec!["English".to_owned(), "Türkçe".to_owned()];
    let (source, dropdown_id) = form_design::add(
        &with_form,
        0,
        [42., 220., 150., 250.],
        FieldType::Dropdown,
        &choice,
    )?;
    viewer::save_copy(&paths[0], &source)?;
    // Optional synthetic fixture for Android instrumentation.
    if let Some(path) = std::env::var_os("ASHINA_ANDROID_TEST_FIXTURE") {
        std::fs::write(path, &source)?;
    }

    let result = run(
        "search",
        &paths[0],
        &paths[1],
        json!({"query":"Acme review"}),
    )?;
    let quads = result["hits"][0]["rects"]
        .as_array()
        .context("No search rectangles")?;
    let first: ann::Box2 = serde_json::from_value(quads.first().context("No search hit")?.clone())?;
    let last: ann::Box2 = serde_json::from_value(quads.last().context("No search hit")?.clone())?;
    run(
        "highlight",
        &paths[0],
        &paths[1],
        json!({"page":0,"selection":[[first[0]+1.,(first[1]+first[3])/2.],[last[2]-1.,(last[1]+last[3])/2.]]}),
    )?;
    run(
        "note",
        &paths[1],
        &paths[2],
        json!({"page":0,"point":[115,90],"text":"Check Turkish glyphs ✓","author":"Reviewer"}),
    )?;
    run(
        "ink",
        &paths[2],
        &paths[3],
        json!({"page":0,"strokes":[[[103,290],[120,308],[146,279]]]}),
    )?;
    run(
        "signature",
        &paths[3],
        &paths[4],
        json!({"page":0,"strokes":[[[100,320],[115,355],[135,310],[154,333]]]}),
    )?;
    run(
        "fill",
        &paths[4],
        &paths[5],
        json!({"id":text_id,"value":"Gökçöl"}),
    )?;
    let names = run("fields", &paths[5], &paths[6], json!({}))?;
    let field = names["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|field| field["id"] == json!(checkbox_id))
        .context("No checkbox")?;
    let checked = field["choices"][0][0]
        .as_str()
        .context("No checked value")?;
    run(
        "fill",
        &paths[5],
        &paths[6],
        json!({"id":checkbox_id,"value":checked}),
    )?;
    run(
        "fill",
        &paths[6],
        &paths[7],
        json!({"id":dropdown_id,"value":"Türkçe"}),
    )?;

    let blank = root.join("blank.pdf");
    perform(json!({"command":"blank","output":blank}))?;
    run(
        "merge",
        &paths[7],
        &paths[8],
        json!({"at":1,"addition":blank}),
    )?;
    let rotated = root.join("rotated.pdf");
    let info = run(
        "rotate",
        &paths[8],
        &rotated,
        json!({"page":0,"clockwise":true}),
    )?;
    assert!(info["sizes"][0][0].as_f64().unwrap() > info["sizes"][0][1].as_f64().unwrap());
    run("reorder", &rotated, &paths[9], json!({"order":[1,0]}))?;

    let output = std::fs::read(&paths[9])?;
    let fields = forms::fields(&output)?;
    for (name, value) in [
        ("Reviewer", "Gökçöl"),
        ("Approved", checked),
        ("Language", "Türkçe"),
    ] {
        assert!(
            fields.iter().any(|field| field.name == name
                && field.value == value
                && field.widgets[0].page == 1)
        );
    }
    let doc = lopdf::Document::load_mem(&output)?;
    let marks = ann::load(&doc);
    assert_eq!(marks.len(), 4);
    assert!(marks.iter().all(|mark| mark.page == 1));
    assert!(
        marks
            .iter()
            .any(|mark| mark.object.name == "Handwritten signature")
    );
    assert!(marks.iter().any(
        |mark| matches!(&mark.kind, ann::Kind::Note { text } if text == "Check Turkish glyphs ✓")
    ));
    let (size, pixels) = viewer::render_page(&output, 1, 1.0)?;
    assert!(pixels.chunks_exact(4).any(|pixel| pixel[0] < 220));
    assert!(size[0] > size[1]);
    assert_eq!(std::fs::read(&paths[0])?, source);
    assert!(
        run(
            "rotate",
            &paths[0],
            &paths[9],
            json!({"page":0,"clockwise":true})
        )
        .is_err()
    );
    assert_eq!(std::fs::read(&paths[9])?, output);
    Ok(())
}
