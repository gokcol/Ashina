//! Test input generators, not codecs shipped with Ashina.
use flate2::{Compression, write::ZlibEncoder};
use std::io::Write;
use weezl::{BitOrder, encode::Encoder};

pub fn flate(bytes: &[u8], level: u32) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::new(level));
    encoder.write_all(bytes).unwrap();
    encoder.finish().unwrap()
}

pub fn lzw(bytes: &[u8], early_change: bool) -> Vec<u8> {
    let mut encoder = if early_change {
        Encoder::with_tiff_size_switch(BitOrder::Msb, 8)
    } else {
        Encoder::new(BitOrder::Msb, 8)
    };
    encoder.encode(bytes).unwrap()
}

pub fn hex(bytes: &[u8]) -> Vec<u8> {
    let mut out = String::new();
    for byte in bytes {
        use std::fmt::Write;
        write!(out, "{byte:02X}").unwrap();
    }
    out.push('>');
    out.into_bytes()
}

pub fn ascii85(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for chunk in bytes.chunks(4) {
        if chunk == [0; 4] {
            out.push(b'z');
            continue;
        }
        let mut block = [0; 4];
        block[..chunk.len()].copy_from_slice(chunk);
        let mut value = u32::from_be_bytes(block);
        let mut digits = [0; 5];
        for digit in digits.iter_mut().rev() {
            *digit = b'!' + (value % 85) as u8;
            value /= 85;
        }
        out.extend_from_slice(&digits[..chunk.len() + 1]);
    }
    out.extend_from_slice(b"~>");
    out
}

pub fn run_length(mut bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(&first) = bytes.first() {
        let run = bytes.iter().take(128).take_while(|&&b| b == first).count();
        let n = if run >= 2 {
            out.extend([(257 - run) as u8, first]);
            run
        } else {
            let block = &bytes[..bytes.len().min(128)];
            let n = block
                .windows(2)
                .position(|p| p[0] == p[1])
                .unwrap_or(block.len());
            out.push((n - 1) as u8);
            out.extend_from_slice(&block[..n]);
            n
        };
        bytes = &bytes[n..];
    }
    out.push(128);
    out
}
