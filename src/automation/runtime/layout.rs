use super::*;
use crate::{annotations, header_footer as hf, nup};

impl Document {
    pub(super) fn index(n: i64, count: usize) -> Result<usize> {
        ensure!(
            n >= 1 && n <= count as i64,
            "Index {n} out of range ({} items, numbered from 1)",
            count
        );
        Ok(n as usize - 1)
    }

    pub(super) fn page(&self, n: i64) -> Result<u32> {
        Self::index(n, self.count)?;
        Ok(n as u32)
    }

    pub(super) fn geometry(&self, n: i64) -> Result<([f32; 4], [f64; 6])> {
        let index = Self::index(n, self.count)?;
        annotations::page_geometry(&self.bytes)?
            .get(index)
            .copied()
            .context("Missing page geometry")
    }

    pub(super) fn rect(&self, page: i64, box_xywh: [i64; 4]) -> Result<[f32; 4]> {
        let [x, y, w, h] = box_xywh.map(|n| n as f32);
        let (bounds, _) = self.geometry(page)?;
        ensure!(
            x >= 0.
                && y >= 0.
                && w >= 1.
                && h >= 1.
                && x + w <= bounds[2] + 0.01
                && y + h <= bounds[3] + 0.01,
            "Box must fit inside page {page}. Use x, y, width and height in points from the top left."
        );
        Ok([x, y, x + w, y + h])
    }

    pub(super) fn range(&self, s: &str, all: bool) -> Result<Vec<usize>> {
        ensure!(s.len() <= 8192, "Page range too long");
        if all && s.trim().is_empty() {
            return Ok((0..self.count).collect());
        }
        ensure!(s.split(',').count() <= 256, "Use at most 256 ranges");
        pages::parse_range(s, self.count)
    }

    // parse_range normally sorts and deduplicates. Preserve explicit order
    // here and reject duplicates instead of silently losing pages.
    pub(super) fn order(&self, s: &str) -> Result<Vec<usize>> {
        let mut result = vec![];
        let mut seen = vec![false; self.count];
        for part in s.split(',') {
            for p in self.range(part, false)? {
                ensure!(!seen[p], "Page {} appears twice", p + 1);
                seen[p] = true;
                result.push(p);
            }
        }
        Ok(result)
    }

    fn structural_change(&mut self, label: &str, bytes: Vec<u8>) -> Result<()> {
        let count = content::editable(&bytes)?.get_pages().len();
        ensure!(
            (1..=10_000).contains(&count),
            "Result must have 1–10,000 pages"
        );
        self.change(label, bytes)?;
        self.count = count;
        Ok(())
    }

    pub(super) fn apply(&mut self, label: &str, op: pages::Operation) -> Result<()> {
        self.structural_change(label, pages::apply(&self.bytes, &op)?)
    }

    pub(super) fn extract(&mut self, s: &str) -> Result<()> {
        self.structural_change(
            "Extracted pages",
            pages::extract(&self.bytes, &self.order(s)?)?,
        )
    }

    pub(super) fn move_page(&mut self, page: i64, to: i64) -> Result<()> {
        let mut order: Vec<_> = (0..self.count).collect();
        let from = Self::index(page, self.count)?;
        order.remove(from);
        order.insert(Self::index(to, self.count)?, from);
        self.apply("Moved page", pages::Operation::Reorder(order))
    }

    pub(super) fn blank(&mut self, before: i64) -> Result<()> {
        let [width, height] = pages::A4;
        self.apply(
            "Inserted blank page",
            pages::Operation::InsertBlank {
                at: Self::index(before, self.count + 1)?,
                width,
                height,
            },
        )
    }

    pub(super) fn reference(&self) -> Result<&[u8]> {
        Ok(self
            .reference
            .as_ref()
            .context("Choose a reference PDF in Resources")?
            .as_slice())
    }

    pub(super) fn insert(&mut self, before: i64) -> Result<()> {
        let bytes = self.reference()?;
        ensure!(
            self.bytes.len() + bytes.len() <= viewer::MAX_FILE_BYTES as usize,
            "Combined PDFs exceed 256 MB"
        );
        self.apply(
            "Inserted reference PDF",
            pages::Operation::InsertPdf {
                at: Self::index(before, self.count + 1)?,
                bytes: bytes.to_vec(),
            },
        )
    }

    pub(super) fn crop(&mut self, s: &str, margin: i64) -> Result<()> {
        ensure!((0..=100_000).contains(&margin), "Invalid crop margin");
        self.apply(
            "Cropped pages",
            pages::Operation::Crop {
                pages: self.range(s, true)?,
                margins: [margin as f32; 4],
            },
        )
    }

    pub(super) fn resize(&mut self, s: &str, w: i64, h: i64) -> Result<()> {
        self.apply(
            "Resized pages",
            pages::Operation::Resize {
                pages: self.range(s, true)?,
                width: w as f32,
                height: h as f32,
            },
        )
    }

    pub(super) fn nup(&mut self, columns: i64, rows: i64) -> Result<()> {
        ensure!(
            (1..=4).contains(&columns) && (1..=4).contains(&rows),
            "Choose 1–4 columns and rows"
        );
        let layout = nup::Layout {
            columns: columns as usize,
            rows: rows as usize,
            ..Default::default()
        };
        self.structural_change(
            "Combined pages on sheets",
            nup::export(&self.bytes, &(0..self.count).collect::<Vec<_>>(), &layout)?,
        )
    }

    pub(super) fn stamp(&mut self, text: &str, position: hf::Position) -> Result<()> {
        let stamp = hf::Stamp {
            template: text.into(),
            position,
            ..Default::default()
        };
        self.change("Stamped margins", hf::apply(&self.bytes, &stamp)?.0)
    }

    pub(super) fn bates(&mut self, prefix: &str, start: i64, digits: i64) -> Result<()> {
        let stamp = hf::Stamp {
            kind: hf::Kind::Bates,
            position: hf::Position::BottomRight,
            template: format!("{prefix}{{bates}}"),
            start: start
                .try_into()
                .context("Use a non-negative Bates number")?,
            digits: digits.try_into().context("Choose 1–12 digits")?,
            ..Default::default()
        };
        self.change("Added Bates numbers", hf::apply(&self.bytes, &stamp)?.0)
    }

    pub(super) fn watermark(&mut self, text: &str, percent: i64) -> Result<()> {
        ensure!(
            (5..=100).contains(&percent),
            "Use an opacity of 5 to 100 percent"
        );
        ensure!(
            !text.trim().is_empty() && !text.contains(char::is_control),
            "Invalid watermark"
        );
        self.process(
            "Applied watermark",
            workflows::BatchOptions {
                watermark: text.into(),
                opacity: percent as f32 / 100.,
                ..Default::default()
            },
        )
    }

    pub(super) fn compress(&mut self, quality: &str) -> Result<()> {
        let quality = Quality::ALL
            .into_iter()
            .find(|q| q.name() == quality)
            .context("Use high, balanced, small, smaller or minimum")?;
        if let Some((bytes, _)) = crate::compress::reduce_if_smaller(&self.bytes, quality.level())?
        {
            self.change("Compressed PDF", bytes)?;
        } else {
            self.log("Skipped compression · already optimized");
        }
        Ok(())
    }

    fn image(&self) -> Result<&[u8]> {
        Ok(self
            .image
            .as_ref()
            .context("Choose an image in Resources")?
            .as_slice())
    }

    pub(super) fn add_image(&mut self, page: i64, area: [i64; 4]) -> Result<()> {
        let rect = self.rect(page, area)?;
        self.change(
            "Inserted image",
            content::add_image(&self.bytes, self.page(page)?, rect, self.image()?)?,
        )
    }

    fn image_id(&self, page: u32, n: i64) -> Result<usize> {
        let images = content::images(&self.bytes, page)?;
        Ok(images[Self::index(n, images.len())?].index)
    }

    pub(super) fn edit_image(&mut self, page: i64, n: i64, replace: bool) -> Result<()> {
        let page = self.page(page)?;
        let id = self.image_id(page, n)?;
        let edit = if replace {
            content::ImageEdit::Replace(self.image()?.to_vec())
        } else {
            content::ImageEdit::Delete
        };
        self.change(
            if replace {
                "Replaced image"
            } else {
                "Deleted image"
            },
            content::edit_image(&self.bytes, page, id, &edit)?,
        )
    }

    fn queue_png(&mut self, png: Vec<u8>) -> Result<()> {
        ensure!(
            self.images.len() < 32
                && self.images.iter().map(Vec::len).sum::<usize>() + png.len() <= 64 * 1024 * 1024,
            "PNG output limited to 32 images and 64 MB per PDF"
        );
        self.images.push(png);
        self.log(&format!("PNG {} ready to export", self.images.len()));
        Ok(())
    }

    pub(super) fn extract_image(&mut self, page: i64, n: i64) -> Result<()> {
        let page = self.page(page)?;
        self.queue_png(content::image_png(
            &self.bytes,
            page,
            self.image_id(page, n)?,
        )?)
    }

    pub(super) fn capture(&mut self, page: i64, area: [i64; 4]) -> Result<()> {
        let rect = self.rect(page, area)?;
        self.queue_png(crate::image_region::capture(
            &self.bytes,
            page as usize - 1,
            rect,
            144.,
        )?)
    }
}
