//! Local script library. IDs are independent of editable names. Built-ins keep stable
//! IDs so a customized starter can be reset without touching other scripts.
use super::*;
use anyhow::{Result, ensure};
use std::collections::HashSet;

const FILE: &str = "scripts.json";
const FIRST_CUSTOM: u64 = 1000;
static STARTERS: std::sync::LazyLock<Vec<Entry>> = std::sync::LazyLock::new(starters);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Entry {
    pub id: u64,
    pub enabled: bool,
    #[serde(default)]
    pub favorite: bool,
    pub flow: Flow,
}

pub(super) fn step_name(s: &Step) -> &'static str {
    if let Step::Script { code } = s {
        match code
            .strip_prefix("doc.")
            .and_then(|c| c.split_once('('))
            .map(|(name, _)| name)
        {
            Some("insert_blank") => "Insert blank page",
            Some("reset_crop") => "Restore crop",
            Some("crop_pages") => "Crop pages",
            Some("resize_pages") => "Resize pages",
            Some("delete_pages") => "Delete pages",
            Some("reorder_pages") => "Reorder pages",
            Some("rotate") => "Rotate pages",
            Some("add_header") => "Add header",
            Some("add_footer") => "Add footer",
            Some("remove_headers_footers") => "Remove headers and footers",
            Some("remove_watermarks") => "Remove watermarks",
            Some("clear_form") => "Clear form",
            Some("flatten_form") => "Flatten form",
            Some("flatten_document") => "Flatten document",
            Some("ocr_pages") => "Recognize text",
            Some("set_title" | "set_author" | "set_keywords" | "set_subject") => {
                "Update properties"
            }
            _ if code.contains("doc.add_page_numbers(") => "Number multi-page documents",
            _ => "Custom action",
        }
    } else {
        s.label()
    }
}

impl Entry {
    pub(super) fn symbol(&self) -> &'static str {
        if self.flow.steps == STARTERS[0].flow.steps {
            return "review_copy_script";
        }
        match &self.flow.steps[0] {
            Step::PageNumbers => "hf_page_numbers",
            Step::Compress { .. } => "shrink",
            Step::Watermark { .. } => "watermark",
            Step::Rotate {
                clockwise: true, ..
            } => "rotate_script",
            Step::Rotate { .. } => "rotate_left_script",
            Step::Ocr => "ocr",
            Step::RemoveMetadata => "sharing_copy",
            Step::SetAuthor { .. } => "my_details",
            Step::SetTitle { .. } => "page_text",
            Step::Ask { .. } => "ask_script",
            Step::Script { code } => {
                for (needle, icon) in [
                    ("add_page_numbers(", "hf_page_numbers"),
                    ("watermark(", "watermark"),
                    ("ocr(", "ocr"),
                    ("compress(", "shrink"),
                    ("compare_", "compare"),
                    ("rotate(", "rotate_script"),
                    ("_field(", "ask_script"),
                    ("add_note(", "review_comments"),
                    ("_image(", "add_image"),
                    ("redact_", "redact"),
                    ("has_text(", "find"),
                    ("page_count(", "find"),
                    ("_pages(", "sidebar"),
                ] {
                    if code.contains(needle) {
                        return icon;
                    }
                }
                "automations"
            }
        }
    }
    pub fn built_in(&self) -> bool {
        self.id < FIRST_CUSTOM
    }
    pub fn summary(&self) -> String {
        if let Some(original) = STARTERS.iter().find(|s| s.flow.steps == self.flow.steps) {
            return match original.id {
                1 => "Number multi-page PDFs, add a DRAFT watermark and try balanced compression.",
                2 => "Recognize text on scanned pages, then compress images at high quality.",
                3 => "Reduce image quality for a smaller file. Keep the original size if compression offers no savings.",
                4 => "Add the page number and total at the bottom of every page.",
                5 => "Clear document metadata. Comments, attachments and page content remain.",
                6 => "Add an INTERNAL USE ONLY watermark if the PDF contains the exact text CONFIDENTIAL.",
                7 => "Turn page 1 clockwise by 90°. Leave the remaining pages unchanged.",
                8 => "Report the page count and whether any page has searchable text. Leave the PDF unchanged.",
                _ => "Review the steps before running.",
            }.into();
        }
        let mut actions = self
            .flow
            .steps
            .iter()
            .take(4)
            .map(step_name)
            .collect::<Vec<_>>();
        if self.flow.steps.len() > 4 {
            actions.push("…");
        }
        actions.join(" → ")
    }
}

fn starter(id: u64, name: &str, steps: Vec<Step>) -> Entry {
    Entry {
        id,
        enabled: true,
        favorite: false,
        flow: Flow {
            version: 1,
            name: name.into(),
            steps,
        },
    }
}

fn starters() -> Vec<Entry> {
    let script = |source: &str| Step::Script {
        code: source.into(),
    };
    let compress = |quality| Step::Compress { quality };
    vec![
        Entry {
            id: 1,
            enabled: true,
            favorite: false,
            flow: Flow::default(),
        },
        starter(
            2,
            "Searchable archive",
            vec![Step::Ocr, compress(Quality::High)],
        ),
        starter(3, "Smaller email copy", vec![compress(Quality::Small)]),
        starter(4, "Number all pages", vec![Step::PageNumbers]),
        starter(5, "Remove document metadata", vec![Step::RemoveMetadata]),
        starter(
            6,
            "Flag confidential documents",
            vec![script(
                r#"if doc.contains("CONFIDENTIAL") {
    doc.watermark("INTERNAL USE ONLY", 20);
} else {
    print("No match. PDF unchanged.");
}"#,
            )],
        ),
        starter(
            7,
            "Rotate the first page",
            vec![Step::Rotate {
                pages: "1".into(),
                clockwise: true,
            }],
        ),
        starter(
            8,
            "Check for searchable text",
            vec![script(
                r#"let pages = doc.page_count();
print(`Page count = ${pages}`);
if doc.has_text() {
    print("Found searchable text.");
} else {
    print("No searchable text. Try Searchable archive.");
}"#,
            )],
        ),
    ]
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Data {
    version: u8,
    next_id: u64,
    entries: Vec<Entry>,
}

impl Default for Data {
    fn default() -> Self {
        Self {
            version: 1,
            next_id: FIRST_CUSTOM,
            entries: STARTERS.clone(),
        }
    }
}

impl Data {
    fn validate(&self) -> Result<()> {
        ensure!(
            self.version == 1 && self.next_id >= FIRST_CUSTOM,
            "Unsupported script library"
        );
        let mut ids = HashSet::new();
        let mut names = HashSet::new();
        for item in &self.entries {
            item.flow.validate()?;
            ensure!(
                item.id < self.next_id && ids.insert(item.id),
                "Invalid script ID"
            );
            ensure!(
                names.insert(item.flow.name.trim().to_lowercase()),
                "A script with this name already exists"
            );
        }
        let builtins = &*STARTERS;
        ensure!(
            builtins.iter().all(|s| ids.contains(&s.id))
                && self.entries.iter().filter(|e| e.built_in()).count() == builtins.len(),
            "Unexpected built-in script list"
        );
        Ok(())
    }

    fn item(&mut self, id: u64) -> Result<&mut Entry> {
        self.entries
            .iter_mut()
            .find(|e| e.id == id)
            .ok_or_else(|| anyhow::anyhow!("Script no longer available"))
    }
}

#[derive(Default)]
pub(super) struct Catalog {
    path: PathBuf,
    data: Data,
    pub(super) shortcuts: Vec<Shortcut>,
}

fn shortcuts(data: &Data) -> Vec<Shortcut> {
    let mut rows: Vec<_> = data
        .entries
        .iter()
        .filter(|e| e.enabled)
        .map(|e| Shortcut {
            id: e.id,
            name: e.flow.name.clone(),
            symbol: e.symbol(),
            favorite: e.favorite,
        })
        .collect();
    rows.sort_by_key(|r| !r.favorite);
    rows
}
impl Catalog {
    pub fn load(path: PathBuf) -> Result<Self> {
        let data: Data = preferences::load(&path, FILE)?;
        data.validate()?;
        Ok(Self {
            path,
            shortcuts: shortcuts(&data),
            data,
        })
    }

    pub fn entries(&self) -> &[Entry] {
        &self.data.entries
    }
    pub fn get(&self, id: u64) -> Option<&Entry> {
        self.entries().iter().find(|e| e.id == id)
    }

    // Commit a complete, validated snapshot before exposing it in the UI.
    fn change<T>(&mut self, edit: impl FnOnce(&mut Data) -> Result<T>) -> Result<T> {
        ensure!(
            !self.path.as_os_str().is_empty(),
            "The script library is unavailable"
        );
        let mut updated = self.data.clone();
        let value = edit(&mut updated)?;
        updated.validate()?;
        ensure!(
            preferences::load::<Data>(&self.path, FILE)? == self.data,
            "The library changed in another window. Reopen it before saving."
        );
        preferences::save(&self.path, FILE, &updated)?;
        self.shortcuts = shortcuts(&updated);
        self.data = updated;
        Ok(value)
    }

    pub fn unique_name(&self, name: &str) -> String {
        let mut label: String = name.trim().chars().take(80).collect();
        if label.is_empty() {
            label = "Untitled".into();
        }
        let mut candidate = label.clone();
        for n in 2.. {
            if self
                .entries()
                .iter()
                .all(|e| e.flow.name.trim().to_lowercase() != candidate.to_lowercase())
            {
                return candidate;
            }
            let suffix = format!(" {n}");
            candidate = label.chars().take(80 - suffix.len()).collect();
            candidate.push_str(&suffix);
        }
        unreachable!()
    }

    pub fn save(&mut self, id: Option<u64>, mut flow: Flow, enabled: bool) -> Result<u64> {
        flow.name = flow.name.trim().into();
        if enabled {
            flow.check()?;
        }
        self.change(|data| {
            if let Some(id) = id {
                let e = data.item(id)?;
                e.flow = flow;
                e.enabled = enabled;
                return Ok(id);
            }
            let id = data.next_id;
            data.next_id = id
                .checked_add(1)
                .ok_or_else(|| anyhow::anyhow!("Script library full"))?;
            data.entries.insert(
                0,
                Entry {
                    id,
                    enabled,
                    favorite: false,
                    flow,
                },
            );
            Ok(id)
        })
    }

    pub fn favorite(&mut self, id: u64) -> Result<()> {
        self.change(|data| {
            let e = data.item(id)?;
            e.favorite = !e.favorite;
            Ok(())
        })
    }
    pub fn toggle(&mut self, id: u64) -> Result<()> {
        self.change(|data| {
            let item = data.item(id)?;
            if !item.enabled {
                item.flow.check()?;
            }
            item.enabled = !item.enabled;
            Ok(())
        })
    }

    pub fn rename(&mut self, id: u64, name: &str) -> Result<()> {
        self.change(|data| {
            data.item(id)?.flow.name = name.trim().into();
            Ok(())
        })
    }

    pub fn duplicate(&mut self, id: u64) -> Result<u64> {
        let e = self
            .get(id)
            .ok_or_else(|| anyhow::anyhow!("Choose a script"))?;
        let mut flow = e.flow.clone();
        let base: String = flow.name.chars().take(75).collect();
        flow.name = self.unique_name(&format!("{base} copy"));
        self.save(None, flow, e.enabled)
    }

    pub fn restore(&mut self, id: u64) -> Result<()> {
        let mut original = starters()
            .into_iter()
            .find(|e| e.id == id)
            .ok_or_else(|| anyhow::anyhow!("Only built-in scripts can be restored"))?;
        if self
            .entries()
            .iter()
            .any(|e| e.id != id && e.flow.name.to_lowercase() == original.flow.name.to_lowercase())
        {
            original.flow.name = self.unique_name(&original.flow.name);
        }
        self.change(|data| {
            let entry = data.item(id)?;
            entry.flow = original.flow;
            Ok(())
        })
    }

    pub fn remove(&mut self, id: u64) -> Result<()> {
        self.change(|data| {
            ensure!(
                !data.item(id)?.built_in(),
                "Built-in scripts can be disabled or restored"
            );
            data.entries.retain(|e| e.id != id);
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_library_lifecycle_survives_a_restart() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let load = || Catalog::load(dir.path().into());
        let mut catalog = load()?;
        let count = catalog.entries().len();
        assert_eq!(count, 8);
        for item in catalog.entries() {
            item.flow.check()?;
        }
        let original = catalog.get(1).unwrap().flow.clone();
        let id = catalog.duplicate(1)?;
        catalog.rename(id, "  İç inceleme  ")?;
        catalog.toggle(id)?;
        catalog.toggle(1)?;
        catalog.rename(1, "Changed starter")?;
        assert!(catalog.rename(id, "changed starter").is_err());
        assert!(catalog.rename(id, " ").is_err());
        let mut reopened = load()?;
        let e = reopened.get(id).unwrap();
        assert!(!e.enabled);
        assert_eq!(e.flow.name, "İç inceleme");
        assert_eq!(e.flow.steps, original.steps);
        assert!(reopened.remove(1).is_err());
        reopened.restore(1)?;
        assert!(!reopened.get(1).unwrap().enabled);
        assert_eq!(reopened.get(1).unwrap().flow, original);
        reopened.toggle(id)?;
        let mut edit = reopened.get(id).unwrap().flow.clone();
        edit.steps = vec![Step::PageNumbers];
        reopened.save(Some(id), edit.clone(), true)?;
        assert_eq!(load()?.get(id).unwrap().flow, edit);
        reopened.remove(id)?;
        assert_eq!(load()?.entries().len(), count);
        assert!(load()?.get(id).is_none());
        Ok(())
    }

    #[test]
    fn script_library_handles_bad_imports_and_stale_writers_without_data_loss() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let load = || Catalog::load(dir.path().into());
        let mut stale = load()?;
        let mut fresh = load()?;
        let flow = Flow {
            name: "Broken import".into(),
            steps: vec![Step::Script {
                code: "let n = ;".into(),
            }],
            ..Flow::default()
        };
        let id = fresh.save(None, flow, false)?;
        assert!(fresh.toggle(id).is_err());
        assert!(!load()?.get(id).unwrap().enabled);
        assert!(stale.rename(1, "Stale").is_err());
        assert_eq!(stale.get(1).unwrap().flow.name, "Review copy");
        let path = dir.path().join(FILE);
        std::fs::write(&path, b"invalid")?;
        assert!(load().is_err());
        assert!(fresh.remove(id).is_err());
        assert_eq!(std::fs::read(&path)?, b"invalid");
        Ok(())
    }

    #[test]
    fn default_scripts_work_on_a_searchable_pdf() -> Result<()> {
        use mypdf_milestone0::{content, convert, ocr};
        let bytes = content::add_text(
            &convert::blank(595., 842.)?,
            1,
            "CONFIDENTIAL sample document for testing",
            [46., 70., 490., 50.],
            14.,
            [0.; 3],
        )?;
        for entry in starters() {
            if entry.id == 2 && !ocr::available() {
                continue;
            }
            let out = entry.flow.run(bytes.clone(), Arc::default())?;
            assert_eq!(content::editable(&out.bytes)?.get_pages().len(), 1);
            match entry.id {
                2 => assert!(out.log.iter().any(|line| line.contains("Skipped OCR"))),
                6 => assert!(
                    out.log
                        .iter()
                        .any(|line| line.contains("Applied watermark"))
                ),
                8 => assert_eq!(bytes, out.bytes),
                _ => {}
            }
        }
        Ok(())
    }
}
