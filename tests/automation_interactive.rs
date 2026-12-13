#![cfg(not(any(target_os = "ios", target_os = "android")))]
use mypdf_milestone0::{automation::*, convert, properties};
use std::sync::{Arc, Mutex};

fn blank() -> Vec<u8> {
    convert::blank(400., 500.).unwrap()
}
fn flow(code: &str) -> Flow {
    Flow {
        steps: vec![Step::Script { code: code.into() }],
        ..Default::default()
    }
}

#[test]
fn ask_values_are_typed_shared_and_never_interpreted_as_code() -> anyhow::Result<()> {
    let recipe = Flow {
        steps: vec![
            Step::Ask {
                label: "Reviewer".into(),
                target: Target::Author,
            },
            Step::Script {
                code: r#"
doc.set_title(ask_text("Reviewer"));
doc.set_subject(ask_date("Review date"));
if ask_number("Version") == 7 {doc.rotate(ask_pages("Pages"), true);}
"#
                .into(),
            },
        ],
        ..Default::default()
    };
    let calls = Arc::new(Mutex::new(0));
    let n = calls.clone();
    let injected = r#"Test"); doc.delete_pages("1"); //"#;
    let interaction = Interaction {
        breakpoints: None,
        respond: Box::new(move |request| {
            let Request::Ask(question, 1) = request else {
                panic!("unexpected {request:?}")
            };
            *n.lock().unwrap() += 1;
            Ok(Reply::Answer(
                match question.kind {
                    InputKind::Text => injected,
                    InputKind::Pages => "1",
                    InputKind::Number => "7",
                    InputKind::Date => "2028-02-29",
                }
                .into(),
            ))
        }),
    };
    let out = recipe.run_interactive(blank(), Arc::default(), &Inputs::default(), interaction)?;
    assert_eq!(*calls.lock().unwrap(), 4);
    let fields = properties::read(&out.bytes)?.metadata.fields;
    assert_eq!(fields[0], injected);
    assert_eq!(fields[1], injected);
    assert_eq!(fields[2], "2028-02-29");
    assert!(!recipe.source().contains(injected));
    assert_eq!(out.changes, 4);
    Ok(())
}

#[test]
fn batch_answers_are_validated_again_for_every_document() {
    let key = Question {
        kind: InputKind::Pages,
        label: "Pages".into(),
    };
    let recipe = flow("doc.rotate(ask_pages(\"Pages\"),false);");
    let mut inputs = Inputs::default();
    assert!(
        recipe
            .run_with_inputs(blank(), Arc::default(), &inputs)
            .is_err()
    );
    inputs.answers.insert(key.clone(), "1".into());
    assert!(
        recipe
            .run_with_inputs(blank(), Arc::default(), &inputs)
            .is_ok()
    );
    inputs.answers.insert(key, "2".into());
    assert!(
        recipe
            .run_with_inputs(blank(), Arc::default(), &inputs)
            .is_err()
    );
    for (kind, value) in [
        (InputKind::Date, "2026-02-29"),
        (InputKind::Number, "1.5"),
        (InputKind::Text, " "),
        (InputKind::Pages, "0"),
    ] {
        assert!(
            Question {
                kind,
                label: "x".into()
            }
            .validate(value, 1)
            .is_err()
        );
    }
}

#[test]
fn debugger_stops_before_calls_steps_once_and_resumes_without_replaying() -> anyhow::Result<()> {
    let recipe = flow(
        "let n = doc.page_count();\ndoc.append_blank();\nlet total = doc.page_count();\nprint(total);",
    );
    let trace = Arc::new(Mutex::new(Vec::new()));
    let log = trace.clone();
    let interaction = Interaction {
        breakpoints: Some([2].into()),
        respond: Box::new(move |request| {
            let Request::Paused(p) = request else {
                panic!()
            };
            let action = if p.line == 2 {
                Reply::Step
            } else {
                Reply::Continue(Default::default())
            };
            log.lock().unwrap().push(p);
            Ok(action)
        }),
    };
    let out = recipe.run_interactive(blank(), Arc::default(), &Inputs::default(), interaction)?;
    let log = trace.lock().unwrap();
    assert_eq!(
        log.iter()
            .map(|x| (x.line, x.pages, x.changes))
            .collect::<Vec<_>>(),
        [(2, 1, 0), (3, 2, 1)],
        "{log:?}"
    );
    assert_eq!(log[0].variables, [("n".into(), "1".into())]);
    assert_eq!(out.changes, 1);
    Ok(())
}

#[test]
fn debug_step_through_loop_and_cancel() -> anyhow::Result<()> {
    let recipe = flow("let sum = 0;\nfor i in 1..4 {\n    sum += i;\n}\nprint(sum);");
    let trace = Arc::new(Mutex::new(Vec::new()));
    let log = trace.clone();
    let interaction = Interaction {
        breakpoints: Some(Default::default()),
        respond: Box::new(move |request| {
            let Request::Paused(p) = request else {
                panic!()
            };
            log.lock().unwrap().push(p.line);
            Ok(Reply::Step)
        }),
    };
    let out = recipe.run_interactive(blank(), Arc::default(), &Inputs::default(), interaction)?;
    assert_eq!(out.log, ["6"]);
    let log = trace.lock().unwrap();
    assert_eq!(log.first(), Some(&1));
    assert_eq!(log.iter().filter(|&&n| n == 3).count(), 3, "{log:?}");
    let interaction = Interaction {
        breakpoints: Some(Default::default()),
        respond: Box::new(|_| anyhow::bail!("Stopped")),
    };
    assert!(
        recipe
            .run_interactive(blank(), Arc::default(), &Inputs::default(), interaction)
            .is_err()
    );
    Ok(())
}
