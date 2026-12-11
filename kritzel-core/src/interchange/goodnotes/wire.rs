//! Low-level readers for `.goodnotes` files: protobuf records without a schema, Apple's LZ4 container (`bv41`) and
//! the typed-array container (`tpl`) that holds stroke geometry. All readers check bounds and return `None` (or an
//! empty result) on damaged input instead of panicking.

/// One protobuf field: number and value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value<'a> {
    Varint(u64),
    Fixed64([u8; 8]),
    Bytes(&'a [u8]),
    Fixed32([u8; 4]),
}

fn varint(bytes: &[u8], pos: &mut usize) -> Option<u64> {
    let mut value = 0u64;
    for shift in (0..64).step_by(7) {
        let byte = *bytes.get(*pos)?;
        *pos += 1;
        value |= u64::from(byte & 0x7F) << shift;
        if byte < 0x80 {
            return Some(value);
        }
    }
    None
}

/// A decoded protobuf message: its fields in file order. Repeated fields appear several times.
#[derive(Clone, Debug, Default)]
pub struct Message<'a> {
    fields: Vec<(u32, Value<'a>)>,
}

impl<'a> Message<'a> {
    /// Parses `bytes` as one message; `None` if it is not a well-formed message.
    pub fn parse(bytes: &'a [u8]) -> Option<Self> {
        let mut fields = Vec::new();
        let mut pos = 0;
        while pos < bytes.len() {
            let key = varint(bytes, &mut pos)?;
            let number = u32::try_from(key >> 3).ok().filter(|&n| n > 0)?;
            let value = match key & 7 {
                0 => Value::Varint(varint(bytes, &mut pos)?),
                1 => {
                    let v = bytes.get(pos..pos + 8)?.try_into().ok()?;
                    pos += 8;
                    Value::Fixed64(v)
                }
                2 => {
                    let len = usize::try_from(varint(bytes, &mut pos)?).ok()?;
                    let v = bytes.get(pos..pos.checked_add(len)?)?;
                    pos += len;
                    Value::Bytes(v)
                }
                5 => {
                    let v = bytes.get(pos..pos + 4)?.try_into().ok()?;
                    pos += 4;
                    Value::Fixed32(v)
                }
                _ => return None,
            };
            fields.push((number, value));
        }
        Some(Message { fields })
    }

    /// Parses a nested message field; an absent or damaged field gives an empty message.
    pub fn parse_or_empty(bytes: Option<&'a [u8]>) -> Self {
        bytes.and_then(Message::parse).unwrap_or_default()
    }

    pub fn fields(&self) -> impl Iterator<Item = (u32, Value<'a>)> + '_ {
        self.fields.iter().copied()
    }

    /// Number of the first field (the record kind of Goodnotes' event and element records).
    pub fn first(&self) -> Option<u32> {
        self.fields.first().map(|(n, _)| *n)
    }

    pub fn get(&self, number: u32) -> Option<Value<'a>> {
        self.fields
            .iter()
            .find(|(n, _)| *n == number)
            .map(|(_, v)| *v)
    }

    pub fn bytes(&self, number: u32) -> Option<&'a [u8]> {
        match self.get(number)? {
            Value::Bytes(b) => Some(b),
            _ => None,
        }
    }

    /// All values of a repeated length-delimited field.
    pub fn all_bytes(&self, number: u32) -> impl Iterator<Item = &'a [u8]> + '_ {
        self.fields.iter().filter_map(move |(n, v)| match v {
            Value::Bytes(b) if *n == number => Some(*b),
            _ => None,
        })
    }

    pub fn message(&self, number: u32) -> Message<'a> {
        Message::parse_or_empty(self.bytes(number))
    }

    pub fn string(&self, number: u32) -> Option<&'a str> {
        std::str::from_utf8(self.bytes(number)?).ok()
    }

    pub fn uint(&self, number: u32) -> Option<u64> {
        match self.get(number)? {
            Value::Varint(v) => Some(v),
            _ => None,
        }
    }

    /// A `float` field; protobuf leaves out zero values, so a missing field reads as `0.0`.
    pub fn float(&self, number: u32) -> f32 {
        match self.get(number) {
            Some(Value::Fixed32(b)) => f32::from_le_bytes(b),
            _ => 0.0,
        }
    }

    /// A point stored as a message with float fields 1 (x) and 2 (y).
    pub fn point(&self, number: u32) -> Option<[f64; 2]> {
        self.bytes(number).map(point)
    }
}

/// Point message (fields 1, 2 as floats).
pub fn point(bytes: &[u8]) -> [f64; 2] {
    let m = Message::parse_or_empty(Some(bytes));
    [f64::from(m.float(1)), f64::from(m.float(2))]
}

/// A stream of length-prefixed records (`index.*.pb` and the page files under `notes/`).
pub fn records(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut pos = 0;
    std::iter::from_fn(move || {
        if pos >= bytes.len() {
            return None;
        }
        let len = usize::try_from(varint(bytes, &mut pos)?).ok()?;
        let record = bytes.get(pos..pos.checked_add(len)?)?;
        pos += len;
        Some(record)
    })
}

/// Upper bound for one decompressed stroke blob (a stroke with a million points stays far below).
const MAX_BLOB: usize = 64 << 20;

/// Decodes Apple's LZ4 container (`COMPRESSION_LZ4` of Apple's Compression library): blocks `bv41` (raw size,
/// compressed size, LZ4 block), `bv4-` (raw size, stored bytes), ended by `bv4$`.
pub fn apple_lz4(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut pos = 0;
    let u32_at = |p: usize| -> Option<usize> {
        Some(u32::from_le_bytes(bytes.get(p..p + 4)?.try_into().ok()?) as usize)
    };
    while pos < bytes.len() {
        let tag = bytes.get(pos..pos + 4)?;
        match tag {
            b"bv4$" => return Some(out),
            b"bv41" => {
                let raw = u32_at(pos + 4)?;
                let packed = u32_at(pos + 8)?;
                if out.len() + raw > MAX_BLOB {
                    return None;
                }
                let block = bytes.get(pos + 12..(pos + 12).checked_add(packed)?)?;
                lz4_block(block, raw, &mut out)?;
                pos += 12 + packed;
            }
            b"bv4-" => {
                let raw = u32_at(pos + 4)?;
                if out.len() + raw > MAX_BLOB {
                    return None;
                }
                out.extend_from_slice(bytes.get(pos + 8..(pos + 8).checked_add(raw)?)?);
                pos += 8 + raw;
            }
            _ => return None,
        }
    }
    Some(out)
}

/// One raw LZ4 block, appended to `out`; `raw` is the decoded size the container announces.
fn lz4_block(src: &[u8], raw: usize, out: &mut Vec<u8>) -> Option<()> {
    let start = out.len();
    let end = start + raw;
    let mut pos = 0;
    let length = |pos: &mut usize, mut n: usize| -> Option<usize> {
        if n == 15 {
            loop {
                let b = *src.get(*pos)?;
                *pos += 1;
                n = n.checked_add(usize::from(b))?;
                if b != 255 {
                    break;
                }
            }
        }
        Some(n)
    };
    while pos < src.len() {
        let token = src[pos];
        pos += 1;
        let literals = length(&mut pos, usize::from(token >> 4))?;
        out.extend_from_slice(src.get(pos..pos.checked_add(literals)?)?);
        pos += literals;
        if pos >= src.len() || out.len() >= end {
            break;
        }
        let offset = usize::from(u16::from_le_bytes(src.get(pos..pos + 2)?.try_into().ok()?));
        pos += 2;
        let matched = length(&mut pos, usize::from(token & 15))? + 4;
        if offset == 0 || offset > out.len() - start || out.len() + matched > end {
            return None;
        }
        // Byte by byte: the match may overlap the bytes it copies (run-length style).
        let from = out.len() - offset;
        for i in 0..matched {
            out.push(out[from + i]);
        }
    }
    (out.len() == end).then_some(())
}

/// One value of a `tpl` container.
#[derive(Clone, Debug, PartialEq)]
pub enum Tpl {
    /// `v`: 16-bit value.
    U16(u16),
    /// `u`: 32-bit value, read as a float (all `u` fields of strokes are floats).
    F32(f32),
    /// `A(v)`.
    U16s(Vec<u16>),
    /// `A(u)`, `A(f)` and arrays of structs of `u` (`A(S(uu))`, flattened).
    F32s(Vec<f32>),
}

/// Parses a `tpl` container: magic `tpl\0`, total size (u32), a type signature such as `vA(v)A(u)` ending in a
/// zero byte, then the values packed without padding. Arrays start with a u32 element count.
pub fn tpl(bytes: &[u8]) -> Option<Vec<Tpl>> {
    if !bytes.starts_with(b"tpl\0") {
        return None;
    }
    let end = 8 + bytes.get(8..)?.iter().position(|&b| b == 0)?;
    let signature = &bytes[8..end];
    let mut pos = end + 1;
    let mut values = Vec::new();
    let mut i = 0;
    let take = |pos: &mut usize, n: usize| -> Option<&[u8]> {
        let s = bytes.get(*pos..pos.checked_add(n)?)?;
        *pos += n;
        Some(s)
    };
    while i < signature.len() {
        match signature[i] {
            b'v' => {
                values.push(Tpl::U16(u16::from_le_bytes(
                    take(&mut pos, 2)?.try_into().ok()?,
                )));
                i += 1;
            }
            b'u' | b'f' => {
                values.push(Tpl::F32(f32::from_le_bytes(
                    take(&mut pos, 4)?.try_into().ok()?,
                )));
                i += 1;
            }
            b'A' => {
                // A(<element>): the element is `v`, `u`, `f` or `S(<u…>)`.
                let close = i + signature[i..].iter().position(|&b| b == b')')?;
                let inner = signature.get(i + 2..close)?;
                let (inner, extra) = if inner.starts_with(b"S(") {
                    (&inner[2..], 1)
                } else {
                    (inner, 0)
                };
                let count = u32::from_le_bytes(take(&mut pos, 4)?.try_into().ok()?) as usize;
                if inner == b"v" {
                    let raw = take(&mut pos, count.checked_mul(2)?)?;
                    values.push(Tpl::U16s(
                        raw.as_chunks::<2>()
                            .0
                            .iter()
                            .map(|c| u16::from_le_bytes(*c))
                            .collect(),
                    ));
                } else if inner.iter().all(|&b| b == b'u' || b == b'f') && !inner.is_empty() {
                    let raw = take(&mut pos, count.checked_mul(4 * inner.len())?)?;
                    values.push(Tpl::F32s(
                        raw.as_chunks::<4>()
                            .0
                            .iter()
                            .map(|c| f32::from_le_bytes(*c))
                            .collect(),
                    ));
                } else {
                    return None;
                }
                i = close + 1 + extra;
            }
            _ => return None,
        }
    }
    Some(values)
}
