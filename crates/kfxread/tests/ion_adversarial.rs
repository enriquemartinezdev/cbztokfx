//! Adversarial inputs for the Ion reader: crafted length fields and
//! nesting that must produce `Err`, never a panic or stack overflow.
//! The reader only ever sees the converter's own output, so these guard
//! against a writer bug surfacing as a crash in the container checks
//! instead of a clean test failure.

use kfxread::{parse_top_level, RawValue};

/// 10-byte VarUInt legitimately decoding to `u64::MAX` (payload
/// 1 + 63 one-bits). Must stay a *valid* encoding: these tests exercise
/// the `pos + body_len` overflow paths, which a VarUInt-level decode
/// error would mask.
fn varuint_u64_max() -> Vec<u8> {
    let mut v = vec![0x01];
    v.extend([0x7F; 8]);
    v.push(0xFF);
    v
}

#[test]
fn length_field_overflow_is_error() {
    // 0x8E = string with VarUInt body length; body_len = u64::MAX makes
    // `pos + body_len` wrap below `pos`, passing the `end > data.len()`
    // check and panicking in the body slice. 15 bytes total.
    let mut d = vec![0xE0, 0x01, 0x00, 0xEA, 0x8E];
    d.extend(varuint_u64_max());
    assert!(parse_top_level(&d).is_err());
}

#[test]
fn varuint_65_bit_value_is_error_not_wrap() {
    // A 10-byte VarUInt encoding exactly 2^64 (bit 64 set, all lower
    // bits clear). Unchecked accumulation would shift that bit out and
    // decode 0, making this an *empty string that parses fine*; the
    // checked accumulation must error instead.
    let mut d = vec![0xE0, 0x01, 0x00, 0xEA, 0x8E, 0x02];
    d.extend([0x00; 8]);
    d.push(0x80);
    let err = parse_top_level(&d).unwrap_err();
    assert!(err.to_string().contains("VarUInt overflows"), "{err}");
    // The largest encodable length still decodes (and then fails only
    // for overrunning the buffer).
    let mut d = vec![0xE0, 0x01, 0x00, 0xEA, 0x8E];
    d.extend(varuint_u64_max());
    let err = parse_top_level(&d).unwrap_err();
    assert!(err.to_string().contains("overruns"), "{err}");
}

#[test]
fn annotation_length_overflow_is_error() {
    // 0xEE = annotation wrapper, VarUInt total length 11 (in bounds);
    // the annot_len VarUInt inside decodes to u64::MAX, overflowing
    // `p + annot_len`.
    let mut d = vec![0xE0, 0x01, 0x00, 0xEA, 0xEE, 0x8B];
    d.extend(varuint_u64_max());
    d.push(0x20); // body filler so the outer length is satisfied
    assert!(parse_top_level(&d).is_err());
}

#[test]
fn annotation_length_overrunning_body_is_error() {
    // annot_len (5) larger than the wrapper body (2): must error, not
    // read annotation SIDs from whatever follows the wrapper.
    let d = vec![0xE0, 0x01, 0x00, 0xEA, 0xE2, 0x85, 0x81, 0x20];
    assert!(parse_top_level(&d).is_err());
}

#[test]
fn deep_nesting_is_error_not_stack_overflow() {
    // ~200k nested lists previously aborted the process (uncatchable
    // stack overflow). Each 0xB1 declares a 1-byte list body.
    let mut d = vec![0xE0, 0x01, 0x00, 0xEA];
    d.extend(std::iter::repeat_n(0xB1, 200_000));
    assert!(parse_top_level(&d).is_err());
}

#[test]
fn moderate_nesting_still_parses() {
    // 100 levels stays under the depth cap: build lists from the inside
    // out with correct length nibbles/VarUInts.
    let mut v = vec![0xB0u8]; // innermost: empty list
    for _ in 0..100 {
        let mut w = Vec::new();
        if v.len() < 14 {
            w.push(0xB0 | v.len() as u8);
        } else {
            w.push(0xBE);
            if v.len() < 128 {
                w.push(0x80 | v.len() as u8);
            } else {
                assert!(v.len() < 1 << 14);
                w.push((v.len() >> 7) as u8);
                w.push(0x80 | (v.len() & 0x7F) as u8);
            }
        }
        w.extend(&v);
        v = w;
    }
    let mut d = vec![0xE0, 0x01, 0x00, 0xEA];
    d.extend(v);
    assert!(parse_top_level(&d).is_ok());
}

#[test]
fn truncated_container_body_is_error() {
    // Body length claims 4 bytes but only 2 remain.
    let d = vec![0xE0, 0x01, 0x00, 0xEA, 0xB4, 0x21, 0x01];
    assert!(parse_top_level(&d).is_err());
}

// ---- strict single-value contract ----

#[test]
fn trailing_bytes_after_top_level_is_error() {
    // KFX regions hold exactly one value; a second value is corruption.
    let d = vec![0xE0, 0x01, 0x00, 0xEA, 0x20, 0x20];
    assert!(parse_top_level(&d).is_err());
}

#[test]
fn no_value_is_error() {
    // A region must contain a value: a bare BVM fails.
    assert!(parse_top_level(&[0xE0, 0x01, 0x00, 0xEA]).is_err());
}

// ---- strict annotation wrappers ----

#[test]
fn annotation_zero_annots_is_error() {
    // annot_len 0, int 0 inner: body exactly 2 bytes, so the
    // zero-annotation check is what fires, nothing else.
    let d = vec![0xE0, 0x01, 0x00, 0xEA, 0xE2, 0x80, 0x20];
    assert!(parse_top_level(&d).is_err());
}

#[test]
fn annotation_excess_data_is_error() {
    // one SID, int 0 inner, stray 0x20 before the wrapper's end
    let d = vec![0xE0, 0x01, 0x00, 0xEA, 0xE4, 0x81, 0x84, 0x20, 0x20];
    assert!(parse_top_level(&d).is_err());
}

#[test]
fn annotation_sid_straddles_annot_end_is_error() {
    // annot_len = 1 but the first SID VarUInt is 2 bytes (04 D1)
    let d = vec![0xE0, 0x01, 0x00, 0xEA, 0xE4, 0x81, 0x04, 0xD1, 0x20];
    assert!(parse_top_level(&d).is_err());
}

#[test]
fn minimal_annotation_wrapper_parses() {
    // Positive control: smallest legal wrapper (L=3, one SID, int 0 inner).
    let d = vec![0xE0, 0x01, 0x00, 0xEA, 0xE3, 0x81, 0x84, 0x20];
    let v = parse_top_level(&d).unwrap();
    assert_eq!(v, RawValue::Annotated(vec![4], Box::new(RawValue::Int(0))));
}

// ---- checked SID accumulation ----

#[test]
fn oversized_sid_is_error() {
    // 5-byte magnitude 2^32: silently truncated to SID 0 before the
    // checked accumulation existed.
    let d = vec![0xE0, 0x01, 0x00, 0xEA, 0x75, 0x01, 0x00, 0x00, 0x00, 0x00];
    assert!(parse_top_level(&d).is_err());
    // Zero-padded body with a small value stays accepted (the spec has
    // no minimality rule): the value, not the body length, must fit.
    let d = vec![0xE0, 0x01, 0x00, 0xEA, 0x75, 0x00, 0x00, 0x00, 0x00, 0x9B];
    assert_eq!(
        parse_top_level(&d).unwrap(),
        RawValue::Sym(ion::syms::ID.get())
    );
}

#[test]
fn struct_field_sid_over_u32_is_error() {
    // Field-name VarUInt 2^32 (5 bytes) used to truncate to SID 0.
    let d = vec![
        0xE0, 0x01, 0x00, 0xEA, 0xD6, 0x10, 0x00, 0x00, 0x00, 0x80, 0x20,
    ];
    assert!(parse_top_level(&d).is_err());
}

#[test]
fn annotation_sid_over_u32_is_error() {
    // Annotation SID VarUInt 2^32 used to truncate to SID 0.
    let d = vec![
        0xE0, 0x01, 0x00, 0xEA, 0xE7, 0x85, 0x10, 0x00, 0x00, 0x00, 0x80, 0x20,
    ];
    assert!(parse_top_level(&d).is_err());
}

// ---- directly nested annotation wrappers ----

#[test]
fn nested_annotation_is_error() {
    // name::(version::0) — a wrapper atomically wrapping a wrapper.
    let d = vec![
        0xE0, 0x01, 0x00, 0xEA, 0xE6, 0x81, 0x84, 0xE3, 0x81, 0x85, 0x20,
    ];
    assert!(parse_top_level(&d).is_err());
}

#[test]
fn annotation_on_container_of_annotated_values_parses() {
    // Positive control: "it is legal to have an annotation on a
    // container that holds annotated values" — name::[version::0]
    let d = vec![
        0xE0, 0x01, 0x00, 0xEA, 0xE7, 0x81, 0x84, 0xB4, 0xE3, 0x81, 0x85, 0x20,
    ];
    assert_eq!(
        parse_top_level(&d).unwrap(),
        RawValue::Annotated(
            vec![4],
            Box::new(RawValue::List(vec![RawValue::Annotated(
                vec![5],
                Box::new(RawValue::Int(0))
            )]))
        )
    );
}

// ---- sorted structs ----

#[test]
fn sorted_struct_is_error() {
    // A well-formed sorted struct per spec (VarUInt length 2, field SID
    // 11, int 0) must fail with the explicit rejection, not an
    // incidental overrun.
    let d = vec![0xE0, 0x01, 0x00, 0xEA, 0xD1, 0x82, 0x8B, 0x20];
    let err = parse_top_level(&d).unwrap_err();
    assert!(err.to_string().contains("sorted struct"), "{err}");
}
