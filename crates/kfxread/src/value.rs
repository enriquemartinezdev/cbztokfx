//! Ion binary reader for the shapes this converter writes.
//!
//! Accepts exactly the writer's subset — int, symbol, string, list,
//! struct, and annotation wrappers — and errors on every other
//! descriptor, including spec-legal ones (nulls, bool, float, decimal,
//! timestamp, clob, blob, sexp, NOP padding). Symbols are kept as raw
//! `u32` SIDs — on disk they may be shared, local or undefined — and
//! telling those apart is the caller's job.

use ion::Sid;

use crate::ReadError;

#[derive(Clone, Debug, PartialEq)]
pub enum RawValue {
    Int(i64),
    Str(String),
    Sym(u32),
    List(Vec<RawValue>),
    Struct(Vec<(u32, RawValue)>),
    Annotated(Vec<u32>, Box<RawValue>),
}

impl RawValue {
    /// Field lookup in a struct (first match).
    pub fn field(&self, sid: Sid) -> Option<&RawValue> {
        match self {
            RawValue::Struct(fields) => fields.iter().find(|(f, _)| *f == sid).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_int(&self) -> Option<i64> {
        match self {
            RawValue::Int(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            RawValue::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_sym(&self) -> Option<u32> {
        match self {
            RawValue::Sym(s) => Some(*s),
            _ => None,
        }
    }

    /// True for a symbol value whose SID is `sid`.
    pub fn is_sym(&self, sid: Sid) -> bool {
        matches!(self, RawValue::Sym(s) if *s == sid)
    }

    pub fn as_list(&self) -> Option<&[RawValue]> {
        match self {
            RawValue::List(items) => Some(items),
            _ => None,
        }
    }
}

/// Nesting cap: real KFX fragments stay in single digits; unbounded
/// recursion is an uncatchable stack overflow.
const MAX_DEPTH: usize = 128;

/// Parse exactly one top-level value prefixed by a BVM.
///
/// Every KFX Ion region holds exactly one value, so anything after it
/// is an error, as is a region with no value at all.
pub fn parse_top_level(data: &[u8]) -> Result<RawValue, ReadError> {
    if data.len() < 4 || data[0..4] != [0xE0, 0x01, 0x00, 0xEA] {
        return Err(ReadError::Ion(0, "missing BVM".into()));
    }
    let mut pos = 4;
    if pos >= data.len() {
        return Err(ReadError::Ion(pos, "no value after BVM".into()));
    }
    let value = parse_value(data, &mut pos, 0)?;
    if pos != data.len() {
        return Err(ReadError::Ion(
            pos,
            "trailing bytes after top-level value".into(),
        ));
    }
    Ok(value)
}

fn parse_value(data: &[u8], pos: &mut usize, depth: usize) -> Result<RawValue, ReadError> {
    let start = *pos;
    if depth > MAX_DEPTH {
        return Err(ReadError::Ion(start, "nesting too deep".into()));
    }
    let td = *data
        .get(*pos)
        .ok_or_else(|| ReadError::Ion(start, "truncated".into()))?;
    *pos += 1;
    let type_code = td >> 4;
    let ln = td & 0x0F;

    match (type_code, ln) {
        // "The int 0 is always stored with type code 2" — 0x30 is illegal.
        (0x3, 0) => return Err(ReadError::Ion(start, "negative zero int".into())),
        // Sorted struct: L=1 means a VarUInt length field follows, not a
        // 1-byte body. Rejected explicitly rather than misparsed.
        (0xD, 1) => {
            return Err(ReadError::Ion(
                start,
                "sorted struct (0xD1) unsupported".into(),
            ))
        }
        // Annotation wrappers need annot_length, one annot, and a value:
        // L is at least 3. 0xE0 is also a mid-region BVM, which the
        // single-value contract makes malformed.
        (0xE, 0..=2) => {
            return Err(ReadError::Ion(
                start,
                format!("annotation wrapper too short (L={ln})"),
            ))
        }
        (0x2 | 0x3 | 0x7 | 0x8 | 0xB | 0xD | 0xE, 0..=14) => {}
        _ => {
            return Err(ReadError::Ion(
                start,
                format!("descriptor {td:02x} outside the KFX subset"),
            ))
        }
    }

    let body_len = if ln == 14 {
        usize::try_from(read_varuint(data, pos)?)
            .map_err(|_| ReadError::Ion(start, "body length too large".into()))?
    } else {
        ln as usize
    };

    let end = pos
        .checked_add(body_len)
        .filter(|&e| e <= data.len())
        .ok_or_else(|| ReadError::Ion(start, "body overruns buffer".into()))?;
    let body = &data[*pos..end];

    let value = match type_code {
        0x2 | 0x3 => {
            let mut mag: u64 = 0;
            if body.len() > 8 {
                return Err(ReadError::Ion(start, "int too large".into()));
            }
            for &b in body {
                mag = (mag << 8) | b as u64;
            }
            if type_code == 0x3 && mag == 0 {
                return Err(ReadError::Ion(start, "negative zero int".into()));
            }
            // The i64 subset boundary is exact: magnitude 2^63 as a
            // negint is i64::MIN, which the writer can emit.
            let v = if type_code == 0x2 {
                i64::try_from(mag).map_err(|_| ReadError::Ion(start, "int overflow".into()))?
            } else if mag == 1 << 63 {
                i64::MIN
            } else {
                -(i64::try_from(mag).map_err(|_| ReadError::Ion(start, "int overflow".into()))?)
            };
            RawValue::Int(v)
        }
        0x7 => {
            // Checked accumulation: the value (not the body length) is
            // what must fit — silent truncation would alias SIDs.
            let mut sid: u64 = 0;
            for &b in body {
                sid = (sid << 8) | b as u64;
                if sid > u32::MAX as u64 {
                    return Err(ReadError::Ion(start, "symbol SID exceeds u32".into()));
                }
            }
            RawValue::Sym(sid as u32)
        }
        0x8 => RawValue::Str(
            String::from_utf8(body.to_vec())
                .map_err(|_| ReadError::Ion(start, "invalid UTF-8".into()))?,
        ),
        0xB => {
            let mut items = Vec::new();
            let mut p = *pos;
            while p < end {
                items.push(parse_value(data, &mut p, depth + 1)?);
            }
            if p > end {
                return Err(ReadError::Ion(start, "list item overruns body".into()));
            }
            RawValue::List(items)
        }
        0xD => {
            let mut fields = Vec::new();
            let mut p = *pos;
            while p < end {
                let sid = read_sid(data, &mut p)?;
                fields.push((sid, parse_value(data, &mut p, depth + 1)?));
            }
            if p > end {
                return Err(ReadError::Ion(start, "struct field overruns body".into()));
            }
            RawValue::Struct(fields)
        }
        0xE => {
            let mut p = *pos;
            let annot_len = usize::try_from(read_varuint(data, &mut p)?)
                .map_err(|_| ReadError::Ion(start, "annotation length too large".into()))?;
            let annot_end = p
                .checked_add(annot_len)
                .filter(|&e| e <= end)
                .ok_or_else(|| ReadError::Ion(start, "annotations overrun body".into()))?;
            let mut annots = Vec::new();
            while p < annot_end {
                annots.push(read_sid(data, &mut p)?);
            }
            if p != annot_end {
                return Err(ReadError::Ion(
                    start,
                    "annotation SID overruns annotation length".into(),
                ));
            }
            if annots.is_empty() {
                return Err(ReadError::Ion(
                    start,
                    "annotation wrapper without annotations".into(),
                ));
            }
            let inner = parse_value(data, &mut p, depth + 1)?;
            // "It is illegal for an annotation to wrap another
            // annotation atomically" — containers holding annotated
            // values remain fine.
            if matches!(inner, RawValue::Annotated(..)) {
                return Err(ReadError::Ion(
                    start,
                    "annotation wrapper directly wraps another annotation".into(),
                ));
            }
            if p != end {
                return Err(ReadError::Ion(
                    start,
                    "excess data in annotation wrapper".into(),
                ));
            }
            RawValue::Annotated(annots, Box::new(inner))
        }
        _ => unreachable!("type codes filtered above"),
    };
    *pos = end;
    Ok(value)
}

/// A symbol-ID VarUInt (field name or annotation), rejected above
/// `u32::MAX` — the same checked-not-truncated rule as symbol values.
fn read_sid(data: &[u8], pos: &mut usize) -> Result<u32, ReadError> {
    let start = *pos;
    let v = read_varuint(data, pos)?;
    u32::try_from(v).map_err(|_| ReadError::Ion(start, "SID exceeds u32".into()))
}

fn read_varuint(data: &[u8], pos: &mut usize) -> Result<u64, ReadError> {
    let start = *pos;
    let mut v: u64 = 0;
    loop {
        let b = *data
            .get(*pos)
            .ok_or_else(|| ReadError::Ion(*pos, "truncated VarUInt".into()))?;
        *pos += 1;
        // Length cap (10 bytes = 70 payload bits) plus checked
        // accumulation: a 10-byte VarUInt whose value needs more than 64
        // bits must error, not silently shift the top bits out.
        if *pos - start > 10 {
            return Err(ReadError::Ion(start, "VarUInt too long".into()));
        }
        if v > u64::MAX >> 7 {
            return Err(ReadError::Ion(start, "VarUInt overflows u64".into()));
        }
        v = (v << 7) | (b & 0x7F) as u64;
        if b & 0x80 != 0 {
            return Ok(v);
        }
    }
}
