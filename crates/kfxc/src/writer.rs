//! The container writer. Takes entities + dependency edges + options and
//! a sink — nothing else. Two-phase: pre-size the header (its size
//! depends only on the entity count and the symbol-table/trailer bytes),
//! seek past it, stream every entity exactly once through a SHA-1-teeing
//! writer, then seek back and write header + index table + trailer.

use std::collections::HashSet;
use std::io::{self, BufWriter, Seek, SeekFrom, Write};

use sha1::{Digest, Sha1};

use ion::syms;
use ion::value::Value;
use ion::write::encode_top_level;
use ion::{Sid, SymTable};

use crate::entity::{Dependencies, Entity, Payload};
use crate::KfxcError;

/// The fixed 21-byte ENTY record header (`ENTY`, v1, header_len 21,
/// BVM + struct{$410:0, $411:0}).
pub const ENTY_HEADER: [u8; 21] = [
    0x45, 0x4E, 0x54, 0x59, 0x01, 0x00, 0x15, 0x00, 0x00, 0x00, 0xE0, 0x01, 0x00, 0xEA, 0xD6, 0x03,
    0x9A, 0x20, 0x03, 0x9B, 0x20,
];

pub struct WriteOpts {
    pub container_id: String,
    pub application_version: String,
    pub package_version: String,
}

#[derive(Debug)]
pub struct Summary {
    pub header_len: u64,
    pub total_len: u64,
    pub payload_sha1: [u8; 20],
    pub entity_count: usize,
}

struct IndexEntry {
    id_sid: u32,
    type_sid: u32,
    offset: u64,
    length: u64,
}

/// Sort key of the storage order: the fragment-type id, with raw media
/// (`$417`) after every other type.
fn storage_rank(fragment_type: Sid) -> u32 {
    if fragment_type == syms::BC_RAW_MEDIA {
        u32::MAX
    } else {
        fragment_type.get()
    }
}

/// Write a complete KFX main container to `sink`.
///
/// Enforced invariants (loud errors, not assumptions): a caller-supplied
/// `$419` is rejected; duplicate entity ids are rejected; dependency
/// edges must reference stored entities.
///
/// Storage order is ascending fragment-type symbol id, the derived
/// `$419` included, except that raw media (`$417`) is stored last;
/// inside a type the entities keep the order supplied.
/// The doc-symbol locals and `$419 contains` are both the entity names
/// in that storage order. Dependency entries and their targets are
/// written in the order given.
///
/// Fragment types, field names and annotations are shared symbols
/// ([`Sid`]) written by number; entity ids are the only local symbols.
/// No symbol name is resolved, so an id is never compared against
/// shared-symbol names.
pub fn write_container<W: Write + Seek>(
    entities: Vec<Entity>,
    deps: &Dependencies,
    opts: &WriteOpts,
    sink: W,
) -> Result<Summary, KfxcError> {
    // ---- validation ----
    for e in &entities {
        if e.fragment_type == syms::CONTAINER_ENTITY_MAP {
            return Err(KfxcError::Invalid(
                "container_entity_map ($419) is writer-derived and must not be supplied".into(),
            ));
        }
    }
    {
        let mut seen: HashSet<(Option<&str>, Sid)> = HashSet::new();
        let mut seen_ids: HashSet<&str> = HashSet::new();
        for e in &entities {
            if !seen.insert((e.id.as_deref(), e.fragment_type)) {
                return Err(KfxcError::Invalid(format!(
                    "duplicate entity: id={:?} type={}",
                    e.id, e.fragment_type
                )));
            }
            if let Some(id) = &e.id {
                if !seen_ids.insert(id) {
                    return Err(KfxcError::Invalid(format!("duplicate entity id {id:?}")));
                }
            }
        }
        for (from, targets) in &deps.0 {
            if !seen_ids.contains(from.as_str()) {
                return Err(KfxcError::Invalid(format!(
                    "dependency source {from:?} is not a stored entity"
                )));
            }
            for t in targets {
                if !seen_ids.contains(t.as_str()) {
                    return Err(KfxcError::Invalid(format!(
                        "dependency target {t:?} (of {from:?}) is not a stored entity"
                    )));
                }
            }
        }
    }

    // ---- doc symbol locals: the entity names in storage order. The sort
    // is stable, which is what keeps the caller's order inside a type.
    let mut entities = entities;
    entities.sort_by_key(|e| storage_rank(e.fragment_type));
    let locals: Vec<String> = entities.iter().filter_map(|e| e.id.clone()).collect();

    // ---- $419: `contains` is that same list, so the two cannot drift
    let entity_map_struct = Value::Struct(vec![
        (
            syms::CONTAINER_LIST,
            Value::List(vec![Value::Struct(vec![
                (syms::ID, Value::str(opts.container_id.clone())),
                (
                    syms::CONTAINS,
                    Value::List(locals.iter().map(Value::local_sym).collect()),
                ),
            ])]),
        ),
        (
            syms::ENTITY_DEPENDENCIES,
            Value::List(
                deps.0
                    .iter()
                    .map(|(from, targets)| {
                        Value::Struct(vec![
                            (syms::ID, Value::local_sym(from)),
                            (
                                syms::MANDATORY_DEPENDENCIES,
                                Value::List(targets.iter().map(Value::local_sym).collect()),
                            ),
                        ])
                    })
                    .collect(),
            ),
        ),
    ]);
    let entity_map = Value::Annotated(
        vec![syms::CONTAINER_ENTITY_MAP],
        Box::new(entity_map_struct),
    );
    let symtab = SymTable::new(locals)?;

    // ---- storage order: $419 takes its place among the sorted entities
    let map_rank = storage_rank(syms::CONTAINER_ENTITY_MAP);
    let map_at = entities.partition_point(|e| storage_rank(e.fragment_type) <= map_rank);
    entities.insert(
        map_at,
        Entity {
            id: None,
            fragment_type: syms::CONTAINER_ENTITY_MAP,
            payload: Payload::Ion(entity_map),
        },
    );

    // ---- pre-size the header ----
    let entity_count = entities.len();
    let doc_symbols = symtab.doc_symbols_bytes()?;
    let format_caps = encode_top_level(
        &Value::Annotated(
            vec![syms::FORMAT_CAPABILITIES],
            Box::new(Value::List(vec![])),
        ),
        &symtab,
    )?;
    debug_assert_eq!(format_caps.len(), 9);

    let index_off: u64 = 18;
    let index_len = 24 * entity_count as u64;
    let doc_off = index_off + index_len;
    let doc_len = doc_symbols.len() as u64;
    let fcap_off = doc_off + doc_len;
    let fcap_len = format_caps.len() as u64;
    let ci_off = fcap_off + fcap_len;

    let ci_bytes = encode_top_level(
        &Value::Struct(vec![
            (syms::BC_CONT_ID, Value::str(opts.container_id.clone())),
            (syms::BC_COMPR_TYPE, Value::Int(0)),
            (syms::BC_DRM_SCHEME, Value::Int(0)),
            (syms::BC_INDEX_TAB_OFFSET, Value::Int(index_off as i64)),
            (syms::BC_INDEX_TAB_LENGTH, Value::Int(index_len as i64)),
            (syms::BC_DOC_SYMBOL_OFFSET, Value::Int(doc_off as i64)),
            (syms::BC_DOC_SYMBOL_LENGTH, Value::Int(doc_len as i64)),
            (syms::BC_CHUNK_SIZE, Value::Int(4096)),
            (syms::BC_FCAPABILITIES_OFFSET, Value::Int(fcap_off as i64)),
            (syms::BC_FCAPABILITIES_LENGTH, Value::Int(fcap_len as i64)),
        ]),
        &symtab,
    )?;
    let trailer_len = trailer_bytes(opts, &"0".repeat(40))?.len() as u64;
    let header_len = ci_off + ci_bytes.len() as u64 + trailer_len;

    // ---- stream entities at the header offset, SHA-1 teed ----
    let mut w = BufWriter::new(sink);
    w.seek(SeekFrom::Start(header_len))?;

    let mut sha = Sha1::new();
    let mut written: u64 = 0;
    let mut index: Vec<IndexEntry> = Vec::with_capacity(entity_count);

    let local_sid = |name: &str| -> Result<u32, KfxcError> {
        symtab
            .local_sid(name)
            .ok_or_else(|| KfxcError::Invalid(format!("unresolvable symbol {name:?}")))
    };

    let write_entity = |w: &mut BufWriter<W>,
                        sha: &mut Sha1,
                        written: &mut u64,
                        id_sid: u32,
                        type_sid: u32,
                        payload: &mut Payload|
     -> Result<IndexEntry, KfxcError> {
        let offset = *written;
        let mut tee = Tee {
            w,
            sha,
            count: written,
        };
        tee.write_all(&ENTY_HEADER)?;
        match payload {
            Payload::Ion(value) => {
                let bytes = encode_top_level(value, &symtab)?;
                tee.write_all(&bytes)?;
            }
            Payload::Raw(source) => {
                // $417 bcRawMedia payloads are raw bytes — no BVM framing
                source.write_to(&mut tee)?;
            }
        }
        Ok(IndexEntry {
            id_sid,
            type_sid,
            offset,
            length: *written - offset,
        })
    };

    let null_sid = syms::NULL_SYM.get();
    for mut e in entities {
        let id_sid = match &e.id {
            Some(id) => local_sid(id)?,
            None => null_sid,
        };
        let type_sid = e.fragment_type.get();
        index.push(write_entity(
            &mut w,
            &mut sha,
            &mut written,
            id_sid,
            type_sid,
            &mut e.payload,
        )?);
    }

    let payload_sha1: [u8; 20] = sha.finalize().into();
    let sha_hex: String = payload_sha1.iter().map(|b| format!("{b:02x}")).collect();

    // ---- assemble and write the header ----
    let mut header = Vec::with_capacity(header_len as usize);
    header.extend_from_slice(b"CONT");
    header.extend_from_slice(&2u16.to_le_bytes());
    header.extend_from_slice(&(header_len as u32).to_le_bytes());
    header.extend_from_slice(&(ci_off as u32).to_le_bytes());
    header.extend_from_slice(&(ci_bytes.len() as u32).to_le_bytes());
    for e in &index {
        header.extend_from_slice(&e.id_sid.to_le_bytes());
        header.extend_from_slice(&e.type_sid.to_le_bytes());
        header.extend_from_slice(&e.offset.to_le_bytes());
        header.extend_from_slice(&e.length.to_le_bytes());
    }
    header.extend_from_slice(&doc_symbols);
    header.extend_from_slice(&format_caps);
    header.extend_from_slice(&ci_bytes);
    header.extend_from_slice(&trailer_bytes(opts, &sha_hex)?);
    assert_eq!(header.len() as u64, header_len, "header pre-size mismatch");

    w.seek(SeekFrom::Start(0))?;
    w.write_all(&header)?;
    w.flush()?;

    Ok(Summary {
        header_len,
        total_len: header_len + written,
        payload_sha1,
        entity_count,
    })
}

/// The kfxgen trailer: pseudo-JSON with unquoted `key:`/`value:` keys.
/// The strings are written verbatim — the package string contains
/// LITERAL `[33m`/`[m` brackets and no ESC bytes.
fn trailer_bytes(opts: &WriteOpts, sha_hex: &str) -> Result<Vec<u8>, KfxcError> {
    for (label, s) in [
        ("container id", &opts.container_id),
        ("application_version", &opts.application_version),
        ("package_version", &opts.package_version),
    ] {
        if s.bytes()
            .any(|b| b == b'"' || b == b'\\' || !(0x20..=0x7e).contains(&b))
        {
            return Err(KfxcError::Invalid(format!(
                "{label} contains bytes that cannot appear in the kfxgen trailer: {s:?}"
            )));
        }
    }
    Ok(format!(
        "[{{key:\"kfxgen_package_version\",value:\"{}\"}},\
         {{key:\"kfxgen_application_version\",value:\"{}\"}},\
         {{key:\"kfxgen_payload_sha1\",value:\"{}\"}},\
         {{key:\"kfxgen_acr\",value:\"{}\"}}]",
        opts.package_version, opts.application_version, sha_hex, opts.container_id
    )
    .into_bytes())
}

/// Write-through tee: counts bytes and feeds the payload SHA-1.
struct Tee<'a, W: Write> {
    w: &'a mut W,
    sha: &'a mut Sha1,
    count: &'a mut u64,
}

impl<W: Write> Write for Tee<'_, W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.w.write(buf)?;
        self.sha.update(&buf[..n]);
        *self.count += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.w.flush()
    }
}
