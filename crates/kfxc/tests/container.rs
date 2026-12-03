//! Synthetic container round-trip: build a container with Ion + raw
//! entities, walk the index table from the header offsets, recompute the
//! trailer SHA-1, and verify `$419` derivation — no sample file needed.

use std::io::Cursor;

use ion::syms;
use ion::value::Value;
use kfxc::{write_container, Dependencies, Entity, Payload, WriteOpts};
use kfxread::container::{assert_conventions, entity_payload, parse};
use kfxread::{parse_top_level, RawValue};

fn opts() -> WriteOpts {
    WriteOpts {
        container_id: "CR!TESTTESTTESTTESTTESTTESTTEST".into(),
        application_version: "20.12.238.0".into(),
        package_version: "PackageVersion:YJReaderSDK-1.0.x.x GitSHA:[33mc805492[m Month-Day:04-22"
            .into(),
    }
}

fn sample_entities() -> (Vec<Entity>, Dependencies) {
    let raw = |bytes: Vec<u8>| -> Payload {
        let mut data = Some(bytes);
        Payload::Raw(Box::new(move |w: &mut dyn std::io::Write| {
            let b = data.take().expect("raw source invoked exactly once");
            w.write_all(&b)?;
            Ok(b.len() as u64)
        }))
    };
    let entities = vec![
        // deliberately out of storage order: writer must sort
        Entity {
            id: Some("resource/rsrcT".into()),
            fragment_type: syms::BC_RAW_MEDIA,
            payload: raw(vec![0xFF, 0xD8, 0xFF, 0xD9]),
        },
        Entity::ion(
            None,
            syms::DOCUMENT_DATA,
            Value::Struct(vec![(syms::MAX_ID, Value::Int(30))]),
        ),
        Entity::ion(
            Some("c0"),
            syms::SECTION,
            Value::Struct(vec![(syms::SECTION_NAME, Value::local_sym("c0"))]),
        ),
        Entity::ion(
            Some("e2"),
            syms::EXTERNAL_RESOURCE,
            Value::Struct(vec![(syms::RESOURCE_NAME, Value::local_sym("e2"))]),
        ),
        Entity::ion(None, syms::CONTENT_FEATURES, Value::Struct(vec![])),
        Entity {
            id: Some("resource/rsrcA".into()),
            fragment_type: syms::BC_RAW_MEDIA,
            payload: raw(vec![1, 2, 3, 4, 5]),
        },
    ];
    let deps = Dependencies(vec![
        ("e2".into(), vec!["resource/rsrcT".into()]),
        ("c0".into(), vec!["e2".into()]),
    ]);
    (entities, deps)
}

#[test]
fn round_trip_and_conventions() {
    let (entities, deps) = sample_entities();
    let mut buf = Cursor::new(Vec::new());
    let summary = write_container(entities, &deps, &opts(), &mut buf).unwrap();
    let data = buf.into_inner();
    assert_eq!(summary.total_len as usize, data.len());
    assert_eq!(summary.entity_count, 7); // 6 + $419

    assert_conventions(&data, "20.12.238.0", &opts().package_version);

    let parsed = parse(&data).unwrap();
    // storage order: ascending fragment-type id, raw media last
    let type_order: Vec<u32> = parsed.entries.iter().map(|e| e.type_sid).collect();
    let expected = [
        syms::EXTERNAL_RESOURCE,    // $164
        syms::SECTION,              // $260
        syms::CONTAINER_ENTITY_MAP, // $419
        syms::DOCUMENT_DATA,        // $538
        syms::CONTENT_FEATURES,     // $585
        syms::BC_RAW_MEDIA,         // $417
        syms::BC_RAW_MEDIA,         // $417
    ];
    assert_eq!(type_order, expected);
    // inside a type: the order supplied, not an order of the names
    let storage_names = ["e2", "c0", "resource/rsrcT", "resource/rsrcA"];
    let named: Vec<&str> = parsed
        .entries
        .iter()
        .filter(|e| e.id_sid != syms::NULL_SYM)
        .map(|e| parsed.local_name(e.id_sid).unwrap())
        .collect();
    assert_eq!(named, storage_names);

    // locals: the entity names in storage order
    assert_eq!(parsed.locals, storage_names);
    assert_eq!(parsed.import_max_id, 834);
    assert_eq!(parsed.struct_max_id, 838);

    // $419: dependency entries and targets exactly as given (the
    // annotation and `contains` are covered by assert_conventions)
    let map = parsed
        .entries
        .iter()
        .find(|e| e.type_sid == syms::CONTAINER_ENTITY_MAP)
        .unwrap();
    let payload = parse_top_level(entity_payload(&data, &parsed, map).unwrap()).unwrap();
    let RawValue::Annotated(_, map) = &payload else {
        panic!("$419 payload is not annotated: {payload:?}");
    };
    let names = |v: &RawValue| -> Vec<String> {
        v.as_list()
            .unwrap()
            .iter()
            .map(|s| parsed.sym_or_id(s.as_sym().unwrap()))
            .collect()
    };
    let written_deps: Vec<(String, Vec<String>)> = map
        .field(syms::ENTITY_DEPENDENCIES)
        .unwrap()
        .as_list()
        .unwrap()
        .iter()
        .map(|d| {
            (
                parsed.sym_or_id(d.field(syms::ID).unwrap().as_sym().unwrap()),
                names(d.field(syms::MANDATORY_DEPENDENCIES).unwrap()),
            )
        })
        .collect();
    assert_eq!(written_deps, deps.0);

    // raw payload bytes stored verbatim after the 21-byte ENTY header
    // (no BVM framing — $417 payloads are raw)
    let rsrct = parsed
        .entries
        .iter()
        .find(|e| parsed.local_name(e.id_sid) == Some("resource/rsrcT"))
        .unwrap();
    let payload = entity_payload(&data, &parsed, rsrct).unwrap();
    assert_eq!(payload, [0xFF, 0xD8, 0xFF, 0xD9]);
}

#[test]
fn determinism_byte_identical() {
    let mut out1 = Cursor::new(Vec::new());
    let mut out2 = Cursor::new(Vec::new());
    let (e1, d1) = sample_entities();
    let (e2, d2) = sample_entities();
    write_container(e1, &d1, &opts(), &mut out1).unwrap();
    write_container(e2, &d2, &opts(), &mut out2).unwrap();
    assert_eq!(out1.into_inner(), out2.into_inner());
}

#[test]
fn rejects_supplied_419() {
    let e = vec![Entity::ion(
        None,
        syms::CONTAINER_ENTITY_MAP,
        Value::Struct(vec![]),
    )];
    let err = write_container(
        e,
        &Dependencies::default(),
        &opts(),
        Cursor::new(Vec::new()),
    )
    .unwrap_err();
    assert!(err.to_string().contains("writer-derived"), "{err}");
}

#[test]
fn rejects_duplicate_ids() {
    let e = vec![
        Entity::ion(Some("c0"), syms::SECTION, Value::Struct(vec![])),
        Entity::ion(Some("c0"), syms::STORYLINE, Value::Struct(vec![])),
    ];
    let err = write_container(
        e,
        &Dependencies::default(),
        &opts(),
        Cursor::new(Vec::new()),
    )
    .unwrap_err();
    assert!(err.to_string().contains("duplicate entity id"), "{err}");
}

#[test]
fn rejects_dangling_dependency() {
    let e = vec![Entity::ion(
        Some("c0"),
        syms::SECTION,
        Value::Struct(vec![]),
    )];
    let deps = Dependencies(vec![("c0".into(), vec!["e9".into()])]);
    let err = write_container(e, &deps, &opts(), Cursor::new(Vec::new())).unwrap_err();
    assert!(err.to_string().contains("not a stored entity"), "{err}");
}

#[test]
fn trailer_rejects_unprintable_generator_strings() {
    let (entities, deps) = sample_entities();
    let mut o = opts();
    o.package_version = "has\x1besc".into();
    let err = write_container(entities, &deps, &o, Cursor::new(Vec::new())).unwrap_err();
    assert!(err.to_string().contains("trailer"), "{err}");
}
