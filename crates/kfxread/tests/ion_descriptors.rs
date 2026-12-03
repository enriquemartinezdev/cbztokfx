//! Descriptor acceptance sweep: the Ion 1.0 spec's illegal-descriptor
//! table (all 48 descriptors that "must cause parsing errors",
//! generated from the table's ranges so the count is self-checking),
//! the spec-legal descriptors outside the KFX subset (rejected too),
//! and positive controls on the subset's own boundary descriptors so an
//! over-rejecting reader cannot pass.
//!
//! Filler discipline: each case supplies enough valid-looking bytes
//! that a reader which *accepted* the descriptor would parse to Ok —
//! for length-carrying descriptors the filler is exactly the claimed
//! body (consumed on acceptance), and for descriptor-only forms (bool,
//! null, L=0) there is no filler. Without this, the
//! trailing-bytes error would mask silent acceptances.

use kfxread::{parse_top_level, RawValue};

/// All 48 illegal descriptors from the spec table.
fn illegal_descriptors() -> Vec<u8> {
    let mut d: Vec<u8> = Vec::new();
    d.extend(0x12..=0x1E); // bool: L 2–14
    d.push(0x30); // negint: L 0 (negative zero)
    d.extend([0x41, 0x42, 0x43, 0x45, 0x46, 0x47]); // float: L 1–3, 5–7
    d.extend(0x49..=0x4E); // float: L 9–14
    d.extend([0x60, 0x61]); // timestamp: L 0–1
    d.extend([0xE0, 0xE1, 0xE2, 0xEF]); // annotation: L 0–2, 15
    d.extend(0xF0..=0xFF); // reserved: all L
    d
}

/// Spec-legal descriptors the writer never emits: one representative
/// per excluded type, plus every null and NOP-pad form.
fn outside_subset_descriptors() -> Vec<u8> {
    let mut d: Vec<u8> = vec![
        0x00, 0x01, 0x0E, // NOP padding: L 0, inline, VarUInt
        0x10, 0x11, // bool
        0x40, 0x44, 0x48, // float: short form, 32-bit, 64-bit
        0x50, 0x52, // decimal
        0x62, // timestamp
        0x90, 0x92, // clob
        0xA0, 0xA2, // blob
        0xC0, 0xC2, // sexp
    ];
    // null.null (0x0F) and the typed null of every type
    d.extend((0x0..=0xD).map(|t| (t << 4) | 0x0F));
    d
}

/// BVM + descriptor + filler sized so acceptance would yield Ok.
fn case_bytes(td: u8) -> Vec<u8> {
    let mut d = vec![0xE0, 0x01, 0x00, 0xEA, td];
    let (type_code, ln) = (td >> 4, td & 0x0F);
    match (type_code, ln) {
        // descriptor-only forms: bool, nulls, L=0
        (0x1, _) | (_, 15) | (_, 0) => {}
        // VarUInt length: claim 4 body bytes and supply them
        (_, 14) => {
            d.push(0x84);
            d.extend([0u8; 4]);
        }
        // inline length: supply exactly the claimed body
        (_, n) => d.extend(std::iter::repeat_n(0u8, n as usize)),
    }
    d
}

#[test]
fn all_48_illegal_descriptors_are_rejected() {
    let table = illegal_descriptors();
    assert_eq!(table.len(), 48, "spec table has exactly 48 entries");
    for td in table {
        let d = case_bytes(td);
        assert!(
            parse_top_level(&d).is_err(),
            "descriptor 0x{td:02X} must be rejected (input {d:02X?})"
        );
    }
}

#[test]
fn spec_legal_descriptors_outside_the_subset_are_rejected() {
    for td in outside_subset_descriptors() {
        let d = case_bytes(td);
        let err = parse_top_level(&d).expect_err(&format!(
            "descriptor 0x{td:02X} is outside the KFX subset (input {d:02X?})"
        ));
        assert!(err.to_string().contains("outside the KFX subset"), "{err}");
    }
    // A NOP pad after the value is not padding either: the value is
    // followed by an unsupported descriptor.
    assert!(parse_top_level(&[0xE0, 0x01, 0x00, 0xEA, 0x20, 0x00]).is_err());
    // Nor is one nested in a list or as a struct field value.
    assert!(parse_top_level(&[0xE0, 0x01, 0x00, 0xEA, 0xB1, 0x00]).is_err());
    assert!(parse_top_level(&[0xE0, 0x01, 0x00, 0xEA, 0xD2, 0x80, 0x00]).is_err());
}

#[test]
fn e0_is_rejected_even_as_a_full_bvm() {
    // KFX-contract decision: a region is one BVM + one value, so 0xE0 in
    // value position is malformed even when followed by 01 00 EA.
    assert!(parse_top_level(&[0xE0, 0x01, 0x00, 0xEA, 0xE0, 0x01, 0x00, 0xEA, 0x20]).is_err());
    // Nested: a list containing 0xE0.
    assert!(parse_top_level(&[0xE0, 0x01, 0x00, 0xEA, 0xB1, 0xE0]).is_err());
}

#[test]
fn negative_zero_magnitude_rejected() {
    // 0x30 is in the table; a padded negative zero (31 00) is equally
    // illegal ("negative zero is illegal") though not a table row.
    assert!(parse_top_level(&[0xE0, 0x01, 0x00, 0xEA, 0x31, 0x00]).is_err());
}

#[test]
fn subset_boundary_descriptors_still_parse() {
    let cases: &[(&[u8], RawValue)] = &[
        (&[0x20], RawValue::Int(0)),
        (&[0x31, 0x01], RawValue::Int(-1)),
        (&[0x70], RawValue::Sym(0)),
        (&[0x80], RawValue::Str(String::new())),
        (&[0xB0], RawValue::List(vec![])),
        (&[0xD0], RawValue::Struct(vec![])),
        (
            &[0xE3, 0x81, 0x84, 0x20],
            RawValue::Annotated(vec![4], Box::new(RawValue::Int(0))),
        ),
    ];
    for (body, expected) in cases {
        let mut d = vec![0xE0, 0x01, 0x00, 0xEA];
        d.extend_from_slice(body);
        assert_eq!(
            &parse_top_level(&d).unwrap(),
            expected,
            "subset input {body:02X?} must parse"
        );
    }
}
