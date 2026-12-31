use crate::{cases, pdf, probe, read_probe};
use fax::{BitWriter, Bits, Color, VecWriter, encoder::Encoder, maps};
use hayro::hayro_syntax::{Pdf, object::stream::ImageDecodeParams};
use lopdf::{Stream, dictionary};
use mypdf_milestone0::{compress, content};
use proptest::prelude::*;

fn image(width: u32, height: u32, bits: u8, encoded: Vec<u8>) -> Stream {
    Stream::new(
        dictionary! {
            "Type"=>"XObject", "Subtype"=>"Image", "Width"=>width, "Height"=>height,
            "BitsPerComponent"=>i64::from(bits), "ColorSpace"=>"DeviceGray"
        },
        encoded,
    )
}

fn decoded(bytes: Vec<u8>, width: u32, height: u32, indexed: bool) -> Vec<u8> {
    let pdf = Pdf::new(bytes).unwrap();
    let stream = probe(&pdf);
    let result = stream
        .decoded_image(&ImageDecodeParams {
            width,
            height,
            is_indexed: indexed,
            ..Default::default()
        })
        .unwrap();
    let info = result.image_data.unwrap();
    assert_eq!((info.width, info.height), (width, height));
    assert_eq!(info.bits_per_component, if indexed { 1 } else { 8 });
    result.data.into_owned()
}

fn group4(pixels: &[bool], width: usize) -> Vec<u8> {
    let mut encoder = Encoder::new(VecWriter::new());
    for row in pixels.chunks_exact(width) {
        let colors = row
            .iter()
            .map(|black| if *black { Color::Black } else { Color::White });
        encoder.encode_line(colors, width as u16).unwrap();
    }
    encoder.finish().unwrap().finish()
}

// Width <= 63 means a single terminating code per run. For mixed mode
// repeat each 1-D line as a 2-D line of vertical-zero codes (K = 2).
fn group3(pixels: &[bool], width: usize, mixed: bool) -> Vec<u8> {
    let mut writer = VecWriter::new();
    for row in pixels.chunks_exact(width) {
        writer.write(maps::EOL).unwrap();
        if mixed {
            writer.write(Bits { data: 1, len: 1 }).unwrap();
        }
        let mut black = false;
        let mut runs = 0;
        let mut rest = row;
        while !rest.is_empty() {
            let n = rest.iter().take_while(|&&b| b == black).count();
            let code = if black {
                maps::black::encode(n as u16)
            } else {
                maps::white::encode(n as u16)
            };
            writer.write(code.unwrap()).unwrap();
            black = !black;
            rest = &rest[n..];
            runs += 1;
        }
        if mixed {
            writer.write(maps::EOL).unwrap();
            writer.write(Bits { data: 0, len: 1 }).unwrap();
            for _ in 0..runs {
                writer.write(Bits { data: 1, len: 1 }).unwrap();
            }
        }
    }
    writer.finish()
}

// A single immediate MMR generic region in embedded JBIG2 format.
fn jbig2(width: u32, height: u32, mmr: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut segment = |number: u32, kind: u8, body: &[u8]| {
        bytes.extend(number.to_be_bytes());
        bytes.extend([kind, 0, 1]); // no references, page 1
        bytes.extend((body.len() as u32).to_be_bytes());
        bytes.extend(body);
    };
    let mut header = [0; 19];
    header[..4].copy_from_slice(&width.to_be_bytes());
    header[4..8].copy_from_slice(&height.to_be_bytes());
    segment(1, 48, &header);
    let mut region = header[..17].to_vec();
    region.push(1); // MMR
    region.extend(mmr);
    segment(2, 38, &region);
    segment(3, 49, &[]);
    bytes
}

fn check_bilevel(stream: Stream, black: &[bool], width: usize, invert: bool) {
    let height = black.len() / width;
    let luma: Vec<_> = black
        .iter()
        .map(|&b| if b ^ invert { 0 } else { 255 })
        .collect();
    let mut packed = Vec::new();
    for row in luma.chunks_exact(width) {
        for byte in row.chunks(8) {
            packed.push(
                byte.iter()
                    .enumerate()
                    .fold(0, |v, (i, &b)| v | ((b & 1) << (7 - i))),
            );
        }
    }
    let bytes = pdf(stream);
    assert_eq!(
        decoded(bytes.clone(), width as u32, height as u32, false),
        luma
    );
    assert_eq!(decoded(bytes, width as u32, height as u32, true), packed);
}

#[test]
fn packed_scans_match_expanded_gray_for_padding_inversion_and_short_rows() {
    let render = |stream| {
        mypdf_milestone0::viewer::render_page(&pdf(stream), 0, 1.)
            .unwrap()
            .1
    };
    for width in [7u32, 8, 9, 17, 263] {
        let stride = width.div_ceil(8);
        for missing in [0, 1] {
            let data: Vec<_> = (0..3 * stride - missing)
                .map(|i| (i * 37 + 91) as u8)
                .collect();
            for (range, values) in [
                ([0., 1.], [0, 255]),
                ([1., 0.], [255, 0]),
                ([0.25, 0.75], [64, 191]),
            ] {
                let mut scan = image(width, 3, 1, data.clone());
                scan.dict
                    .set("Decode", vec![range[0].into(), range[1].into()]);
                let mut gray = Vec::new();
                for y in 0..3 {
                    for x in 0..width {
                        let byte = data
                            .get((y * stride + x / 8) as usize)
                            .copied()
                            .unwrap_or(0);
                        gray.push(values[((byte >> (7 - x % 8)) & 1) as usize]);
                    }
                }
                assert!(
                    render(scan) == render(image(width, 3, 8, gray)),
                    "width={width}, missing={missing}, range={range:?}"
                );
            }
        }
    }
}

fn check_fax(width: usize, pixels: &[bool], invert: bool) {
    let w = width as u32;
    let h = (pixels.len() / width) as u32;
    let mmr = group4(pixels, width);
    let mut stream = image(w, h, 1, jbig2(w, h, &mmr));
    stream.dict.set("Filter", "JBIG2Decode");
    check_bilevel(stream, pixels, width, false);

    for k in [-1, 0, 2] {
        let (data, height) = match k {
            -1 => (mmr.clone(), h),
            0 => (group3(pixels, width, false), h),
            _ => (group3(pixels, width, true), h * 2),
        };
        let mut stream = image(w, height, 1, data);
        stream
            .dict
            .set("Filter", if k == 0 { "CCF" } else { "CCITTFaxDecode" });
        stream.dict.set(
            "DecodeParms",
            dictionary! {
                "K"=>k, "Rows"=>height, "Columns"=>w, "BlackIs1"=>invert,
                "EndOfLine"=>k>=0, "EndOfBlock"=>k<0
            },
        );
        if k == 2 {
            let doubled: Vec<_> = pixels
                .chunks_exact(width)
                .flat_map(|row| row.repeat(2))
                .collect();
            check_bilevel(stream, &doubled, width, invert);
        } else {
            check_bilevel(stream, pixels, width, invert);
        }
    }
}

// OpenJPEG encoded the 16 independent, lossless 2x2 tiles in tiles.jp2.
// Renumber the tile parts to generate new images without a native CI dependency.
fn jpeg2000(order: &[u8], boxed: bool) -> Vec<u8> {
    let mut data = include_bytes!("tiles.jp2").to_vec();
    let start = data.windows(2).position(|p| p == [0xff, 0x4f]).unwrap();
    let first_tile = data.windows(2).position(|p| p == [0xff, 0x90]).unwrap();
    let mut offset = first_tile;
    let mut tiles = Vec::new();
    for _ in 0..16 {
        let len = u32::from_be_bytes(data[offset + 6..offset + 10].try_into().unwrap()) as usize;
        tiles.push(data[offset..offset + len].to_vec());
        offset += len;
    }
    assert_eq!(&data[offset..], &[0xff, 0xd9]);
    data.truncate(first_tile);
    for (index, &tile) in order.iter().enumerate() {
        let part = &mut tiles[tile as usize];
        part[4..6].copy_from_slice(&(index as u16).to_be_bytes());
        data.extend_from_slice(part);
    }
    data.extend([0xff, 0xd9]);
    if boxed { data } else { data.split_off(start) }
}

proptest! {
    #![proptest_config(cases(24))]

    #[test]
    fn fax_and_jbig2_round_trip(
        (width, pixels) in (1..64usize, 1..10usize)
            .prop_flat_map(|(w,h)| (Just(w), prop::collection::vec(any::<bool>(), w*h))),
        invert in any::<bool>()
    ) {
        check_fax(width, &pixels, invert);
    }

    #[test]
    fn jpx_preserves_lossless_tiles(order in Just((0u8..16).collect::<Vec<_>>()).prop_shuffle()) {
        let expected: Vec<_> = (0..64).map(|i| {
            let (x,y) = (i % 8, i / 8);
            order[(y / 2) * 4 + x / 2] * 12 + (x % 2) as u8 * 4 + (y % 2) as u8 * 8
        }).collect();
        for boxed in [false, true] {
            let mut stream = image(8, 8, 8, jpeg2000(&order, boxed));
            stream.dict.set("Filter", "JPXDecode");
            assert_eq!(decoded(pdf(stream), 8, 8, false), expected);
        }
    }

    #[test]
    fn embedded_rgb_and_soft_mask_round_trip(
        row in prop::collection::vec(any::<[u8; 4]>(), 8..32)
    ) {
        let mut input = image::RgbaImage::from_fn(row.len() as u32, 32, |x, _| {
            image::Rgba(row[x as usize])
        });
        input.get_pixel_mut(0, 0).0[3] = 0;
        let mut doc = lopdf::Document::with_version("1.7");
        let id = content::embed_image(&mut doc, &input).unwrap();
        let rgb = doc.get_object(id).unwrap().as_stream().unwrap();
        let alpha = rgb.dict.get_deref(b"SMask", &doc).unwrap().as_stream().unwrap();
        for stream in [rgb, alpha] {
            assert_eq!(stream.filters().unwrap(), [b"FlateDecode".as_slice()]);
        }
        let stream = rgb.clone();
        let bytes = crate::document(doc, stream);
        let index = content::images(&bytes, 1).unwrap()[0].index;
        let png = content::image_png(&bytes, 1, index).unwrap();
        assert_eq!(image::load_from_memory(&png).unwrap().to_rgba8(), input);
    }

    #[test]
    fn reduce_encodes_readable_jpeg(
        width in 48..82u32, height in 48..82u32, start in 0..80u8,
        rgb in any::<bool>(), flate in any::<bool>(),
        level in prop::sample::select(compress::Level::ALL.to_vec())
    ) {
        // Smooth gradients give a meaningful error bound across all qualities.
        let channels = if rgb { 3 } else { 1 };
        let mut pixels = Vec::new();
        for y in 0..height {
            for x in 0..width {
                let v = start + (x + y) as u8;
                pixels.extend_from_slice(&[v, v / 2, 255 - v][..channels]);
            }
        }
        let mut stream = image(width, height, 8, pixels.clone());
        if rgb {
            stream.dict.set("ColorSpace", "DeviceRGB");
        }
        if flate {
            // Stored zlib blocks leave enough room for a smaller JPEG.
            stream.set_content(crate::encode::flate(&pixels, 0));
            stream.dict.set("Filter", "FlateDecode");
        }
        let (out, report) = compress::reduce(&pdf(stream), level).unwrap();
        assert_eq!(report.images, 1);
        assert!(report.after < report.before);
        let doc = content::editable(&out).unwrap();
        let jpeg = read_probe(&doc);
        assert_eq!(jpeg.filters().unwrap(), [b"DCTDecode".as_slice()]);
        let result = decoded(out, width, height, false);
        assert_eq!(result.len(), pixels.len());
        let error: usize = result.iter().zip(&pixels).map(|(a,b)| a.abs_diff(*b) as usize).sum();
        assert!(error <= 4 * pixels.len(), "JPEG mean error exceeded four levels");
        let mut short = jpeg.clone();
        short.dict.set("Filter", "DCT");
        assert_eq!(decoded(pdf(short), width, height, false), result);
    }
}

#[test]
fn fax_solid_rows() {
    for black in [false, true] {
        check_fax(17, &[black; 51], black);
    }
}

#[test]
fn reduction_preserves_indirectly_filtered_image_data() {
    use lopdf::Document;
    let mut doc = Document::with_version("1.7");
    let filter = doc.add_object(lopdf::Object::Name(b"ASCIIHexDecode".to_vec()));
    let encoded = crate::encode::hex(&[127; 64 * 64]);
    let mut stream = image(64, 64, 8, encoded.clone());
    stream.dict.set("Filter", vec![filter.into()]);
    let bytes = crate::document(doc, stream);
    let mut doc = content::editable(&bytes).unwrap();
    // A second, compressible stream guarantees a successful reduction even
    // when the image is correctly left untouched.
    let contents = doc.get_page_contents(doc.get_pages()[&1])[0];
    doc.get_object_mut(contents)
        .unwrap()
        .as_stream_mut()
        .unwrap()
        .set_content(b"q Q\n".repeat(2048));
    let (out, report) = compress::reduce(
        &content::serialize(&mut doc).unwrap(),
        compress::Level::High,
    )
    .unwrap();
    assert_eq!(report.images, 0);
    let reopened = content::editable(&out).unwrap();
    assert_eq!(read_probe(&reopened).content, encoded);
    assert_eq!(
        probe(&Pdf::new(out).unwrap()).decoded().unwrap().as_ref(),
        [127; 4096]
    );
}
