use crate::reader::Reader;
use alloc::vec;
use alloc::vec::Vec;

pub(crate) fn decode(data: &[u8]) -> Option<Vec<u8>> {
    decode_bounded(data, crate::object::stream::MAX_DECODED_BYTES)
}

fn decode_bounded(data: &[u8], limit: usize) -> Option<Vec<u8>> {
    let mut reader = Reader::new(data);
    let mut decoded = vec![];

    loop {
        let length = reader.read_byte()?;

        match length {
            128 => break,
            0..=127 => {
                // PDFBOX-3990, just abort early if stream is invalid.
                let Some(bytes) = reader.read_bytes(length as usize + 1) else {
                    break;
                };

                if bytes.len() > limit - decoded.len() {
                    return None;
                }
                decoded.extend(bytes);
            }
            _ => {
                let length = 257 - length as usize;
                if length > limit - decoded.len() {
                    return None;
                }
                decoded.resize(decoded.len() + length, reader.read_byte()?);
            }
        }
    }

    Some(decoded)
}

#[cfg(test)]
mod tests {
    use crate::filter::run_length::decode;

    #[test]
    fn run_length() {
        let input = vec![4, 10, 11, 12, 13, 14, 253, 3, 128];
        assert!(super::decode_bounded(&input, 4).is_none());
        assert!(super::decode_bounded(&input, 8).is_none());
        assert_eq!(super::decode_bounded(&input, 9), decode(&input));
        assert_eq!(
            decode(&input).unwrap(),
            vec![10, 11, 12, 13, 14, 3, 3, 3, 3]
        );
    }
}
