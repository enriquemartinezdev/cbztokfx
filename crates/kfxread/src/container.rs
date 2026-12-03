//! Raw container parsing and convention checks (no normalization).
//!
//! It reads the header fields, the on-disk entity
//! index, the doc symbol table (±9 import quirk), the `$419` payload and
//! the kfxgen trailer directly from bytes — a normalizing reader
//! re-sorts fragments and rebuilds `$419`, so ordering can only be
//! verified here.

use ion::{syms, Sid};

use crate::value::{parse_top_level, RawValue};
use crate::ReadError;

pub struct IndexEntry {
    pub id_sid: u32,
    pub type_sid: u32,
    pub offset: u64,
    pub length: u64,
}

pub struct Parsed {
    pub version: u16,
    pub header_len: u64,
    pub container_id: String,
    pub chunk_size: i64,
    pub compression_type: i64,
    pub drm_scheme: i64,
    pub entries: Vec<IndexEntry>,
    pub import_max_id: u32,
    pub struct_max_id: u32,
    pub locals: Vec<String>,
    pub trailer: Vec<u8>,
    /// `$594`/`$595` format capabilities region (containers v2+), if any.
    pub format_caps_region: Option<(usize, usize)>,
}

impl Parsed {
    /// The text of a document-local SID: one above the import max_id
    /// that the doc symbol table declares. System and YJ_symbols SIDs
    /// have no name here — no name table exists — and neither does a SID
    /// no table defines.
    pub fn local_name(&self, sid: u32) -> Option<&str> {
        self.locals
            .get(sid.checked_sub(self.import_max_id.checked_add(1)?)? as usize)
            .map(|s| s.as_str())
    }

    /// `local_name`, or `$nnn` for every other SID: shared symbols are
    /// known by number only, and a SID no table defines — which the
    /// symbols spec says must error — has to show up in check output
    /// (and mismatch) rather than degrade to an empty or missing name.
    pub fn sym_or_id(&self, sid: u32) -> String {
        self.local_name(sid)
            .map(str::to_string)
            .unwrap_or_else(|| format!("${sid}"))
    }
}

/// A symbol-table `max_id` as a SID: negative or above `u32::MAX` is
/// corruption to report, not a value to wrap.
fn sid_from_int(v: i64, what: &str) -> Result<u32, ReadError> {
    u32::try_from(v).map_err(|_| ReadError::Container(format!("{what} {v} out of range")))
}

fn get_int(v: &RawValue, sid: Sid, what: &str) -> Result<i64, ReadError> {
    v.field(sid)
        .and_then(RawValue::as_int)
        .ok_or_else(|| ReadError::Container(format!("container info missing {sid} ({what})")))
}

fn get_usize(v: &RawValue, sid: Sid, what: &str) -> Result<usize, ReadError> {
    usize::try_from(get_int(v, sid, what)?)
        .map_err(|_| ReadError::Container(format!("container info {sid} ({what}) negative")))
}

/// `&data[off..off + len]` with overflow- and bounds-checked arithmetic.
fn region<'a>(data: &'a [u8], off: usize, len: usize, what: &str) -> Result<&'a [u8], ReadError> {
    off.checked_add(len)
        .and_then(|end| data.get(off..end))
        .ok_or_else(|| ReadError::Container(format!("{what} out of bounds")))
}

/// Parse the container's raw structure.
pub fn parse(data: &[u8]) -> Result<Parsed, ReadError> {
    if data.len() < 18 || &data[0..4] != b"CONT" {
        return Err(ReadError::Container("not a CONT container".into()));
    }
    let version = u16::from_le_bytes(data[4..6].try_into().unwrap());
    let header_len = u32::from_le_bytes(data[6..10].try_into().unwrap()) as u64;
    let ci_off = u32::from_le_bytes(data[10..14].try_into().unwrap()) as usize;
    let ci_len = u32::from_le_bytes(data[14..18].try_into().unwrap()) as usize;
    let ci = parse_top_level(region(data, ci_off, ci_len, "container info")?)?;
    let container_id = ci
        .field(syms::BC_CONT_ID)
        .and_then(RawValue::as_str)
        .ok_or_else(|| ReadError::Container("container info missing $409".into()))?
        .to_string();
    let index_off = get_usize(&ci, syms::BC_INDEX_TAB_OFFSET, "index table offset")?;
    let index_len = get_usize(&ci, syms::BC_INDEX_TAB_LENGTH, "index table length")?;
    let doc_off = get_usize(&ci, syms::BC_DOC_SYMBOL_OFFSET, "doc symbol offset")?;
    let doc_len = get_usize(&ci, syms::BC_DOC_SYMBOL_LENGTH, "doc symbol length")?;
    let chunk_size = get_int(&ci, syms::BC_CHUNK_SIZE, "chunk size")?;
    let compression_type = ci
        .field(syms::BC_COMPR_TYPE)
        .and_then(RawValue::as_int)
        .unwrap_or(0);
    let drm_scheme = ci
        .field(syms::BC_DRM_SCHEME)
        .and_then(RawValue::as_int)
        .unwrap_or(0);
    let format_caps_region = match (
        ci.field(syms::BC_FCAPABILITIES_OFFSET)
            .and_then(RawValue::as_int),
        ci.field(syms::BC_FCAPABILITIES_LENGTH)
            .and_then(RawValue::as_int),
    ) {
        (Some(off), Some(len)) if len > 0 => {
            let (off, len) = usize::try_from(off)
                .ok()
                .zip(usize::try_from(len).ok())
                .ok_or_else(|| ReadError::Container("format capabilities out of bounds".into()))?;
            region(data, off, len, "format capabilities")?;
            Some((off, len))
        }
        _ => None,
    };

    if index_len % 24 != 0 {
        return Err(ReadError::Container(format!(
            "index table length {index_len} not a multiple of 24"
        )));
    }
    let index = region(data, index_off, index_len, "index table")?;
    let mut entries = Vec::with_capacity(index_len / 24);
    for rec in index.chunks_exact(24) {
        entries.push(IndexEntry {
            id_sid: u32::from_le_bytes(rec[0..4].try_into().unwrap()),
            type_sid: u32::from_le_bytes(rec[4..8].try_into().unwrap()),
            offset: u64::from_le_bytes(rec[8..16].try_into().unwrap()),
            length: u64::from_le_bytes(rec[16..24].try_into().unwrap()),
        });
    }

    let doc = parse_top_level(region(data, doc_off, doc_len, "doc symbols")?)?;
    let RawValue::Annotated(annots, inner) = &doc else {
        return Err(ReadError::Container("doc symbols not annotated".into()));
    };
    if annots.as_slice() != [syms::ION_SYMBOL_TABLE] {
        return Err(ReadError::Container(format!(
            "doc symbols annotation {annots:?} != [$3]"
        )));
    }
    let struct_max_id = inner
        .field(syms::MAX_ID)
        .and_then(RawValue::as_int)
        .ok_or_else(|| ReadError::Container("doc symbols missing max_id".into()))?;
    let struct_max_id = sid_from_int(struct_max_id, "doc symbols max_id")?;
    let import_max_id = inner
        .field(syms::IMPORTS)
        .and_then(RawValue::as_list)
        .and_then(|l| l.first())
        .and_then(|s| s.field(syms::MAX_ID))
        .and_then(RawValue::as_int)
        .ok_or_else(|| ReadError::Container("doc symbols missing import max_id".into()))?;
    let import_max_id = sid_from_int(import_max_id, "doc symbols import max_id")?;
    let locals: Vec<String> = inner
        .field(syms::SYMBOLS)
        .and_then(RawValue::as_list)
        .map(|l| {
            l.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();

    // ci_off + ci_len can't overflow: region() validated it above.
    let trailer_start = ci_off + ci_len;
    let trailer = usize::try_from(header_len)
        .ok()
        .filter(|&hl| hl >= trailer_start)
        .and_then(|hl| data.get(trailer_start..hl))
        .ok_or_else(|| ReadError::Container("header length out of bounds".into()))?
        .to_vec();

    Ok(Parsed {
        version,
        header_len,
        container_id,
        chunk_size,
        compression_type,
        drm_scheme,
        entries,
        import_max_id,
        struct_max_id,
        locals,
        trailer,
        format_caps_region,
    })
}

/// The full ENTY record bytes for an index entry, bounds-checked.
fn entity_record<'a>(
    data: &'a [u8],
    parsed: &Parsed,
    e: &IndexEntry,
) -> Result<&'a [u8], ReadError> {
    let start = usize::try_from(e.offset)
        .ok()
        .and_then(|off| (parsed.header_len as usize).checked_add(off));
    let len = usize::try_from(e.length).ok();
    match (start, len) {
        (Some(start), Some(len)) => region(data, start, len, "entity"),
        _ => Err(ReadError::Container("entity out of bounds".into())),
    }
}

/// Extract an entity's payload bytes (past the ENTY record header).
pub fn entity_payload<'a>(
    data: &'a [u8],
    parsed: &Parsed,
    e: &IndexEntry,
) -> Result<&'a [u8], ReadError> {
    let rec = entity_record(data, parsed, e)?;
    if rec.len() < 10 || &rec[0..4] != b"ENTY" {
        return Err(ReadError::Container("bad ENTY signature".into()));
    }
    let hlen = u32::from_le_bytes(rec[6..10].try_into().unwrap()) as usize;
    rec.get(hlen..)
        .filter(|_| hlen >= 10)
        .ok_or_else(|| ReadError::Container("ENTY header length out of bounds".into()))
}

/// Assert the container conventions of docs/container.md on raw bytes:
/// symbol table layout, storage order, ENTY records, the `$419` map,
/// the payload SHA-1 and the trailer. `expected_app` / `expected_pkg`
/// pin the kfxgen trailer strings byte for byte.
pub fn assert_conventions(data: &[u8], expected_app: &str, expected_pkg: &str) {
    use sha1::Digest;

    let parsed = parse(data).expect("container parses");

    // import max_id + locals == the table's own max_id
    assert_eq!(
        parsed.import_max_id + parsed.locals.len() as u32,
        parsed.struct_max_id,
        "doc symbols max_id"
    );

    // locals are the entity names, in storage order
    let named: Vec<String> = parsed
        .entries
        .iter()
        .filter(|e| e.id_sid != syms::NULL_SYM)
        .map(|e| parsed.sym_or_id(e.id_sid))
        .collect();
    assert_eq!(parsed.locals, named, "locals vs entity names");

    // ascending fragment-type order with raw media last, and exactly
    // one $419
    assert!(
        parsed
            .entries
            .is_sorted_by_key(|e| (e.type_sid == syms::BC_RAW_MEDIA, e.type_sid)),
        "entities in ascending fragment-type order, raw media last"
    );
    let mut maps = parsed
        .entries
        .iter()
        .filter(|e| e.type_sid == syms::CONTAINER_ENTITY_MAP);
    let map = maps.next().expect("container has a $419");
    assert!(maps.next().is_none(), "one $419");

    for e in &parsed.entries {
        let rec = entity_record(data, &parsed, e).expect("entity in bounds");
        assert!(
            rec.len() >= 6 && &rec[0..4] == b"ENTY" && rec[4..6] == [1, 0],
            "ENTY record header of {}",
            parsed.sym_or_id(e.id_sid)
        );
    }

    // $419: annotated with its type; lists the named entities in storage
    // order under the container's id
    let payload = entity_payload(data, &parsed, map).expect("$419 payload");
    let RawValue::Annotated(annots, map) = parse_top_level(payload).expect("$419 is Ion") else {
        panic!("$419 payload is not annotated");
    };
    assert_eq!(annots, [syms::CONTAINER_ENTITY_MAP.get()]);
    let container = &map
        .field(syms::CONTAINER_LIST)
        .and_then(RawValue::as_list)
        .expect("$419 container_list")[0];
    let contains: Vec<String> = container
        .field(syms::CONTAINS)
        .and_then(RawValue::as_list)
        .expect("$419 contains")
        .iter()
        .map(|s| parsed.sym_or_id(s.as_sym().expect("symbol")))
        .collect();
    assert_eq!(contains, named, "$419 contains vs entity names");
    assert_eq!(
        container.field(syms::ID).and_then(RawValue::as_str),
        Some(parsed.container_id.as_str()),
        "$419 container id vs $409"
    );

    // the trailer, byte for byte, carrying the SHA-1 of everything after
    // the header
    let sha: String = sha1::Sha1::digest(&data[parsed.header_len as usize..])
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let expected = format!(
        "[{{key:\"kfxgen_package_version\",value:\"{}\"}},\
         {{key:\"kfxgen_application_version\",value:\"{}\"}},\
         {{key:\"kfxgen_payload_sha1\",value:\"{}\"}},\
         {{key:\"kfxgen_acr\",value:\"{}\"}}]",
        expected_pkg, expected_app, sha, parsed.container_id
    );
    assert_eq!(
        String::from_utf8_lossy(&parsed.trailer),
        expected,
        "kfxgen trailer"
    );
}
