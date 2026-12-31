mod image;
mod mask;

pub(crate) use image::{DecodedImage, decode_image};
pub(crate) use mask::{DecodedMask, decode_mask};

use crate::InterpreterWarning;
use crate::color::ColorSpace;
use crate::function::interpolate;
use crate::x_object::image::{ImageKind, ImageXObject};
use hayro_syntax::bit_reader::BitReader;
use hayro_syntax::object::Array;
use hayro_syntax::object::dict::keys::*;
use hayro_syntax::object::stream::{
    FilterResult, ImageColorSpace, ImageDecodeParams, MAX_DECODED_BYTES, checked_image_samples,
};
use smallvec::SmallVec;
use std::{borrow::Cow, iter};

struct DecodeContext<'a> {
    decoded: FilterResult<'a>,
    width: u32,
    height: u32,
    scale_factors: (f32, f32),
    color_space: ColorSpace,
    bits_per_component: u8,
    decode_arr: SmallVec<[(f32, f32); 4]>,
}

fn decode_context<'a>(
    obj: &ImageXObject<'a>,
    target_dimension: Option<(u32, u32)>,
) -> Option<DecodeContext<'a>> {
    let dict = obj.stream.dict();
    let dict_bpc = dict
        .get::<u8>(BPC)
        .or_else(|| dict.get::<u8>(BITS_PER_COMPONENT));
    let color_space = obj.color_space.clone();
    let is_indexed = obj.color_space.as_ref().is_some_and(|cs| cs.is_indexed());

    let decode_params = ImageDecodeParams {
        is_indexed,
        bpc: dict_bpc,
        num_components: color_space.as_ref().map(|c| c.num_components()),
        target_dimension,
        width: obj.width,
        height: obj.height,
    };

    let mut decoded = obj
        .stream
        .decoded_image(&decode_params)
        .map_err(|_| (obj.warning_sink)(InterpreterWarning::ImageDecodeFailure))
        .ok()?;

    let (mut scale_x, mut scale_y) = (1.0, 1.0);

    let (width, height) = decoded
        .image_data
        .as_ref()
        .map(|d| {
            scale_x = obj.width as f32 / d.width as f32;
            scale_y = obj.height as f32 / d.height as f32;

            (d.width, d.height)
        })
        .unwrap_or((obj.width, obj.height));

    let color_space = color_space
        .or_else(|| {
            decoded
                .image_data
                .as_ref()
                .map(|i| i.color_space)
                .and_then(|c| {
                    c.and_then(|c| match c {
                        ImageColorSpace::Gray => Some(ColorSpace::device_gray()),
                        ImageColorSpace::Rgb => Some(ColorSpace::device_rgb()),
                        ImageColorSpace::Cmyk => Some(ColorSpace::device_cmyk()),
                        ImageColorSpace::Unknown(_) => None,
                    })
                })
        })
        .unwrap_or(ColorSpace::device_gray());

    let fallback_bpc = if obj.kind == ImageKind::StencilMask {
        1
    } else {
        8
    };

    let bits_per_component = decoded
        .image_data
        .as_ref()
        .map(|i| i.bits_per_component)
        .or(dict_bpc)
        .unwrap_or(fallback_bpc);

    // Check codec output too: it can differ from the declared size. Do this
    // before any direct, packed, mask or color-key path can copy or pad data.
    let Some(expected) = checked_payload(
        width,
        height,
        color_space.num_components() as usize,
        bits_per_component,
        decoded.data.len(),
    ) else {
        (obj.warning_sink)(InterpreterWarning::ImageDecodeFailure);
        return None;
    };
    if decoded.data.len() > expected {
        match &mut decoded.data {
            Cow::Borrowed(data) => *data = &data[..expected],
            Cow::Owned(data) => data.truncate(expected),
        }
    }

    let decode_arr = dict
        .get::<Array<'_>>(D)
        .or_else(|| dict.get::<Array<'_>>(DECODE))
        .map(|a| a.iter::<(f32, f32)>().collect::<SmallVec<_>>())
        .unwrap_or(color_space.default_decode_arr(bits_per_component as f32));

    Some(DecodeContext {
        decoded,
        width,
        height,
        scale_factors: (scale_x, scale_y),
        color_space,
        bits_per_component,
        decode_arr,
    })
}

fn checked_payload(
    width: u32,
    height: u32,
    components: usize,
    bits: u8,
    available: usize,
) -> Option<usize> {
    checked_image_samples(width, height, components)?;
    if !(1..=16).contains(&bits) || available == 0 {
        return None;
    }
    // Rows are aligned to whole bytes even for sub-byte samples. Tolerate
    // small truncations, but never synthesize most of a missing image.
    let stride = (width as usize)
        .checked_mul(components)?
        .checked_mul(usize::from(bits))?
        .div_ceil(8);
    let bytes = stride.checked_mul(height as usize)?;
    (bytes <= MAX_DECODED_BYTES && bytes.saturating_sub(available) <= (bytes / 8).max(32))
        .then_some(bytes)
}

#[must_use]
fn fix_image_length<T: Copy>(
    image: &mut Vec<T>,
    width: u32,
    height: &mut u32,
    filler: T,
    num_components: usize,
) -> Option<()> {
    let len = checked_image_samples(width, *height, num_components)?;
    let row_len = width as usize * num_components;

    if len <= image.len() {
        // Too much data (or just the right amount), truncate it.
        image.truncate(len);
    } else {
        // Too little data, adapt the height and pad.
        *height = image.len().div_ceil(row_len) as u32;

        if !image.len().is_multiple_of(row_len) {
            image.extend(iter::repeat_n(filler, row_len - (image.len() % row_len)));
        }
    }

    if width == 0 || *height == 0 {
        None
    } else {
        Some(())
    }
}

fn decode_u8_samples(
    data: &[u8],
    width: u32,
    height: u32,
    color_space: &ColorSpace,
    bits_per_component: u8,
    decode: &[(f32, f32)],
) -> Option<Vec<u8>> {
    let source_max = 2.0_f32.powi(bits_per_component as i32) - 1.0;
    let num_components = color_space.num_components() as usize;
    let capacity = checked_image_samples(width, height, num_components)?;
    let ranges = color_space.component_ranges();
    let indexed_hival = color_space.indexed_hival();

    let decode_component = |value: u32, index: usize| {
        let component_index = index % num_components;
        let (decode_min, decode_max) = *decode.get(component_index)?;
        let decoded = interpolate(value as f32, 0.0, source_max, decode_min, decode_max);

        if let Some(hival) = indexed_hival {
            Some((decoded + 0.5).clamp(0.0, hival as f32) as u8)
        } else {
            let (range_min, range_max) = *ranges.get(component_index)?;
            let normalized = if range_min == range_max {
                0.0
            } else {
                (decoded - range_min) / (range_max - range_min)
            };
            Some((normalized * 255.0 + 0.5) as u8)
        }
    };

    // A packed black-and-white scan has just two possible output values.
    // Use the same byte expansion as masks when both endpoints are exact.
    // Leave truncated rows to the bit reader, which pads missing samples.
    if bits_per_component == 1 && num_components == 1 {
        let (width, height) = (width as usize, height as usize);
        let endpoints = (decode_component(0, 0)?, decode_component(1, 0)?);
        if matches!(endpoints, (0, 255) | (255, 0)) && data.len() >= width.div_ceil(8) * height {
            return Some(mask::expand_bilevel(
                data,
                width,
                height,
                endpoints.0 == 255,
            ));
        }
    }

    match bits_per_component {
        1..8 | 9..16 => {
            let mut buf = Vec::with_capacity(capacity);
            for_each_sample(
                data,
                width,
                height,
                num_components,
                bits_per_component,
                |value, index| {
                    buf.push(decode_component(value, index)?);
                    Some(())
                },
            )?;

            Some(buf)
        }
        8 => Some(
            data.iter()
                .enumerate()
                .map(|(index, value)| decode_component(*value as u32, index))
                .collect::<Option<Vec<_>>>()?,
        ),
        16 => Some(
            data.chunks_exact(2)
                .enumerate()
                .map(|(index, value)| {
                    decode_component(u16::from_be_bytes([value[0], value[1]]) as u32, index)
                })
                .collect::<Option<Vec<_>>>()?,
        ),
        _ => {
            warn!("unsupported bits per component: {bits_per_component}");
            None
        }
    }
}

fn unpack_samples(
    data: &[u8],
    width: u32,
    height: u32,
    num_components: usize,
    bits_per_component: u8,
) -> Option<Vec<u16>> {
    let capacity = checked_image_samples(width, height, num_components)?;
    if capacity > MAX_DECODED_BYTES / size_of::<u16>() {
        return None;
    }

    match bits_per_component {
        1..8 | 9..16 => {
            let mut buf = Vec::with_capacity(capacity);
            for_each_sample(
                data,
                width,
                height,
                num_components,
                bits_per_component,
                |value, _| {
                    buf.push(value as u16);
                    Some(())
                },
            )?;

            Some(buf)
        }
        8 => Some(data.iter().map(|value| *value as u16).collect()),
        16 => Some(
            data.chunks_exact(2)
                .map(|value| u16::from_be_bytes([value[0], value[1]]))
                .collect(),
        ),
        _ => {
            warn!("unsupported bits per component: {bits_per_component}");
            None
        }
    }
}

fn for_each_sample(
    data: &[u8],
    width: u32,
    height: u32,
    num_components: usize,
    bits_per_component: u8,
    mut visit: impl FnMut(u32, usize) -> Option<()>,
) -> Option<()> {
    let mut reader = BitReader::new(data);
    let mut index = 0;

    for _ in 0..height {
        for _ in 0..width {
            for _ in 0..num_components {
                // See `stream_ccit_not_enough_data`, some images seemingly don't have
                // enough data, so we just pad with zeroes in this case.
                visit(reader.read(bits_per_component).unwrap_or(0), index)?;
                index += 1;
            }
        }

        reader.align();
    }

    Some(())
}

#[cfg(test)]
mod budget_tests {
    use super::*;

    #[test]
    fn rows_are_byte_aligned_and_minor_truncation_is_tolerated() {
        assert_eq!(checked_payload(9, 100, 1, 1, 199), Some(200));
        assert_eq!(checked_payload(10, 20, 3, 16, 1200), Some(1200));
        assert_eq!(checked_payload(9, 100, 1, 1, 5), None);
        assert_eq!(checked_payload(1, 1, 1, 1, 0), None);
        assert_eq!(checked_payload(10, 20, 0, 8, 10), None);
        assert_eq!(checked_payload(10, 20, 3, 0, 10), None);
    }

    #[test]
    fn validates_sample_allocations_without_allocating_a_scan() {
        let scan = 4960 * 7016 * 4;
        assert_eq!(checked_payload(4960, 7016, 4, 8, scan), Some(scan));
        assert_eq!(checked_payload(4960, 7016, 4, 16, scan * 2), None);
        assert!(unpack_samples(&[], 4960, 7016, 4, 8).is_none());
        assert_eq!(checked_payload(u32::MAX, u32::MAX, 4, 1, 1), None);
        assert_eq!(checked_payload(2, 2, usize::MAX, 8, 1), None);
    }
}
