//! A workflow is data, never an auto-running document action. Visual actions
//! generate the exact Rhai source shown in the editor. No paths enter the VM.
use crate::{compress, ocr};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

mod runtime;
pub use runtime::interactive::{InputKind, Interaction, Pause, Question, Reply, Request};
pub use runtime::{FUNCTIONS, Function};

/// Explicit input slots selected in the host. Neither paths nor secrets are
/// part of a saved workflow, and the password never enters the interpreter.
#[derive(Clone, Default)]
pub struct Inputs {
    pub answers: std::collections::BTreeMap<Question, String>,
    pub reference: Option<Arc<Vec<u8>>>,
    pub image: Option<Arc<Vec<u8>>>,
    pub password: zeroize::Zeroizing<String>,
}

pub const MAX_STEPS: usize = 32;
pub const MAX_SOURCE: usize = 32 * 1024;
pub const MAX_FILE: u64 = 256 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Flow {
    pub version: u8,
    pub name: String,
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Step {
    Ocr,
    PageNumbers,
    Watermark { text: String, percent: u8 },
    Compress { quality: Quality },
    Rotate { pages: String, clockwise: bool },
    RemoveMetadata,
    SetTitle { text: String },
    SetAuthor { text: String },
    Ask { target: Target, label: String },
    Script { code: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Target {
    Title,
    Author,
    Watermark,
    DateStamp,
    RotateRight,
    RotateLeft,
}

impl Target {
    pub const ALL: [Self; 6] = [
        Self::Title,
        Self::Author,
        Self::Watermark,
        Self::DateStamp,
        Self::RotateRight,
        Self::RotateLeft,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Title => "Document title",
            Self::Author => "Author",
            Self::Watermark => "Watermark",
            Self::DateStamp => "Date in footer",
            Self::RotateRight => "Pages to rotate right",
            Self::RotateLeft => "Pages to rotate left",
        }
    }
    fn source(self, label: &str) -> String {
        let name = quoted(label);
        match self {
            Self::Title => format!("doc.set_title(ask_text({name}));"),
            Self::Author => format!("doc.set_author(ask_text({name}));"),
            Self::Watermark => format!("doc.watermark(ask_text({name}), 20);"),
            Self::DateStamp => format!("doc.add_footer(ask_date({name}));"),
            Self::RotateRight | Self::RotateLeft => format!(
                "doc.rotate(ask_pages({name}), {});",
                self == Self::RotateRight
            ),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    High,
    Balanced,
    Small,
    Smaller,
    Minimum,
}

impl Quality {
    pub const ALL: [Self; 5] = [
        Self::High,
        Self::Balanced,
        Self::Small,
        Self::Smaller,
        Self::Minimum,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::High => "high",
            Self::Balanced => "balanced",
            Self::Small => "small",
            Self::Smaller => "smaller",
            Self::Minimum => "minimum",
        }
    }
    pub fn level(self) -> compress::Level {
        match self {
            Self::High => compress::Level::High,
            Self::Balanced => compress::Level::Medium,
            Self::Small => compress::Level::Small,
            Self::Smaller => compress::Level::Smaller,
            Self::Minimum => compress::Level::Minimum,
        }
    }
}

// Only double-quoted literals, never Rhai's interpolated backtick strings.
// Control characters are rejected by validation before compilation.
fn quoted(s: &str) -> String {
    serde_json::to_string(s).expect("string serialization")
}

impl Step {
    pub fn label(&self) -> &'static str {
        match self {
            Self::PageNumbers => "Page numbers",
            Self::Watermark { .. } => "Watermark",
            Self::Compress { .. } => "Compress",
            Self::Rotate { .. } => "Rotate pages",
            Self::Ocr => "Recognize text",
            Self::RemoveMetadata => "Remove metadata",
            Self::SetTitle { .. } => "Set title",
            Self::SetAuthor { .. } => "Set author",
            Self::Ask { .. } => "Ask when running",
            Self::Script { .. } => "Custom script",
        }
    }
    pub fn source(&self) -> String {
        match self {
            Self::PageNumbers => "doc.add_page_numbers();".into(),
            Self::Watermark { text, percent } => {
                format!("doc.watermark({}, {percent});", quoted(text))
            }
            Self::Compress { quality } => format!("doc.compress(\"{}\");", quality.name()),
            Self::Rotate { pages, clockwise } => {
                format!("doc.rotate({}, {clockwise});", quoted(pages))
            }
            Self::Ocr => "doc.ocr();".into(),
            Self::RemoveMetadata => "doc.remove_metadata();".into(),
            Self::SetTitle { text } => format!("doc.set_title({});", quoted(text)),
            Self::SetAuthor { text } => format!("doc.set_author({});", quoted(text)),
            Self::Ask { target, label } => target.source(label),
            Self::Script { code } => code.clone(),
        }
    }
}

impl Default for Flow {
    fn default() -> Self {
        Self {
            version: 1,
            name: "Review copy".into(),
            steps: vec![
                Step::Script { code: "let pages = doc.page_count();\nprint(`Page count = ${pages}`);\nif pages > 1 {\n    doc.add_page_numbers();\n}".into() },
                Step::Watermark { text: "DRAFT".into(), percent: 20 },
                Step::Compress { quality: Quality::Balanced },
            ],
        }
    }
}

impl Flow {
    pub fn source(&self) -> String {
        self.steps
            .iter()
            .map(Step::source)
            .collect::<Vec<_>>()
            .join("\n")
    }
    pub fn validate(&self) -> Result<()> {
        self.validated_source().map(drop)
    }
    fn validated_source(&self) -> Result<String> {
        ensure!(self.version == 1, "Unsupported workflow version");
        ensure!(
            !self.name.trim().is_empty()
                && self.name.chars().count() <= 80
                && !self.name.contains(char::is_control),
            "Give this workflow a name of up to 80 characters"
        );
        ensure!(
            (1..=MAX_STEPS).contains(&self.steps.len()),
            "Choose 1 to {MAX_STEPS} actions"
        );
        for (index, step) in self.steps.iter().enumerate() {
            let valid = match step {
                Step::Watermark { text, percent } => {
                    !text.trim().is_empty()
                        && text.len() <= 256
                        && (5..=100).contains(percent)
                        && !text.contains(char::is_control)
                }
                Step::Rotate { pages, .. } => {
                    pages.len() <= 256 && !pages.contains(char::is_control)
                }
                Step::SetTitle { text } | Step::SetAuthor { text } => {
                    text.len() <= 1024 && !text.contains(char::is_control)
                }
                Step::Ask { label, .. } => {
                    !label.trim().is_empty()
                        && label.len() <= 100
                        && !label.contains(char::is_control)
                }
                Step::Script { code } => !code.trim().is_empty() && !code.contains('\0'),
                _ => true,
            };
            ensure!(valid, "Check step {} ({})", index + 1, step.label());
        }
        let source = self.source();
        ensure!(
            source.len() <= MAX_SOURCE,
            "Workflow exceeds 32 KB of Rhai code"
        );
        Ok(source)
    }
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() as u64 <= MAX_FILE, "Workflow file is too large");
        let flow: Self = serde_json::from_slice(bytes)?;
        flow.validate()?;
        Ok(flow)
    }
    pub fn encode(&self) -> Result<Vec<u8>> {
        self.validate()?;
        let bytes = serde_json::to_vec_pretty(self)?;
        ensure!(bytes.len() as u64 <= MAX_FILE, "Workflow file is too large");
        Ok(bytes)
    }
    pub fn check(&self) -> Result<()> {
        runtime::check(&self.validated_source()?)
    }
    pub fn run(&self, bytes: Vec<u8>, cancel: Arc<ocr::Cancellation>) -> Result<Output> {
        self.run_with_inputs(bytes, cancel, &Inputs::default())
    }
    pub fn run_with_inputs(
        &self,
        bytes: Vec<u8>,
        cancel: Arc<ocr::Cancellation>,
        inputs: &Inputs,
    ) -> Result<Output> {
        runtime::run(&self.validated_source()?, bytes, cancel, inputs, None)
    }
    pub fn run_interactive(
        &self,
        bytes: Vec<u8>,
        cancel: Arc<ocr::Cancellation>,
        inputs: &Inputs,
        interaction: Interaction,
    ) -> Result<Output> {
        runtime::run(
            &self.validated_source()?,
            bytes,
            cancel,
            inputs,
            Some(interaction),
        )
    }
}

pub struct Output {
    pub bytes: Vec<u8>,
    pub log: Vec<String>,
    pub changes: usize,
    pub images: Vec<Vec<u8>>,
    pub protected: bool,
}
