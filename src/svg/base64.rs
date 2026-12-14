//! Minimal zero-dependency RFC 4648 Base64 encoder for SVG `data:` URIs.

const DATA_URI_PREFIX: &str = "data:image/svg+xml;base64,";

/// Encodes arbitrary bytes to standard Base64 (RFC 4648 with `=` padding).
pub fn encode_base64(input: &[u8]) -> String {
    let mut out = Vec::with_capacity(input.len().div_ceil(3) * 4);
    encode_base64_into(input, &mut out);
    // Base64 alphabet is strictly ASCII.
    String::from_utf8(out).expect("base64 output is valid ASCII")
}

/// Encodes raw SVG markup into a `data:image/svg+xml;base64,...` URI in a single allocation.
pub fn encode_svg_data_uri(svg: &str) -> String {
    let bytes = svg.as_bytes();
    let mut out = Vec::with_capacity(DATA_URI_PREFIX.len() + bytes.len().div_ceil(3) * 4);
    out.extend_from_slice(DATA_URI_PREFIX.as_bytes());
    encode_base64_into(bytes, &mut out);
    String::from_utf8(out).expect("data URI output is valid ASCII")
}

fn encode_base64_into(input: &[u8], out: &mut Vec<u8>) {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    let mut chunks = input.chunks_exact(3);
    for chunk in &mut chunks {
        let n = ((chunk[0] as u32) << 16) | ((chunk[1] as u32) << 8) | (chunk[2] as u32);
        out.push(TABLE[((n >> 18) & 0x3f) as usize]);
        out.push(TABLE[((n >> 12) & 0x3f) as usize]);
        out.push(TABLE[((n >> 6) & 0x3f) as usize]);
        out.push(TABLE[(n & 0x3f) as usize]);
    }

    match chunks.remainder() {
        [a] => {
            let n = (*a as u32) << 16;
            out.push(TABLE[((n >> 18) & 0x3f) as usize]);
            out.push(TABLE[((n >> 12) & 0x3f) as usize]);
            out.push(b'=');
            out.push(b'=');
        }
        [a, b] => {
            let n = ((*a as u32) << 16) | ((*b as u32) << 8);
            out.push(TABLE[((n >> 18) & 0x3f) as usize]);
            out.push(TABLE[((n >> 12) & 0x3f) as usize]);
            out.push(TABLE[((n >> 6) & 0x3f) as usize]);
            out.push(b'=');
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_base64_correctly() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");
        assert_eq!(encode_base64(b"foob"), "Zm9vYg==");
        assert_eq!(encode_base64(b"fooba"), "Zm9vYmE=");
        assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(encode_base64(b"<svg/>"), "PHN2Zy8+");
        assert_eq!(
            encode_svg_data_uri("<svg/>"),
            "data:image/svg+xml;base64,PHN2Zy8+"
        );
    }
}
