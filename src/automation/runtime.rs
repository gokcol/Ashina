//! Each invocation owns one detached PDF and one short-lived Rhai engine.
//! The caller alone chooses input/output paths and publishes completed copies.
use super::{Inputs, Output, Quality};
use crate::{content, ocr, pages, properties, viewer, workflows};
use anyhow::{Context, Result, ensure};
mod api;
#[path = "interactive.rs"]
pub(super) mod interactive;
mod layout;
mod review;
mod text;
pub use api::{FUNCTIONS, Function};
use rhai::{
    Engine, EvalAltResult, Scope,
    packages::{
        ArithmeticPackage, BasicIteratorPackage, BasicStringPackage, LogicPackage, Package,
    },
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

type ScriptResult<T> = Result<T, Box<EvalAltResult>>;

struct Document {
    bytes: Vec<u8>,
    count: usize,
    calls: usize,
    changes: usize,
    cancel: Arc<ocr::Cancellation>,
    log: Vec<String>,
    reference: Option<Arc<Vec<u8>>>,
    image: Option<Arc<Vec<u8>>>,
    images: Vec<Vec<u8>>,
    protect: bool,
}

// Cloning a Rhai variable must never clone the PDF or reset the host call budget.
#[derive(Clone)]
struct Handle(Rc<RefCell<Document>>);

impl Document {
    fn check(&self) -> Result<()> {
        ensure!(!self.cancel.is_cancelled(), "Workflow canceled");
        Ok(())
    }

    fn log(&mut self, message: &str) {
        if self.log.len() < 100 {
            self.log.push(message.chars().take(512).collect());
        }
    }

    fn change(&mut self, label: &str, bytes: Vec<u8>) -> Result<()> {
        self.check()?;
        ensure!(
            bytes.len() as u64 <= viewer::MAX_FILE_BYTES,
            "PDF exceeds 256 MB"
        );
        self.bytes = bytes;
        self.changes += 1;
        self.log(label);
        Ok(())
    }

    fn process(&mut self, label: &str, options: workflows::BatchOptions) -> Result<()> {
        let out = workflows::process(&self.bytes, &options, &self.cancel)?;
        self.change(label, out)
    }

    fn metadata(&mut self, index: usize, text: &str) -> Result<()> {
        ensure!(
            text.len() <= 1024 && !text.contains(char::is_control),
            "Invalid metadata value"
        );
        let mut info = properties::read(&self.bytes)?.metadata;
        info.fields[index] = text.to_string();
        self.change(
            properties::LABELS[index],
            properties::update(&self.bytes, &info)?,
        )
    }
}

impl Handle {
    fn call<T>(&self, action: impl FnOnce(&mut Document) -> Result<T>) -> ScriptResult<T> {
        let mut doc = self.0.borrow_mut();
        doc.calls += 1;
        if doc.calls > 64 {
            return Err("Limit of 64 PDF operations reached".into());
        }
        doc.check()
            .and_then(|_| action(&mut doc))
            .map_err(|e| format!("{e:#}").into())
    }
}

fn engine() -> Engine {
    let mut engine = Engine::new_raw();
    ArithmeticPackage::new().register_into_engine(&mut engine);
    BasicIteratorPackage::new().register_into_engine(&mut engine);
    BasicStringPackage::new().register_into_engine(&mut engine);
    LogicPackage::new().register_into_engine(&mut engine);
    engine
        .set_strict_variables(true)
        .set_optimization_level(rhai::OptimizationLevel::None)
        .set_max_expr_depths(32, 16)
        .set_max_call_levels(8)
        .set_max_operations(50_000)
        .set_max_variables(128)
        .set_max_functions(16)
        .set_max_string_size(8192)
        .set_max_map_size(16);
    for symbol in [
        "eval", "Fn", "call", "import", "export", "debug", "try", "exit", "#{",
    ] {
        engine.disable_symbol(symbol);
    }
    engine.register_type_with_name::<Handle>("PDF");
    api::register(&mut engine);
    // Preserve sub-point geometry and asymmetric crops from the desktop recorder.
    engine.register_fn(
        "resize_pages",
        |pdf: &mut Handle, range: &str, w: f64, h: f64| {
            pdf.call(|d| {
                d.apply(
                    "Resized pages",
                    pages::Operation::Resize {
                        pages: d.range(range, true)?,
                        width: w as f32,
                        height: h as f32,
                    },
                )
            })
        },
    );
    engine.register_fn(
        "crop_pages",
        |pdf: &mut Handle, range: &str, a: f64, b: f64, c: f64, e: f64| {
            pdf.call(|d| {
                d.apply(
                    "Cropped pages",
                    pages::Operation::Crop {
                        pages: d.range(range, true)?,
                        margins: [a as f32, b as f32, c as f32, e as f32],
                    },
                )
            })
        },
    );
    engine.register_fn("watermark", |pdf: &mut Handle, text: &str| {
        pdf.call(|d| d.watermark(text, 25))
    });
    engine
}

pub(super) fn check(source: &str) -> Result<()> {
    let mut scope = Scope::new();
    scope.push("doc", ());
    engine()
        .compile_with_scope(&scope, source)
        .map(|_| ())
        .map_err(|e| anyhow::anyhow!("{e}"))
}

pub(super) fn run(
    source: &str,
    bytes: Vec<u8>,
    cancel: Arc<ocr::Cancellation>,
    inputs: &Inputs,
    interaction: Option<interactive::Interaction>,
) -> Result<Output> {
    ensure!(!cancel.is_cancelled(), "Workflow canceled");
    ensure!(
        bytes.len() as u64 <= viewer::MAX_FILE_BYTES,
        "PDF exceeds 256 MB"
    );
    let count = content::editable(&bytes)?.get_pages().len();
    ensure!(
        (1..=10_000).contains(&count),
        "Choose a PDF with 1 to 10,000 pages"
    );
    if let Some(pdf) = &inputs.reference {
        let size = content::editable(pdf)?.get_pages().len();
        ensure!(
            (1..=10_000).contains(&size),
            "Select a reference PDF with 1 to 10,000 pages"
        );
    }
    ensure!(
        inputs
            .image
            .as_ref()
            .is_none_or(|img| img.len() <= 32 * 1024 * 1024),
        "Choose an image up to 32 MB"
    );
    let state = Rc::new(RefCell::new(Document {
        bytes,
        count,
        calls: 0,
        changes: 0,
        log: vec![],
        reference: inputs.reference.clone(),
        image: inputs.image.clone(),
        images: vec![],
        protect: false,
        cancel: cancel.clone(),
    }));
    let mut engine = engine();
    interactive::attach(&mut engine, Handle(state.clone()), inputs, interaction);
    let console = state.clone();
    engine
        .on_print(move |s| console.borrow_mut().log(s))
        .on_progress(move |_| cancel.is_cancelled().then(|| "Workflow canceled".into()));
    let mut scope = Scope::new();
    scope.push("doc", Handle(state.clone()));
    engine
        .run_with_scope(&mut scope, source)
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut doc = state.borrow_mut();
    doc.check()?;
    if doc.protect {
        ensure!(
            doc.images.is_empty(),
            "Extracted images would be unprotected. Export them in a separate workflow."
        );
        ensure!(
            !inputs.password.is_empty() && inputs.password.len() <= 127,
            "Set a password of 1–127 bytes in Resources before running protect()"
        );
        let encrypted = crate::security::protect(&doc.bytes, &inputs.password)?;
        doc.change("Password protected the output PDF", encrypted)?;
    } else {
        ensure!(
            inputs.password.is_empty(),
            "Password supplied but protect() did not run. Add doc.protect() or clear the password in Resources."
        );
    }
    Ok(Output {
        protected: doc.protect,
        images: std::mem::take(&mut doc.images),
        bytes: std::mem::take(&mut doc.bytes),
        changes: doc.changes,
        log: std::mem::take(&mut doc.log),
    })
}
