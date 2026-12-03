//! The reader against the writer: what `ion` encodes, `kfxread` decodes
//! to the same value.

use ion::syms;
use ion::value::Value;
use ion::write::encode_top_level;
use ion::SymTable;
use kfxread::{parse_top_level, RawValue};

#[test]
fn i64_min_roundtrip() {
    // The i64 boundary is exact in both directions: i64::MIN's 2^63
    // magnitude round-trips through the reader.
    let bytes = encode_top_level(&Value::Int(i64::MIN), &SymTable::new(vec![]).unwrap()).unwrap();
    assert_eq!(parse_top_level(&bytes).unwrap(), RawValue::Int(i64::MIN));
}

#[test]
fn reader_roundtrip() {
    let st = SymTable::new(vec!["aa".into()]).unwrap();
    let v = Value::Struct(vec![
        (syms::ID, Value::Int(14)),
        (syms::LAYOUT, Value::Sym(syms::SCALE_FIT)),
        (
            syms::CONTENT_LIST,
            Value::List(vec![Value::str("hello"), Value::Int(-7)]),
        ),
        (syms::LOCATION, Value::local_sym("aa")),
    ]);
    let bytes = encode_top_level(&v, &st).unwrap();
    let raw = parse_top_level(&bytes).unwrap();
    let RawValue::Struct(fields) = &raw else {
        panic!("expected struct")
    };
    assert_eq!(fields[0].0, syms::ID);
    assert_eq!(fields[0].1, RawValue::Int(14));
    assert_eq!(fields[1].0, syms::LAYOUT);
    assert!(fields[1].1.is_sym(syms::SCALE_FIT), "{:?}", fields[1].1);
    let RawValue::List(items) = &fields[2].1 else {
        panic!("expected list")
    };
    assert_eq!(items.len(), 2);
    assert_eq!(items[0], RawValue::Str("hello".into()));
    assert_eq!(items[1], RawValue::Int(-7));
    assert_eq!(
        fields[3].1,
        RawValue::Sym(ion::symtab::YJ_SYMBOLS_MAX_ID + 1)
    );
}

/// The reader agrees with the hand decoding of the doc symbol table in
/// `ion`'s `doc_symbols_golden_hand_derived`.
#[test]
fn doc_symbols_roundtrip() {
    let st = SymTable::new(vec!["a".into(), "bb".into()]).unwrap();
    let rebuilt = st.doc_symbols_bytes().unwrap();
    let parsed = parse_top_level(&rebuilt).unwrap();
    let RawValue::Annotated(annots, inner) = &parsed else {
        panic!("doc symbols must be annotated")
    };
    assert_eq!(annots, &[syms::ION_SYMBOL_TABLE]);
    assert_eq!(inner.field(syms::MAX_ID).unwrap().as_int(), Some(836));
    let import = &inner.field(syms::IMPORTS).unwrap().as_list().unwrap()[0];
    assert_eq!(
        import.field(syms::NAME).unwrap().as_str(),
        Some("YJ_symbols")
    );
    assert_eq!(import.field(syms::VERSION).unwrap().as_int(), Some(10));
    assert_eq!(import.field(syms::MAX_ID).unwrap().as_int(), Some(834));
    let locals: Vec<&str> = inner
        .field(syms::SYMBOLS)
        .unwrap()
        .as_list()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(locals, ["a", "bb"]);
}
