//! Local image blur with retained source pixels and a bounded appearance cache.
use anyhow::{Result, ensure};
use std::sync::{Arc, Mutex, OnceLock};

type Cache = Vec<(String, Arc<Vec<u8>>)>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RasterOptions {
    pub blur: f32,
    pub opacity: f32,
    pub border: u32,
    pub color: [u8; 3],
}
impl Default for RasterOptions {
    fn default() -> Self {
        Self {
            blur: 0.,
            opacity: 1.,
            border: 0,
            color: [35, 45, 65],
        }
    }
}
impl RasterOptions {
    fn validate(self) -> Result<()> {
        ensure!(
            self.opacity.is_finite()
                && (0.0..=1.).contains(&self.opacity)
                && (0.0..=32.).contains(&self.blur)
                && self.border <= 100,
            "Invalid image effect"
        );
        Ok(())
    }

    pub fn effective(mut self) -> Self {
        if self.border == 0 {
            self.color = Self::default().color;
        }
        self
    }
}

/// One bounded copy for the inspector. Resize premultiplied pixels, so hidden
/// colors in a PDF soft mask cannot bleed into the preview.
pub struct RasterPreview {
    base: image::RgbaImage,
    scale: f32,
    blurred: Option<(f32, image::RgbaImage)>,
}

impl RasterPreview {
    pub fn new(png: &[u8]) -> Result<Self> {
        let mut image = crate::assets::decode_png(png)?.into_rgba8();
        let (w, h) = image.dimensions();
        let scale = (300. / w as f32).min(180. / h as f32).min(1.);
        premultiply(&mut image);
        let base = if scale < 1. {
            image::imageops::thumbnail(
                &image,
                (w as f32 * scale).round().max(1.) as u32,
                (h as f32 * scale).round().max(1.) as u32,
            )
        } else {
            image
        };
        Ok(Self {
            base,
            scale,
            blurred: None,
        })
    }

    /// Returns premultiplied RGBA ready for upload. Color and opacity changes
    /// reuse the last blur, and never encode a full-size image.
    pub fn render(&mut self, options: RasterOptions) -> Result<image::RgbaImage> {
        options.validate()?;
        let mut image = if options.blur == 0. {
            self.base.clone()
        } else {
            if self
                .blurred
                .as_ref()
                .is_none_or(|(r, _)| *r != options.blur)
            {
                let mut pixels = self.base.clone();
                blur_pixels(&mut pixels, options.blur * self.scale);
                self.blurred = Some((options.blur, pixels));
            }
            self.blurred.as_ref().unwrap().1.clone()
        };
        let (w, h) = image.dimensions();
        let border = (options.border as f32 * self.scale).min(w.min(h) as f32 / 2.);
        let [r, g, b] = options.color;
        for (x, y, pixel) in image.enumerate_pixels_mut() {
            let distance = x.min(w - 1 - x).min(y.min(h - 1 - y));
            // A one-pixel border on a large original covers part of a preview pixel.
            let coverage = (border - distance as f32).clamp(0., 1.);
            for (c, edge) in pixel.0.iter_mut().zip([r, g, b, 255]) {
                *c = ((*c as f32 * (1. - coverage) + edge as f32 * coverage) * options.opacity)
                    .round() as u8;
            }
        }
        Ok(image)
    }
}

/// Bake the chosen appearance into a full-size PNG only on Apply.
pub fn raster(png: &Arc<Vec<u8>>, options: RasterOptions) -> Result<Vec<u8>> {
    options.validate()?;
    let mut image = crate::assets::decode_png(png)?.into_rgba8();
    if options.blur > 0. {
        premultiply(&mut image);
        blur_pixels(&mut image, options.blur);
        unpremultiply(&mut image);
    }
    let (w, h) = image.dimensions();
    let border = options.border.min(w / 2).min(h / 2);
    for (x, y, pixel) in image.enumerate_pixels_mut() {
        if x < border || y < border || x >= w - border || y >= h - border {
            *pixel = image::Rgba([options.color[0], options.color[1], options.color[2], 255]);
        }
        pixel[3] = (pixel[3] as f32 * options.opacity).round() as u8;
    }
    let mut output = std::io::Cursor::new(Vec::new());
    image.write_to(&mut output, image::ImageFormat::Png)?;
    ensure!(
        output.get_ref().len() <= crate::assets::MAX_ASSET_BYTES,
        "Adjusted image exceeds the asset size limit"
    );
    Ok(output.into_inner())
}

// Three separable box passes approximate a Gaussian. A box of radius r has
// variance r(r+1)/3. Interpolate adjacent radii to keep half-pixel steps
// distinct, including at small preview scales. Only two scan lines are needed.
fn blur_pixels(image: &mut image::RgbaImage, sigma: f32) {
    let variance = sigma * sigma;
    let radius = ((variance + 0.25).sqrt() - 0.5).floor() as usize;
    let r = radius as f32;
    let fraction = (variance - r * (r + 1.)) / (2. * (r + 1.));
    let inner = (1. - fraction) / (2. * r + 1.);
    let outer = fraction / (2. * r + 3.);
    let (w, h) = image.dimensions();
    let mut a = vec![[0.; 4]; w.max(h) as usize];
    let mut b = a.clone();
    let pass = |input: &[[f32; 4]], output: &mut [[f32; 4]]| {
        let last = input.len() - 1;
        let mut sum = input[0].map(|v| v * (r + 1.));
        for offset in 1..=radius {
            for (s, v) in sum.iter_mut().zip(input[offset.min(last)]) {
                *s += v;
            }
        }
        for (i, pixel) in output.iter_mut().enumerate() {
            let left = input[i.saturating_sub(radius + 1)];
            let right = input[(i + radius + 1).min(last)];
            let leaving = input[i.saturating_sub(radius)];
            for c in 0..4 {
                pixel[c] = sum[c] * inner + (sum[c] + left[c] + right[c]) * outer;
                sum[c] += right[c] - leaving[c];
            }
        }
    };
    for (lines, length, step, stride) in [(h, w, w, 1), (w, h, 1, w)] {
        let a = &mut a[..length as usize];
        let b = &mut b[..length as usize];
        let pixels = image.as_mut().as_chunks_mut::<4>().0;
        for line in 0..lines {
            let index = |i: usize| (line * step) as usize + i * stride as usize;
            for (i, p) in a.iter_mut().enumerate() {
                *p = pixels[index(i)].map(f32::from);
            }
            pass(a, b);
            pass(b, a);
            pass(a, b);
            for (i, p) in b.iter().enumerate() {
                pixels[index(i)] = p.map(|c| c.round() as u8);
            }
        }
    }
}

fn premultiply(image: &mut image::RgbaImage) {
    // Blur premultiplied colors so transparent pixels do not introduce dark halos.
    for pixel in image.pixels_mut() {
        for channel in 0..3 {
            pixel[channel] = ((pixel[channel] as u16 * pixel[3] as u16 + 127) / 255) as u8;
        }
    }
}

fn unpremultiply(image: &mut image::RgbaImage) {
    for pixel in image.pixels_mut() {
        if pixel[3] > 0 {
            for channel in 0..3 {
                pixel[channel] = ((pixel[channel] as u32 * 255 + pixel[3] as u32 / 2)
                    / pixel[3] as u32)
                    .min(255) as u8;
            }
        }
    }
}

pub fn blurred(png: &Arc<Vec<u8>>, radius: f32) -> Result<Arc<Vec<u8>>> {
    ensure!(
        radius.is_finite() && (0.0..=32.).contains(&radius),
        "Blur must be between 0 and 32 pixels"
    );
    if radius == 0. {
        return Ok(png.clone());
    }
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(Vec::new()));
    let key = format!("{}:{radius}", crate::identity::fingerprint(png));
    if let Some((_, result)) = cache.lock().unwrap().iter().find(|(k, _)| k == &key) {
        return Ok(result.clone());
    }
    let mut image = crate::assets::decode_png(png)?.into_rgba8();
    premultiply(&mut image);
    let mut image = image::imageops::fast_blur(&image, radius);
    unpremultiply(&mut image);
    let mut output = std::io::Cursor::new(Vec::new());
    image.write_to(&mut output, image::ImageFormat::Png)?;
    let result = Arc::new(output.into_inner());
    ensure!(
        result.len() <= crate::assets::MAX_ASSET_BYTES,
        "Blurred image exceeds the asset size limit"
    );
    Ok(cache_result(cache, key, result))
}

fn cache_result(cache: &Mutex<Cache>, key: String, result: Arc<Vec<u8>>) -> Arc<Vec<u8>> {
    let mut cache = cache.lock().unwrap();
    // Rendering and export can compute the same effect concurrently. Recheck
    // after that work so all callers reuse the winner and retain only one copy.
    if let Some((_, existing)) = cache.iter().find(|(k, _)| k == &key) {
        return existing.clone();
    }
    while !cache.is_empty()
        && (cache.len() >= 8
            || cache.iter().map(|(_, p)| p.len()).sum::<usize>() + result.len() > 32 * 1024 * 1024)
    {
        cache.remove(0);
    }
    cache.push((key, result.clone()));
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;

    #[test]
    fn simultaneous_cache_misses_publish_one_shared_result() {
        let cache = Mutex::new(Cache::new());
        let ready = Barrier::new(8);
        let results = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..8)
                .map(|_| {
                    scope.spawn(|| {
                        // Every worker has already missed and computed its own
                        // result before any worker can publish to the cache.
                        let computed = Arc::new(vec![17; 4096]);
                        let allocation = Arc::downgrade(&computed);
                        ready.wait();
                        let shared = cache_result(&cache, "same-effect".into(), computed);
                        (shared, allocation)
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|handle| handle.join().unwrap())
                .collect::<Vec<_>>()
        });
        assert_eq!(cache.lock().unwrap().len(), 1);
        assert!(
            results
                .iter()
                .all(|(shared, _)| Arc::ptr_eq(shared, &results[0].0))
        );
        assert_eq!(
            results
                .iter()
                .filter(|(_, computed)| computed.upgrade().is_some())
                .count(),
            1,
            "All losing computations release their buffers"
        );
    }
}
