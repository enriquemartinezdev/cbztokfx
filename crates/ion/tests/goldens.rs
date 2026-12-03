//! Byte goldens for the Ion writer, including the canonical strings from
//! docs/ion.md "Encodings written" and a hand-derived doc-symbol-table
//! golden. The encodings the converter actually ships are pinned end to
//! end by the CLI output goldens; these pin the encoder's rules in
//! isolation. Reading the encodings back is tested in `kfxread`.

use ion::syms;
use ion::value::{Sid, Value};
use ion::write::encode_top_level;
use ion::{IonError, SymTable};

fn hexstr(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn enc(v: &Value) -> String {
    let st = SymTable::new(vec!["aa".into(), "bb".into()]).unwrap();
    hexstr(&encode_top_level(v, &st).unwrap())
}

#[test]
fn int_encodings() {
    assert_eq!(enc(&Value::Int(0)), "e00100ea20");
    assert_eq!(enc(&Value::Int(1)), "e00100ea2101");
    assert_eq!(enc(&Value::Int(255)), "e00100ea21ff");
    assert_eq!(enc(&Value::Int(256)), "e00100ea220100");
    assert_eq!(enc(&Value::Int(-1)), "e00100ea3101");
    assert_eq!(enc(&Value::Int(-256)), "e00100ea320100");
    // i64::MIN's magnitude is 2^63
    assert_eq!(enc(&Value::Int(i64::MIN)), "e00100ea388000000000000000");
}

#[test]
fn string_length_threshold() {
    // 13-byte body: inline length; 14-byte body: VarUInt length follows
    assert_eq!(
        enc(&Value::str("abcdefghijklm")),
        format!("e00100ea8d{}", hexstr(b"abcdefghijklm"))
    );
    assert_eq!(
        enc(&Value::str("abcdefghijklmn")),
        format!("e00100ea8e8e{}", hexstr(b"abcdefghijklmn"))
    );
    // two-byte VarUInt length at 128
    let s = "x".repeat(128);
    assert_eq!(
        enc(&Value::str(s.clone())),
        format!("e00100ea8e0180{}", hexstr(s.as_bytes()))
    );
    // three-byte VarUInt length at 16384 (2^14): groups 1, 0, 0 with the
    // high bit on the last. No corpus book reaches this width, so it is
    // pinned here rather than by the CLI output goldens.
    let s = "x".repeat(16384);
    assert_eq!(
        enc(&Value::str(s.clone())),
        format!("e00100ea8e010080{}", hexstr(s.as_bytes()))
    );
}

#[test]
fn symbol_encodings() {
    // docs/ion.md: `$155` -> 71 9B
    assert_eq!(enc(&Value::Sym(syms::ID)), "e00100ea719b");
    // $10, the first YJ_symbols SID (no constant: the converter never
    // emits it)
    assert_eq!(enc(&Value::Sym(Sid::new(10))), "e00100ea710a");
    // locals follow the import: "aa" is $835 = 0x0343, "bb" is $836
    assert_eq!(enc(&Value::local_sym("aa")), "e00100ea720343");
    assert_eq!(enc(&Value::local_sym("bb")), "e00100ea720344");
}

#[test]
fn undeclared_local_is_an_error() {
    let st = SymTable::new(vec!["aa".into()]).unwrap();
    for v in [
        Value::local_sym("zz"),
        // nested, and spelled like a shared symbol's name: locals are
        // looked up among the declared locals only
        Value::Struct(vec![(syms::ID, Value::List(vec![Value::local_sym("id")]))]),
    ] {
        match encode_top_level(&v, &st) {
            Err(IonError::UndefinedSymbol(text)) => assert!(text == "zz" || text == "id"),
            other => panic!("expected UndefinedSymbol, got {other:?}"),
        }
    }
    assert!(encode_top_level(&Value::local_sym("aa"), &st).is_ok());
}

#[test]
fn empty_annotation_is_error() {
    let st = SymTable::new(vec![]).unwrap();
    let v = Value::Annotated(vec![], Box::new(Value::Int(0)));
    assert!(matches!(
        encode_top_level(&v, &st),
        Err(IonError::Invalid(_))
    ));
}

#[test]
fn nested_annotation_is_error() {
    let st = SymTable::new(vec![]).unwrap();
    let v = Value::Annotated(
        vec![syms::NAME],
        Box::new(Value::Annotated(
            vec![syms::VERSION],
            Box::new(Value::Int(0)),
        )),
    );
    assert!(matches!(
        encode_top_level(&v, &st),
        Err(IonError::Invalid(_))
    ));
    // Legal: annotation on a container holding an annotated value.
    let v = Value::Annotated(
        vec![syms::NAME],
        Box::new(Value::List(vec![Value::Annotated(
            vec![syms::VERSION],
            Box::new(Value::Int(0)),
        )])),
    );
    assert!(encode_top_level(&v, &st).is_ok());
}

#[test]
fn format_capabilities_blob_golden() {
    // docs/container.md "Format capabilities": E00100EA E4 82 04D1 B0
    let v = Value::Annotated(
        vec![syms::FORMAT_CAPABILITIES],
        Box::new(Value::List(vec![])),
    );
    assert_eq!(enc(&v), "e00100eae48204d1b0");
}

#[test]
fn struct_field_ids_and_order() {
    let v = Value::Struct(vec![
        (syms::WIDTH, Value::Int(1280)),
        (syms::HEIGHT, Value::Int(1920)),
    ]);
    // width=$56 -> B8, height=$57 -> B9; 1280=0x0500, 1920=0x0780
    assert_eq!(enc(&v), "e00100ead8b8220500b9220780");
}

/// Doc-symbol-table golden, derived by hand from the Ion 1.0 binary spec.
/// Pins the shape the converter ships: `$3`-annotated struct with fields
/// in the order max_id (8), imports (6), symbols (7); one import
/// `YJ_symbols` version 10 carrying its own max_id; and the length rules
/// at each nesting level (short form below 14 bytes, long form `?E` +
/// VarUInt at 14 and above).
#[test]
fn doc_symbols_golden_hand_derived() {
    let st = SymTable::new(vec!["a".into(), "bb".into()]).unwrap();
    let rebuilt = st.doc_symbols_bytes().unwrap();
    let expected = concat!(
        "e00100ea",                 // BVM
        "eea7",                     // annotation wrapper, len 39
        "8183",                     // annots len 1, $3 = $ion_symbol_table
        "dea3",                     // struct, len 35
        "88220344",                 //   max_id (8): 836 = 834 imported + 2 locals
        "86be95",                   //   imports (6): list, len 21
        "de93",                     //     struct, len 19
        "848a594a5f73796d626f6c73", //       name (4): "YJ_symbols"
        "85210a",                   //       version (5): 10
        "88220342",                 //       max_id (8): 834
        "87b5",                     //   symbols (7): list, len 5
        "8161",                     //     "a"
        "826262",                   //     "bb"
    );
    assert_eq!(hexstr(&rebuilt), expected);
}
