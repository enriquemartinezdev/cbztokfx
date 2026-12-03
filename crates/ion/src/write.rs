//! Ion binary writer for the KFX subset.

use crate::symtab::SymTable;
use crate::value::Value;
use crate::IonError;

/// Ion 1.0 binary version marker.
const BVM: [u8; 4] = [0xE0, 0x01, 0x00, 0xEA];

/// Encode one top-level value: BVM + value.
///
/// Shared symbols (field names, annotations, `Value::Sym`) are written
/// as their SID and cannot fail; a `Value::LocalSym` the table does not
/// declare is [`IonError::UndefinedSymbol`].
pub fn encode_top_level(value: &Value, symtab: &SymTable) -> Result<Vec<u8>, IonError> {
    let mut out = Vec::new();
    out.extend_from_slice(&BVM);
    encode_value(value, symtab, &mut out)?;
    Ok(out)
}

fn encode_value(value: &Value, symtab: &SymTable, out: &mut Vec<u8>) -> Result<(), IonError> {
    match value {
        Value::Int(v) => encode_int(*v, out),
        Value::Str(s) => {
            write_td(out, 0x8, s.len());
            out.extend_from_slice(s.as_bytes());
        }
        Value::Sym(sid) => encode_symbol(sid.get(), out),
        Value::LocalSym(text) => {
            let sid = symtab
                .local_sid(text)
                .ok_or_else(|| IonError::UndefinedSymbol(text.clone()))?;
            encode_symbol(sid, out);
        }
        Value::List(items) => {
            let mut body = Vec::new();
            for item in items {
                encode_value(item, symtab, &mut body)?;
            }
            write_td(out, 0xB, body.len());
            out.extend_from_slice(&body);
        }
        Value::Struct(fields) => {
            let mut body = Vec::new();
            for (name, val) in fields {
                write_varuint(&mut body, name.get() as u64);
                encode_value(val, symtab, &mut body)?;
            }
            // A struct body is never 1 byte (field id + value >= 2), so the
            // reserved 0xD1 "sorted struct" descriptor is unreachable here.
            write_td(out, 0xD, body.len());
            out.extend_from_slice(&body);
        }
        Value::Annotated(annots, inner) => {
            // Ion requires at least one annotation and forbids a wrapper
            // directly wrapping another wrapper; checked before any byte
            // is appended so this arm writes nothing on error.
            if annots.is_empty() {
                return Err(IonError::Invalid(
                    "annotation wrapper without annotation symbols".into(),
                ));
            }
            if matches!(**inner, Value::Annotated(..)) {
                return Err(IonError::Invalid(
                    "annotation wrapper directly wraps another annotation".into(),
                ));
            }
            let mut annot_bytes = Vec::new();
            for a in annots {
                write_varuint(&mut annot_bytes, a.get() as u64);
            }
            let mut body = Vec::new();
            write_varuint(&mut body, annot_bytes.len() as u64);
            body.extend_from_slice(&annot_bytes);
            encode_value(inner, symtab, &mut body)?;
            write_td(out, 0xE, body.len());
            out.extend_from_slice(&body);
        }
    }
    Ok(())
}

fn encode_symbol(sid: u32, out: &mut Vec<u8>) {
    let mag = minimal_be(sid as u64);
    write_td(out, 0x7, mag.len());
    out.extend_from_slice(&mag);
}

fn encode_int(v: i64, out: &mut Vec<u8>) {
    if v == 0 {
        out.push(0x20);
        return;
    }
    let (type_code, mag) = if v > 0 {
        (0x2, v as u64)
    } else {
        (0x3, (v as i128).unsigned_abs() as u64)
    };
    let bytes = minimal_be(mag);
    write_td(out, type_code, bytes.len());
    out.extend_from_slice(&bytes);
}

/// Minimal big-endian magnitude bytes; zero encodes as no bytes.
fn minimal_be(v: u64) -> Vec<u8> {
    let bytes = v.to_be_bytes();
    let skip = bytes.iter().take_while(|&&b| b == 0).count();
    bytes[skip..].to_vec()
}

/// Type descriptor: inline length below 14, else 14 + VarUInt length.
fn write_td(out: &mut Vec<u8>, type_code: u8, body_len: usize) {
    if body_len < 14 {
        out.push((type_code << 4) | body_len as u8);
    } else {
        out.push((type_code << 4) | 14);
        write_varuint(out, body_len as u64);
    }
}

/// VarUInt: big-endian 7-bit groups, high bit set on the final byte.
fn write_varuint(out: &mut Vec<u8>, mut v: u64) {
    let mut groups = [0u8; 10];
    let mut n = 0;
    loop {
        groups[n] = (v & 0x7F) as u8;
        v >>= 7;
        n += 1;
        if v == 0 {
            break;
        }
    }
    for i in (1..n).rev() {
        out.push(groups[i]);
    }
    out.push(groups[0] | 0x80);
}
