//! Optional third-party blank-form corpus. See docs/pdf-reliability.md.
//! No network access, no execution of document actions and no real customer data.
use anyhow::{Context, Result, ensure};
use mypdf_milestone0::{
    form_data::{self, DataFormat},
    forms,
};
use std::{fs, path::PathBuf, time::Instant};

fn sample(file: &str) -> Result<Vec<u8>> {
    Ok(fs::read(
        PathBuf::from(std::env::var("ASHINA_FORM_CORPUS")?).join(format!("{file}.pdf")),
    )?)
}

fn exercise(file: &str, edits: &[(&str, &str)], expected: &[(&str, &str)]) -> Result<()> {
    let mut bytes = sample(file)?;
    let fields = forms::fields(&bytes)?;
    let count = fields.len();
    eprintln!(
        "{file}: {count} fields, {} supported scripted fields, {} editable",
        fields.iter().filter(|f| f.has_field_rules()).count(),
        fields.iter().filter(|f| f.reason.is_none()).count()
    );
    for &(name, input) in edits {
        let id = fields
            .iter()
            .find(|f| f.name == name)
            .with_context(|| format!("Missing {name}"))?
            .id;
        bytes = forms::fill(&bytes, id, input).with_context(|| format!("Applying {name}"))?;
    }
    let reopened = forms::fields(&bytes)?;
    ensure!(reopened.len() == count, "Changed field count");
    let doc = lopdf::Document::load_mem(&bytes)?;
    for &(name, value) in expected {
        let f = reopened
            .iter()
            .find(|f| f.name == name)
            .context("Missing saved field")?;
        if file == "bug1918115" && f.calculated() {
            // Decimal comma inputs use JS binary64 arithmetic. Test the raw
            // amount independently of its two-place, localized appearance.
            ensure!((f.value.parse::<f64>()? - value.parse::<f64>()?).abs() < 1e-10);
        } else {
            ensure!(
                f.value == value,
                "{name}: expected {value}, got {}",
                f.value
            );
        }
        ensure!(!f.widgets.is_empty());
        for w in &f.widgets {
            let ap = doc.get_dictionary(w.id)?.get(b"AP")?;
            let normal = doc.dereference(ap)?.1.as_dict()?.get(b"N")?;
            ensure!(
                !doc.dereference(normal)?
                    .1
                    .as_stream()?
                    .get_plain_content()?
                    .is_empty()
            );
        }
    }
    if let Some(out) = std::env::var_os("ASHINA_FORM_OUTPUT") {
        let path = PathBuf::from(out).join(format!("{file}.pdf"));
        std::io::Write::write_all(&mut fs::File::create_new(path)?, &bytes)?;
    }
    Ok(())
}

#[test]
#[ignore = "requires ASHINA_FORM_CORPUS with independent blank forms"]
fn public_acroforms() -> Result<()> {
    type Values<'a> = &'a [(&'a str, &'a str)];
    let cases: &[(&str, Values, Values)] = &[
        (
            "regular-invoice",
            &[
                ("supplier", "Müller & Co."),
                ("customer", "Çağrı"),
                ("quantity_1", "4"),
                ("rate_1", "75"),
                ("total", "300"),
            ],
            &[
                ("supplier", "Müller & Co."),
                ("customer", "Çağrı"),
                ("total", "300"),
            ],
        ),
        (
            "it2104_fill_in",
            &[("Date", "02-29-2024"), ("line 3", "45.25")],
            &[("Date", "02-29-2024"), ("line 3", "45.25")],
        ),
        (
            "it201_2025_fill_in",
            &[("TP_DOB", "02292000"), ("Line2", "12345")],
            &[("TP_DOB", "02292000"), ("Line2", "12345")],
        ),
        (
            "issue17540",
            &[("f1", "3")],
            &[("f1calc", "0.900"), ("f2calc", "0.333")],
        ),
        (
            "issue18536",
            &[("Text1", "123")],
            &[("Text3", "0"), ("Text6", "0"), ("Text8", "123")],
        ),
        ("bug1889122", &[("Text2", "01234")], &[("Text2", "01234")]),
        (
            "bug1918115",
            &[("Text5", "7")],
            &[("Text5", "7"), ("Text6", "21.196"), ("Text7", "323.996")],
        ),
    ];
    let mut failed = Vec::new();
    for &(file, edits, expected) in cases {
        if let Err(e) = exercise(file, edits, expected) {
            failed.push(format!("{file}: {e:#}"));
        }
    }
    for file in ["fw9", "fw9sp", "fw4", "fw4sp", "f1040"] {
        ensure!(
            forms::fields(&sample(file)?)
                .unwrap_err()
                .to_string()
                .contains("XFA")
        );
    }
    ensure!(failed.is_empty(), "{}", failed.join("\n"));
    Ok(())
}

#[test]
#[ignore = "timing report, requires ASHINA_FORM_CORPUS"]
fn large_form_import() -> Result<()> {
    let pdf = sample("it201_2025_fill_in")?;
    // Pin the exact same fields across parser changes.
    let names = [
        "Line1", "Line19", "Line60", "Line61", "Line57", "Line49", "Line53", "Line54e", "Line46",
        "Line43", "Line54b", "Line54c", "Line45", "Line51", "Line44", "Line56", "Line59", "Line47",
        "Line50", "Line55", "Line54a", "Line48", "Line54", "Line54d",
    ];
    let csv = format!("{}\n{}", names.join(","), vec!["42"; names.len()].join(","));
    for _ in 0..3 {
        let start = Instant::now();
        let (bytes, report) = form_data::import(&pdf, csv.as_bytes(), DataFormat::Csv)?;
        eprintln!(
            "import_us={} filled={}",
            start.elapsed().as_micros(),
            report.filled
        );
        ensure!(report.filled == names.len(), "{report:?}");
        ensure!(
            forms::fields(&bytes)?
                .iter()
                .filter(|f| names.contains(&f.name.as_str()) && f.value == "42")
                .count()
                == names.len()
        );
    }
    Ok(())
}
