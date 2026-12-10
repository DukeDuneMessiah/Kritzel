//! LZ-String `decompressFromBase64`, the compression the Obsidian Excalidraw plugin uses for the drawing in a
//! `.excalidraw.md` note (block "```compressed-json"). Written from the published algorithm (lz-string, MIT); the
//! result is a string of UTF-16 code units.

const ALPHABET: &[u8; 65] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/=";

/// Upper bound for the decompressed text (UTF-16 units), against crafted input.
const MAX_UNITS: usize = 256 * 1024 * 1024;

/// Decompresses; whitespace in `input` is ignored. `None` for damaged data.
pub fn decompress_from_base64(input: &str) -> Option<String> {
    let values: Vec<u32> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .map(|b| ALPHABET.iter().position(|&a| a == b).map(|v| v as u32))
        .collect::<Option<_>>()?;
    if values.is_empty() {
        return Some(String::new());
    }
    decompress(&values, 32).map(|units| String::from_utf16_lossy(&units))
}

struct Bits<'a> {
    values: &'a [u32],
    reset: u32,
    val: u32,
    position: u32,
    index: usize,
}

impl Bits<'_> {
    fn read(&mut self, count: u32) -> Option<u32> {
        let mut bits = 0;
        for i in 0..count {
            let bit = self.val & self.position;
            self.position >>= 1;
            if self.position == 0 {
                self.position = self.reset;
                self.val = *self.values.get(self.index)?;
                self.index += 1;
            }
            if bit > 0 {
                bits |= 1 << i;
            }
        }
        Some(bits)
    }
}

fn decompress(values: &[u32], reset: u32) -> Option<Vec<u16>> {
    let mut bits = Bits {
        values,
        reset,
        val: values[0],
        position: reset,
        index: 1,
    };
    // Entries 0–2 stand for the three commands.
    let mut dictionary: Vec<Vec<u16>> = vec![Vec::new(), Vec::new(), Vec::new()];
    let mut enlarge_in: u32 = 4;
    let mut num_bits: u32 = 3;
    let first = match bits.read(2)? {
        0 => bits.read(8)? as u16,
        1 => bits.read(16)? as u16,
        _ => return Some(Vec::new()),
    };
    dictionary.push(vec![first]);
    let mut w = vec![first];
    let mut result = vec![first];
    loop {
        if bits.index > values.len() {
            // The stream ended without the end marker.
            return None;
        }
        let mut c = bits.read(num_bits)? as usize;
        match c {
            0 | 1 => {
                let unit = bits.read(if c == 0 { 8 } else { 16 })? as u16;
                dictionary.push(vec![unit]);
                c = dictionary.len() - 1;
                enlarge_in -= 1;
            }
            2 => return Some(result),
            _ => {}
        }
        if enlarge_in == 0 {
            enlarge_in = 1 << num_bits;
            num_bits += 1;
        }
        let entry = if c < dictionary.len() {
            dictionary[c].clone()
        } else if c == dictionary.len() {
            let mut entry = w.clone();
            entry.push(w[0]);
            entry
        } else {
            return None;
        };
        result.extend_from_slice(&entry);
        if result.len() > MAX_UNITS {
            return None;
        }
        let mut next = w;
        next.push(entry[0]);
        dictionary.push(next);
        enlarge_in -= 1;
        w = entry;
        if enlarge_in == 0 {
            enlarge_in = 1 << num_bits;
            num_bits += 1;
        }
    }
}

/// LZ-String `compressToBase64`, only for tests (Kritzel never writes the Obsidian format).
#[cfg(test)]
pub fn compress_to_base64(input: &str) -> String {
    use std::collections::{HashMap, HashSet};
    let units: Vec<u16> = input.encode_utf16().collect();
    let mut out: Vec<u8> = Vec::new();
    let mut val: u32 = 0;
    let mut position: u32 = 0;
    let write_bit = |bit: u32, val: &mut u32, position: &mut u32, out: &mut Vec<u8>| {
        *val = (*val << 1) | bit;
        if *position == 5 {
            *position = 0;
            out.push(ALPHABET[*val as usize]);
            *val = 0;
        } else {
            *position += 1;
        }
    };
    let mut dictionary: HashMap<Vec<u16>, u32> = HashMap::new();
    let mut to_create: HashSet<Vec<u16>> = HashSet::new();
    let mut w: Vec<u16> = Vec::new();
    let mut enlarge_in: u32 = 2;
    let mut dict_size: u32 = 3;
    let mut num_bits: u32 = 2;
    let emit = |w: &[u16],
                dictionary: &HashMap<Vec<u16>, u32>,
                to_create: &mut HashSet<Vec<u16>>,
                enlarge_in: &mut u32,
                num_bits: &mut u32,
                val: &mut u32,
                position: &mut u32,
                out: &mut Vec<u8>| {
        if to_create.remove(w) {
            let unit = w[0] as u32;
            let (marker, width) = if unit < 256 { (0, 8) } else { (1, 16) };
            let mut value = marker;
            for _ in 0..*num_bits {
                write_bit(value & 1, val, position, out);
                value >>= 1;
            }
            let mut value = unit;
            for _ in 0..width {
                write_bit(value & 1, val, position, out);
                value >>= 1;
            }
            *enlarge_in -= 1;
            if *enlarge_in == 0 {
                *enlarge_in = 1 << *num_bits;
                *num_bits += 1;
            }
        } else {
            let mut value = dictionary[w];
            for _ in 0..*num_bits {
                write_bit(value & 1, val, position, out);
                value >>= 1;
            }
        }
        *enlarge_in -= 1;
        if *enlarge_in == 0 {
            *enlarge_in = 1 << *num_bits;
            *num_bits += 1;
        }
    };
    for &c in &units {
        let key = vec![c];
        if !dictionary.contains_key(&key) {
            dictionary.insert(key.clone(), dict_size);
            dict_size += 1;
            to_create.insert(key);
        }
        let mut wc = w.clone();
        wc.push(c);
        if dictionary.contains_key(&wc) {
            w = wc;
        } else {
            emit(
                &w,
                &dictionary,
                &mut to_create,
                &mut enlarge_in,
                &mut num_bits,
                &mut val,
                &mut position,
                &mut out,
            );
            dictionary.insert(wc, dict_size);
            dict_size += 1;
            w = vec![c];
        }
    }
    if !w.is_empty() {
        emit(
            &w,
            &dictionary,
            &mut to_create,
            &mut enlarge_in,
            &mut num_bits,
            &mut val,
            &mut position,
            &mut out,
        );
    }
    let mut value: u32 = 2;
    for _ in 0..num_bits {
        write_bit(value & 1, &mut val, &mut position, &mut out);
        value >>= 1;
    }
    loop {
        val <<= 1;
        if position == 5 {
            out.push(ALPHABET[val as usize]);
            break;
        }
        position += 1;
    }
    while !out.len().is_multiple_of(4) {
        out.push(b'=');
    }
    String::from_utf8(out).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_text_with_repetition_and_unicode() {
        for text in [
            "",
            "a",
            "hello hello hello world",
            r#"{"type":"excalidraw","elements":[{"id":"a"},{"id":"a"}]}"#,
            "Grüsse – ünïcödé ✓ 𝄞",
        ] {
            let packed = compress_to_base64(text);
            assert_eq!(
                decompress_from_base64(&packed).as_deref(),
                Some(text),
                "{packed}"
            );
        }
    }

    #[test]
    fn damaged_input_is_rejected() {
        assert_eq!(decompress_from_base64("*?"), None);
        let text = "hello hello hello world";
        let packed = compress_to_base64(text);
        assert_ne!(
            decompress_from_base64(&packed[..packed.len() / 2]).as_deref(),
            Some(text)
        );
    }
}
