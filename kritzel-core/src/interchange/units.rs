//! Small conversions shared by all formats: units, colors, Base64, guarded decompression.
//!
//! Kritzel measures in page points (1/72 inch, origin top left, y down) and stores colors as ARGB in an `i64`
//! (the Android `Color` int, sign-extended: opaque black is `0xFF00_0000u32 as i32 as i64`).

/// Millimeters to page points.
pub const PT_PER_MM: f64 = 72.0 / 25.4;
/// CSS pixels (96 per inch) to page points.
pub const PT_PER_PX: f64 = 72.0 / 96.0;

/// Upper bound for decompressed foreign files (defeats compression bombs).
pub const MAX_INFLATED: u64 = 512 * 1024 * 1024;

/// RGBA bytes → Kritzel color.
pub fn argb(r: u8, g: u8, b: u8, a: u8) -> i64 {
    (u32::from_be_bytes([a, r, g, b]) as i32) as i64
}

/// Kritzel color → RGBA bytes.
pub fn rgba(c: i64) -> [u8; 4] {
    let [a, r, g, b] = (c as u32).to_be_bytes();
    [r, g, b, a]
}

/// Parses `#rgb`, `#rrggbb` or `#rrggbbaa` (alpha last, as in CSS and Xournal++).
pub fn parse_hex_color(text: &str) -> Option<[u8; 4]> {
    let hex = text.trim().strip_prefix('#')?;
    let byte = |i: usize| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok();
    match hex.len() {
        3 => {
            let digit = |i: usize| {
                u8::from_str_radix(hex.get(i..i + 1)?, 16)
                    .ok()
                    .map(|d| d * 17)
            };
            Some([digit(0)?, digit(1)?, digit(2)?, 255])
        }
        6 => Some([byte(0)?, byte(2)?, byte(4)?, 255]),
        8 => Some([byte(0)?, byte(2)?, byte(4)?, byte(6)?]),
        _ => None,
    }
}

/// `#rrggbbaa`.
pub fn hex_rgba([r, g, b, a]: [u8; 4]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard Base64 with padding.
pub fn base64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(B64[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Base64 (standard or URL alphabet); whitespace is skipped, padding optional. `None` on any other character.
pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let mut acc = 0u32;
    let mut bits = 0;
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            c if c.is_ascii_whitespace() => continue,
            _ => return None,
        };
        acc = acc << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

/// Is this gzip data?
pub fn is_gzip(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0x1f, 0x8b])
}

/// Inflates gzip data, at most [`MAX_INFLATED`] bytes.
#[cfg(feature = "xournal")]
pub fn gunzip(bytes: &[u8]) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut out = Vec::new();
    flate2::read::MultiGzDecoder::new(bytes)
        .take(MAX_INFLATED + 1)
        .read_to_end(&mut out)
        .map_err(|e| format!("Die Datei ist nicht lesbar komprimiert: {e}"))?;
    if out.len() as u64 > MAX_INFLATED {
        return Err("Die Datei ist zu gross.".into());
    }
    Ok(out)
}

/// Compresses with gzip.
#[cfg(feature = "xournal")]
pub fn gzip(data: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    // Writing into a Vec cannot fail.
    let _ = encoder.write_all(data);
    encoder.finish().unwrap_or_default()
}

/// File type of picture bytes by their magic number, as an extension Kritzel stores under `images/`.
pub fn image_extension(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if bytes.starts_with(b"GIF8") {
        Some("gif")
    } else if bytes.len() > 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else {
        None
    }
}

/// Escapes text for XML content and attribute values.
pub fn xml_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            // Control characters other than tab and newlines are not allowed in XML 1.0.
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {}
            c => out.push(c),
        }
    }
    out
}

/// A number for text formats: at most 4 decimals, no trailing zeros, no `-0`.
pub fn num(v: f64) -> String {
    if !v.is_finite() {
        return "0".into();
    }
    let s = format!("{:.4}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" || s.is_empty() {
        "0".into()
    } else {
        s.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_round_trip() {
        let black = argb(0, 0, 0, 255);
        assert_eq!(black, 0xFF00_0000u32 as i32 as i64);
        assert_eq!(rgba(black), [0, 0, 0, 255]);
        assert_eq!(rgba(argb(1, 2, 3, 4)), [1, 2, 3, 4]);
        assert_eq!(parse_hex_color("#ff000080"), Some([255, 0, 0, 128]));
        assert_eq!(parse_hex_color("#00ff00"), Some([0, 255, 0, 255]));
        assert_eq!(parse_hex_color("#fff"), Some([255, 255, 255, 255]));
        assert_eq!(parse_hex_color("red"), None);
        assert_eq!(hex_rgba([255, 0, 0, 128]), "#ff000080");
    }

    #[test]
    fn base64_round_trip() {
        for data in [&b""[..], b"f", b"fo", b"foo", b"foob", b"fooba", b"foobar"] {
            assert_eq!(base64_decode(&base64_encode(data)).unwrap(), data);
        }
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64_decode("Zm9v\n YmE=").unwrap(), b"fooba");
        assert!(base64_decode("Zm9v*").is_none());
    }

    #[test]
    fn numbers_are_short() {
        assert_eq!(num(1.0), "1");
        assert_eq!(num(0.12345), "0.1235");
        assert_eq!(num(-0.00001), "0");
        assert_eq!(num(f64::NAN), "0");
    }
}
