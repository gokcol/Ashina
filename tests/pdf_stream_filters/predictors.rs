use crate::{cases, check_both, check_viewer, encode};
use lopdf::{Object, Stream, dictionary, filters::png};
use proptest::prelude::*;

// TIFF operates on samples, including packed sub-byte samples. PNG always
// differences bytes, even for 16-bit images.
struct Raster {
    columns: usize,
    colors: usize,
    bits: usize,
}

impl Raster {
    fn pack(&self, samples: &[u16], difference: bool) -> Vec<u8> {
        let mut out = Vec::new();
        for row in samples.chunks_exact(self.columns * self.colors) {
            let mut packed = vec![0; (row.len() * self.bits).div_ceil(8)];
            for (i, &sample) in row.iter().enumerate() {
                let value = if difference && i >= self.colors {
                    sample.wrapping_sub(row[i - self.colors])
                } else {
                    sample
                };
                for bit in 0..self.bits {
                    let pos = i * self.bits + bit;
                    let digit = (value >> (self.bits - bit - 1)) & 1;
                    packed[pos / 8] |= (digit as u8) << (7 - pos % 8);
                }
            }
            out.extend(packed);
        }
        out
    }

    fn png(&self, bytes: &[u8], predictor: usize) -> Vec<u8> {
        let stride = (self.columns * self.colors * self.bits).div_ceil(8);
        let bpp = (self.colors * self.bits).div_ceil(8);
        let mut out = Vec::new();
        let zeros = vec![0; stride];
        let mut previous = zeros.as_slice();
        for (index, row) in bytes.chunks_exact(stride).enumerate() {
            let tag = if predictor == 15 {
                index % 5
            } else {
                predictor - 10
            };
            out.push(tag as u8);
            let mut encoded = row.to_vec();
            png::encode_row((tag as u8).try_into().unwrap(), bpp, previous, &mut encoded);
            out.extend(encoded);
            previous = row;
        }
        out
    }

    fn check(&self, samples: &[u16], early: bool) {
        let raw = self.pack(samples, false);
        for predictor in [1, 2, 10, 11, 12, 13, 14, 15] {
            let filtered = match predictor {
                1 => raw.clone(),
                2 => self.pack(samples, true),
                _ => self.png(&raw, predictor),
            };
            for (name, encoded) in [
                ("FlateDecode", encode::flate(&filtered, 6)),
                ("LZWDecode", encode::lzw(&filtered, early)),
            ] {
                let mut params = dictionary! {
                    "Predictor"=>predictor as i64, "Columns"=>self.columns as i64,
                    "Colors"=>self.colors as i64, "BitsPerComponent"=>self.bits as i64
                };
                if name == "LZWDecode" {
                    params.set("EarlyChange", i64::from(early));
                }
                check_both(
                    Stream::new(
                        dictionary! {
                            "Filter"=>name, "DecodeParms"=>params.clone()
                        },
                        encoded.clone(),
                    ),
                    &raw,
                );
                // DecodeParms arrays align with filters, including null placeholders.
                if predictor == 15 {
                    check_viewer(
                        Stream::new(
                            dictionary! {
                                "Filter"=>vec!["ASCII85Decode".into(), name.into()],
                                "DecodeParms"=>vec![Object::Null, params.into()]
                            },
                            encode::ascii85(&encoded),
                        ),
                        &raw,
                    );
                }
            }
        }
    }
}

proptest! {
    #![proptest_config(cases(32))]

    #[test]
    fn sample_and_byte_predictors(
        (columns, colors, bits, samples) in
            (1..21usize, 1..=4usize, prop::sample::select(vec![1usize, 2, 4, 8, 16]), 5..10usize)
            .prop_flat_map(|(w, c, b, h)| (Just(w), Just(c), Just(b), prop::collection::vec(any::<u16>(), w * c * h))),
        early in any::<bool>(),
    ) {
        Raster { columns, colors, bits }.check(&samples, early);
    }
}

#[test]
fn every_sample_depth_and_channel_count() {
    for colors in 1..=4 {
        for bits in [1, 2, 4, 8, 16] {
            let samples: Vec<_> = [0, u16::MAX, 1, 257, 8, 65534, 127]
                .into_iter()
                .cycle()
                .take(7 * colors * 5)
                .collect();
            Raster {
                columns: 7,
                colors,
                bits,
            }
            .check(&samples, true);
        }
    }
}

#[test]
fn packed_rgb_rows_render_like_the_uncompressed_image() {
    use mypdf_milestone0::viewer;
    let raster = Raster {
        columns: 2,
        colors: 3,
        bits: 2,
    };
    let samples = [3, 0, 0, 0, 3, 0, 0, 0, 3, 3, 0, 0];
    let image = dictionary! {
        "Type"=>"XObject", "Subtype"=>"Image", "Width"=>2, "Height"=>2,
        "ColorSpace"=>"DeviceRGB", "BitsPerComponent"=>2
    };
    let render = |stream| viewer::render_page(&crate::pdf(stream), 0, 1.0).unwrap().1;
    let expected = render(Stream::new(image.clone(), raster.pack(&samples, false)));
    assert_ne!(&expected[..4], &expected[20000..20004]);
    let mut stream = Stream::new(image, encode::flate(&raster.pack(&samples, true), 6));
    stream.dict.set("Filter", "FlateDecode");
    stream.dict.set(
        "DecodeParms",
        dictionary! {
            "Predictor"=>2, "Columns"=>2, "Colors"=>3, "BitsPerComponent"=>2
        },
    );
    let actual = render(stream);
    assert!(actual == expected, "rendered RGB rows differ");
}
