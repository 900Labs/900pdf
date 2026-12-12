//! Minimal standard Base64 helpers for internal PNG payloads.
//!
//! The app only needs the standard alphabet with `=` padding for image bytes
//! produced and consumed inside the same process boundary.

const STANDARD_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn encode_standard(bytes: &[u8]) -> String {
    let mut encoded = String::with_capacity(bytes.len().div_ceil(3) * 4);

    for chunk in bytes.chunks(3) {
        let b0 = chunk[0];
        let b1 = *chunk.get(1).unwrap_or(&0);
        let b2 = *chunk.get(2).unwrap_or(&0);

        encoded.push(STANDARD_ALPHABET[(b0 >> 2) as usize] as char);
        encoded.push(STANDARD_ALPHABET[(((b0 & 0b0000_0011) << 4) | (b1 >> 4)) as usize] as char);

        if chunk.len() > 1 {
            encoded
                .push(STANDARD_ALPHABET[(((b1 & 0b0000_1111) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            encoded.push('=');
        }

        if chunk.len() > 2 {
            encoded.push(STANDARD_ALPHABET[(b2 & 0b0011_1111) as usize] as char);
        } else {
            encoded.push('=');
        }
    }

    encoded
}

pub fn decode_standard(input: &str) -> Result<Vec<u8>, String> {
    let cleaned: Vec<u8> = input
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    if !cleaned.len().is_multiple_of(4) {
        return Err("base64 input length must be a multiple of 4".to_string());
    }

    let chunk_count = cleaned.len() / 4;
    let mut decoded = Vec::with_capacity(chunk_count * 3);
    for (index, chunk) in cleaned.chunks(4).enumerate() {
        let values = [
            Some(decode_byte(chunk[0])?),
            Some(decode_byte(chunk[1])?),
            decode_padded_byte(chunk[2])?,
            decode_padded_byte(chunk[3])?,
        ];

        if values[0].is_none() || values[1].is_none() {
            return Err("base64 padding is only valid in the final two positions".to_string());
        }
        if index + 1 != chunk_count && (values[2].is_none() || values[3].is_none()) {
            return Err("base64 padding is only valid in the final chunk".to_string());
        }

        let v0 = values[0].expect("validated first base64 sextet");
        let v1 = values[1].expect("validated second base64 sextet");
        decoded.push((v0 << 2) | (v1 >> 4));

        match (values[2], values[3]) {
            (Some(v2), Some(v3)) => {
                decoded.push(((v1 & 0b0000_1111) << 4) | (v2 >> 2));
                decoded.push(((v2 & 0b0000_0011) << 6) | v3);
            }
            (Some(v2), None) => {
                decoded.push(((v1 & 0b0000_1111) << 4) | (v2 >> 2));
            }
            (None, None) => {}
            (None, Some(_)) => {
                return Err("base64 padding cannot be followed by data".to_string());
            }
        }
    }

    Ok(decoded)
}

fn decode_padded_byte(byte: u8) -> Result<Option<u8>, String> {
    if byte == b'=' {
        return Ok(None);
    }
    decode_byte(byte).map(Some)
}

fn decode_byte(byte: u8) -> Result<u8, String> {
    match byte {
        b'A'..=b'Z' => Ok(byte - b'A'),
        b'a'..=b'z' => Ok(byte - b'a' + 26),
        b'0'..=b'9' => Ok(byte - b'0' + 52),
        b'+' => Ok(62),
        b'/' => Ok(63),
        _ => Err(format!("invalid base64 byte 0x{byte:02x}")),
    }
}

#[cfg(test)]
mod tests {
    use super::{decode_standard, encode_standard};

    #[test]
    fn encode_standard_matches_known_vectors() {
        assert_eq!(encode_standard(b""), "");
        assert_eq!(encode_standard(b"f"), "Zg==");
        assert_eq!(encode_standard(b"fo"), "Zm8=");
        assert_eq!(encode_standard(b"foo"), "Zm9v");
        assert_eq!(encode_standard(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn decode_standard_matches_known_vectors() {
        assert_eq!(decode_standard("").expect("empty should decode"), b"");
        assert_eq!(
            decode_standard("Zg==").expect("single byte should decode"),
            b"f"
        );
        assert_eq!(
            decode_standard("Zm8=").expect("two bytes should decode"),
            b"fo"
        );
        assert_eq!(
            decode_standard("Zm9v").expect("three bytes should decode"),
            b"foo"
        );
        assert_eq!(
            decode_standard("Zm9v\nYmFy").expect("whitespace should be ignored"),
            b"foobar"
        );
    }

    #[test]
    fn decode_standard_rejects_invalid_input() {
        assert!(decode_standard("Zg=").is_err());
        assert!(decode_standard("Z==g").is_err());
        assert!(decode_standard("Zg==Zm9v").is_err());
        assert!(decode_standard("Zm9!").is_err());
    }
}
