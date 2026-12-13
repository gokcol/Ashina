use super::*;
use crate::{
    annotations::{self, Annotation, Kind, Markup, Style},
    compare, document, redact,
};
use hayro::{hayro_interpret::InterpreterCache, hayro_syntax::Pdf};

fn pdf(bytes: &[u8]) -> Result<Pdf> {
    Pdf::new(bytes.to_vec()).map_err(|e| anyhow::anyhow!("Could not inspect PDF: {e:?}"))
}

impl Document {
    pub(super) fn read_property(&self, index: usize) -> Result<String> {
        Ok(properties::read(&self.bytes)?.metadata.fields[index].clone())
    }

    // Stream pages unless comparison explicitly needs both complete texts.
    fn visit_text(
        &self,
        bytes: &[u8],
        mut visit: impl FnMut(usize, viewer::PageText) -> Result<bool>,
    ) -> Result<()> {
        let pdf = pdf(bytes)?;
        let cache = InterpreterCache::new();
        for (n, p) in pdf.pages().iter().enumerate() {
            self.check()?;
            let text = viewer::extract_page(p, &cache);
            ensure!(
                !text.limited,
                "Text extraction incomplete on page {}",
                n + 1
            );
            if !visit(n, text)? {
                break;
            }
        }
        Ok(())
    }

    pub(super) fn page_text(&self, page: i64) -> Result<String> {
        let index = Self::index(page, self.count)?;
        let pdf = pdf(&self.bytes)?;
        let page = pdf.pages().get(index).context("Missing page")?;
        let text = viewer::extract_page(page, &InterpreterCache::new());
        ensure!(
            !text.limited && text.text.len() <= 8192,
            "Page text exceeds the script limit. Use contains() or count_text()."
        );
        Ok(text.text)
    }

    pub(super) fn find(&self, needle: Option<&str>) -> Result<bool> {
        if let Some(text) = needle {
            return Ok(self.find_page(text)? > 0);
        }
        let mut found = false;
        self.visit_text(&self.bytes, |_, page| {
            found = !page.text.trim().is_empty();
            Ok(!found)
        })?;
        Ok(found)
    }

    pub(super) fn find_page(&self, needle: &str) -> Result<i64> {
        ensure!(!needle.is_empty(), "Enter text to find");
        let mut found = 0;
        self.visit_text(&self.bytes, |i, page| {
            if page.text.contains(needle) {
                found = i as i64 + 1;
            }
            Ok(found == 0)
        })?;
        Ok(found)
    }

    pub(super) fn count_text(&self, needle: &str) -> Result<i64> {
        ensure!(!needle.is_empty(), "Enter text to find");
        let mut count = 0;
        self.visit_text(&self.bytes, |_, page| {
            count += page.text.matches(needle).count() as i64;
            Ok(true)
        })?;
        Ok(count)
    }

    pub(super) fn add_text(
        &mut self,
        page: i64,
        text: &str,
        rect: [i64; 4],
        size: i64,
    ) -> Result<()> {
        self.change(
            "Added text",
            content::add_text(
                &self.bytes,
                self.page(page)?,
                text,
                rect.map(|v| v as f32),
                size as f32,
                [0.; 3],
            )?,
        )
    }

    pub(super) fn replace_text(&mut self, find: &str, replacement: &str) -> Result<i64> {
        ensure!(
            !find.is_empty() && !replacement.contains(['\n', '\r']),
            "Enter search text and a single-line replacement"
        );
        if find == replacement {
            return Ok(0);
        }
        let mut count = 0;
        let mut edited = None;
        let mut runs_left = 256;
        for page in 1..=self.count as u32 {
            self.check()?;
            // Work backwards so that a new font or additional operators at
            // the end of a page cannot invalidate earlier operator indices.
            for run in document::text_runs(&self.bytes, page)?.into_iter().rev() {
                let n = run.text.matches(find).count();
                if n == 0 {
                    continue;
                }
                self.check()?;
                ensure!(runs_left > 0, "Replace at most 256 text runs in one call");
                runs_left -= 1;
                ensure!(
                    run.text.len() - n * find.len() + n * replacement.len() <= 32768,
                    "Replacement too long"
                );
                let updated = run.text.replace(find, replacement);
                let input = edited.as_ref().unwrap_or(&self.bytes);
                edited = Some(document::replace_text_object(
                    input,
                    page,
                    run.operator_index,
                    &run.text,
                    &updated,
                )?);
                count += n as i64;
            }
        }
        if let Some(bytes) = edited {
            self.change(&format!("Replaced {count} matches in editable runs"), bytes)?;
        } else {
            self.log("No matches in editable text runs. Scans or text split across runs may need manual editing.");
        }
        Ok(count)
    }

    pub(super) fn recognize(&mut self, pages: Option<Vec<usize>>) -> Result<()> {
        if let Some((bytes, _)) =
            ocr::recognize_optional(&self.bytes, pages.as_deref(), &self.cancel, &|_| {})?
        {
            self.change("Recognized text", bytes)?;
        } else {
            self.log("Skipped OCR · already searchable");
        }
        Ok(())
    }

    pub(super) fn redact_area(&mut self, page: i64, area: [i64; 4]) -> Result<()> {
        let rect = self.rect(page, area)?;
        self.redact(&[redact::Area {
            page: page as usize - 1,
            rect,
        }])
    }

    fn redact(&mut self, areas: &[redact::Area]) -> Result<()> {
        let options = redact::Options {
            method: redact::Method::Flatten,
            ..Default::default()
        };
        let (bytes, report) = redact::apply(&self.bytes, areas, &options)?;
        self.change(&format!("Redacted {} pages. Verify the visible result and remove hidden data before sharing.",report.pages),bytes)
    }

    pub(super) fn mark_text(&mut self, needle: &str, redacting: bool) -> Result<i64> {
        ensure!(!needle.trim().is_empty(), "Enter text to find");
        let mut matches = 0;
        let mut areas = vec![];
        let mut marks = vec![];
        let mut total = 0;
        self.visit_text(&self.bytes, |page, text| {
            let hits = text.find_with(
                needle,
                page,
                viewer::SearchOptions {
                    case_sensitive: true,
                    whole_word: false,
                },
            );
            ensure!(
                hits.len() < 1000,
                "Too many search matches on page {}",
                page + 1
            );
            for hit in hits {
                matches += 1;
                total += hit.rects.len();
                ensure!(
                    !hit.rects.is_empty() && matches <= 1000 && total <= 20_000,
                    "Unlocated or excessive matches. Use a more specific search."
                );
                if redacting {
                    for [x, y, r, b] in hit.rects {
                        areas.push(redact::Area {
                            page,
                            rect: [x - 1., y - 1., r + 1., b + 1.],
                        });
                    }
                } else {
                    let bounds = annotations::bounds(
                        &hit.rects
                            .iter()
                            .flat_map(|r| [[r[0], r[1]], [r[2], r[3]]])
                            .collect::<Vec<_>>(),
                    );
                    // Markup quads are normalized within their annotation.
                    let [left, top, right, bottom] = bounds;
                    let (w, h) = (right - left, bottom - top);
                    ensure!(w > 0. && h > 0., "Missing highlight bounds");
                    let quads = hit
                        .rects
                        .into_iter()
                        .filter(|r| r[2] > r[0] && r[3] > r[1])
                        .map(|[x, y, r, b]| {
                            [(x - left) / w, (y - top) / h, (r - left) / w, (b - top) / h]
                        })
                        .collect();
                    let style = Style {
                        color: [1., 0.8, 0.],
                        opacity: 0.4,
                        ..Default::default()
                    };
                    marks.push(Annotation::new(
                        page,
                        bounds,
                        Kind::Markup {
                            kind: Markup::Highlight,
                            quads,
                        },
                        style,
                    ));
                }
            }
            Ok(true)
        })?;
        if matches == 0 {
            self.log("No searchable matches. Scanned images need OCR first.");
        } else if redacting {
            self.redact(&areas)?;
        } else {
            let mut all = annotations::load(&content::editable(&self.bytes)?);
            all.extend(marks);
            self.change("Highlighted text", annotations::export(&self.bytes, &all)?)?;
        }
        Ok(matches)
    }

    fn comparison_text(&self, bytes: &[u8]) -> Result<Vec<viewer::PageText>> {
        let mut pages = vec![];
        let mut glyphs = 0;
        self.visit_text(bytes, |_, text| {
            glyphs += text.glyphs.len();
            ensure!(
                glyphs <= 1_000_000,
                "Use visual comparison for very large documents"
            );
            pages.push(text);
            Ok(true)
        })?;
        Ok(pages)
    }

    pub(super) fn compare(&mut self, visual: bool) -> Result<i64> {
        let reference = self.reference()?;
        let changes = if visual {
            compare::visual::compare(
                &compare::visual::Document::new(reference)?,
                &compare::visual::Document::new(&self.bytes)?,
                |_, _| !self.cancel.is_cancelled(),
            )?
        } else {
            let old = self.comparison_text(reference)?;
            let new = self.comparison_text(&self.bytes)?;
            if old.iter().chain(&new).all(|p| p.text.trim().is_empty()) {
                self.log("Both documents lack searchable text. Use compare_visual() for scans.");
            }
            compare::compare(&old, &new).map_err(anyhow::Error::msg)?
        };
        self.log(&format!(
            "{} differences · {} (reference → current)",
            if visual { "Visual" } else { "Text" },
            changes.len()
        ));
        for item in changes.iter().take(20) {
            let detail = if visual {
                String::new()
            } else {
                format!(" · {} → {}", item.old_text(), item.new_text())
            };
            self.log(&format!(
                "Page {} · {:?}{detail}",
                item.page() + 1,
                item.kind
            ));
        }
        Ok(changes.len() as i64)
    }
}
