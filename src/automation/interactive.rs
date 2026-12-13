//! The VM can only request a typed answer or pause. It never gets a UI, file
//! handle, or password. Batch jobs receive a frozen set of preview answers.
use super::{Handle, Inputs};
use anyhow::{Result, ensure};
use rhai::{
    Dynamic, Engine, EvalAltResult,
    debugger::{DebuggerCommand, DebuggerEvent},
};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    rc::Rc,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum InputKind {
    Text,
    Date,
    Pages,
    Number,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Question {
    pub kind: InputKind,
    pub label: String,
}

impl Question {
    pub fn validate(&self, answer: &str, pages: usize) -> Result<()> {
        ensure!(
            !answer.trim().is_empty() && answer.len() <= 1024 && !answer.contains(char::is_control),
            "Enter a value of up to 1,024 bytes."
        );
        match self.kind {
            InputKind::Text => {}
            InputKind::Number => {
                ensure!(answer.parse::<i64>().is_ok(), "Enter a whole number.");
            }
            InputKind::Pages => {
                ensure!(answer.len() <= 256, "Page range is too long.");
                crate::pages::parse_range(answer, pages)?;
            }
            InputKind::Date => {
                let valid = answer.len() == 10
                    && answer.as_bytes()[4] == b'-'
                    && answer.as_bytes()[7] == b'-'
                    && answer
                        .bytes()
                        .enumerate()
                        .all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit());
                ensure!(valid, "Use YYYY-MM-DD.");
                time::Date::from_calendar_date(
                    answer[..4].parse()?,
                    time::Month::try_from(answer[5..7].parse::<u8>()?)?,
                    answer[8..].parse()?,
                )?;
            }
        }
        Ok(())
    }
}

#[derive(Debug)]
pub struct Pause {
    pub line: usize,
    pub variables: Vec<(String, String)>,
    pub pages: usize,
    pub changes: usize,
    pub last_log: Option<String>,
}
#[derive(Debug)]
pub enum Request {
    Ask(Question, usize),
    Paused(Pause),
}
pub enum Reply {
    Answer(String),
    Step,
    Continue(BTreeSet<usize>),
}

pub struct Interaction {
    /// None for an ordinary preview. An empty set pauses at the first line.
    pub breakpoints: Option<BTreeSet<usize>>,
    pub respond: Box<dyn Fn(Request) -> Result<Reply> + Send>,
}

type RhaiResult<T> = Result<T, Box<EvalAltResult>>;
fn display(value: &Dynamic) -> String {
    if value.is::<Handle>() {
        return "PDF".into();
    }
    if value.is_string()
        || value.is_int()
        || value.is_float()
        || value.is_bool()
        || value.is_char()
        || value.is_unit()
    {
        let mut text = value
            .to_string()
            .escape_debug()
            .take(161)
            .collect::<String>();
        if text.chars().count() > 160 {
            text.pop();
            text.push('…');
        }
        return text;
    }
    value.type_name().to_owned()
}

pub(super) fn attach(
    engine: &mut Engine,
    doc: Handle,
    inputs: &Inputs,
    interaction: Option<Interaction>,
) {
    let (points, respond) = match interaction {
        Some(i) => (i.breakpoints, Some(Rc::new(i.respond))),
        None => (None, None),
    };
    let answers = Rc::new(RefCell::new(inputs.answers.clone()));
    for (name, kind) in [
        ("ask_text", InputKind::Text),
        ("ask_date", InputKind::Date),
        ("ask_pages", InputKind::Pages),
        ("ask_number", InputKind::Number),
    ] {
        let (answers, respond, doc) = (answers.clone(), respond.clone(), doc.clone());
        engine.register_fn(name, move |label: &str| -> RhaiResult<Dynamic> {
            if label.trim().is_empty() || label.len() > 100 || label.contains(char::is_control) {
                return Err("Use a short input label (1–100 bytes)".into());
            }
            let key = Question {
                kind,
                label: label.trim().into(),
            };
            let pages = doc.0.borrow().count;
            let mut values = answers.borrow_mut();
            if !values.contains_key(&key) {
                if values.len() >= 12 {
                    return Err("A script can ask for up to 12 values".into());
                }
                let Some(ask) = respond.as_ref() else {
                    return Err(
                        format!("Missing input ‘{label}’. Preview with this input first.").into(),
                    );
                };
                let Reply::Answer(value) =
                    ask(Request::Ask(key.clone(), pages)).map_err(|e| e.to_string())?
                else {
                    return Err("Input canceled".into());
                };
                values.insert(key.clone(), value);
            }
            let value = &values[&key];
            key.validate(value, pages).map_err(|e| e.to_string())?;
            Ok(if kind == InputKind::Number {
                Dynamic::from_int(value.parse().map_err(|_| "Invalid number")?)
            } else {
                Dynamic::from(value.clone())
            })
        });
    }
    let (Some(points), Some(respond)) = (points, respond) else {
        return;
    };
    let step = Cell::new(points.is_empty());
    let breaks = RefCell::new(points);
    let previous = Cell::<Option<(usize, Option<usize>, bool)>>::new(None);
    #[allow(deprecated)]
    engine.register_debugger(
        |_, d| d,
        move |ctx, event, node, _, pos| {
            if matches!(event, DebuggerEvent::End) {
                return Ok(DebuggerCommand::Continue);
            }
            if !matches!(event, DebuggerEvent::Start | DebuggerEvent::Step)
                || matches!(
                    node,
                    rhai::ASTNode::Stmt(rhai::Stmt::Block(_) | rhai::Stmt::Noop(_))
                )
            {
                return Ok(DebuggerCommand::StepInto);
            }
            let Some(line) = pos.line() else {
                return Ok(DebuggerCommand::StepInto);
            };
            // Re-entering the same statement on the next loop iteration is a new
            // stop even when the loop body consists of a single line.
            let location = (line, pos.position(), node.is_stmt());
            if let Some(last) = previous.get()
                && last.0 == line
                && last != location
            {
                return Ok(DebuggerCommand::StepInto);
            }
            previous.set(Some(location));
            if !step.get() && !breaks.borrow().contains(&line) {
                return Ok(DebuggerCommand::StepInto);
            }
            let variables = ctx
                .scope()
                .iter()
                .filter(|(name, _, _)| *name != "doc")
                .map(|(name, _, v)| (name.to_owned(), display(&v)))
                .collect();
            let pause = {
                let d = doc.0.borrow();
                Pause {
                    line,
                    variables,
                    pages: d.count,
                    changes: d.changes,
                    last_log: d.log.last().cloned(),
                }
            };
            match respond(Request::Paused(pause)).map_err(|e| e.to_string())? {
                Reply::Step => step.set(true),
                Reply::Continue(points) => {
                    step.set(false);
                    *breaks.borrow_mut() = points;
                }
                _ => return Err("Debugging canceled".into()),
            }
            Ok(DebuggerCommand::StepInto)
        },
    );
}
