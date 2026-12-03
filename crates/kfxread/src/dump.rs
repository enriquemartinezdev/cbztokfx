//! A readable text rendering of a container, for golden files.

use std::fmt::Write as _;

use ion::syms;
use sha1::Digest;

use crate::container::{entity_payload, parse, Parsed};
use crate::value::{parse_top_level, RawValue};

/// Readable rendering of a converted container, in a form whose diff a
/// reviewer can read. Header fields,
/// then the doc symbol table, then every entity in on-disk order with its
/// Ion payload decoded (local symbols by name, shared ones as `$nnn`), raw media as length
/// plus hash, then the kfxgen trailer. Deterministic for a deterministic
/// container.
pub fn dump_container(data: &[u8]) -> String {
    let parsed = parse(data).expect("container must parse");
    let mut out = String::new();
    writeln!(out, "container_id = {}", parsed.container_id).unwrap();
    writeln!(out, "version = {}", parsed.version).unwrap();
    writeln!(out, "header_len = {}", parsed.header_len).unwrap();
    writeln!(out, "chunk_size = {}", parsed.chunk_size).unwrap();
    writeln!(out, "compression_type = {}", parsed.compression_type).unwrap();
    writeln!(out, "drm_scheme = {}", parsed.drm_scheme).unwrap();
    writeln!(
        out,
        "format_capabilities = {}",
        match parsed.format_caps_region {
            Some((off, len)) => {
                let v = parse_top_level(&data[off..off + len]).unwrap();
                render_inline(&v, &parsed)
            }
            None => "none".into(),
        }
    )
    .unwrap();
    writeln!(
        out,
        "symbols: import_max_id = {}, max_id = {}, locals = {}",
        parsed.import_max_id,
        parsed.struct_max_id,
        parsed.locals.len()
    )
    .unwrap();
    for l in &parsed.locals {
        writeln!(out, "  {l}").unwrap();
    }
    writeln!(out, "entities: {}", parsed.entries.len()).unwrap();
    for (i, e) in parsed.entries.iter().enumerate() {
        let payload = entity_payload(data, &parsed, e).expect("entity payload");
        writeln!(
            out,
            "[{i}] {} {} ({} bytes)",
            parsed.sym_or_id(e.type_sid),
            parsed.sym_or_id(e.id_sid),
            payload.len()
        )
        .unwrap();
        // $417 is raw media; everything else is an Ion value.
        if e.type_sid == syms::BC_RAW_MEDIA {
            let digest: String = sha1::Sha1::digest(payload)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            writeln!(out, "  raw {} sha1={digest}", media_kind(payload)).unwrap();
        } else {
            match parse_top_level(payload) {
                Ok(v) => render(&v, &parsed, 1, &mut out),
                Err(err) => writeln!(out, "  <unparseable ion: {err}>").unwrap(),
            }
        }
    }
    writeln!(
        out,
        "trailer = {}",
        String::from_utf8_lossy(&parsed.trailer)
    )
    .unwrap();
    out
}

/// Media container kind by magic bytes, for the dump only.
fn media_kind(b: &[u8]) -> &'static str {
    if b.starts_with(&[0xFF, 0xD8]) {
        "jpeg"
    } else if b.starts_with(b"\x89PNG") {
        "png"
    } else if b.len() >= 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        "webp"
    } else if b.starts_with(b"GIF8") {
        "gif"
    } else {
        "unknown"
    }
}

fn is_scalar(v: &RawValue) -> bool {
    use RawValue::*;
    matches!(v, Int(_) | Str(_) | Sym(_))
}

/// One-line rendering, used for scalars and for lists of scalars.
fn render_inline(v: &RawValue, parsed: &Parsed) -> String {
    use RawValue::*;
    match v {
        Int(n) => n.to_string(),
        Str(s) => format!("{s:?}"),
        Sym(sid) => parsed.sym_or_id(*sid),
        List(items) => {
            let parts: Vec<String> = items.iter().map(|x| render_inline(x, parsed)).collect();
            format!("[{}]", parts.join(", "))
        }
        Struct(fields) => {
            let parts: Vec<String> = fields
                .iter()
                .map(|(f, x)| format!("{}: {}", parsed.sym_or_id(*f), render_inline(x, parsed)))
                .collect();
            format!("{{{}}}", parts.join(", "))
        }
        Annotated(annots, inner) => {
            let a: Vec<String> = annots.iter().map(|s| parsed.sym_or_id(*s)).collect();
            format!("{}::{}", a.join("::"), render_inline(inner, parsed))
        }
    }
}

/// Multi-line rendering: one struct field or non-scalar list item per
/// line, indented by nesting depth, so diffs are line-oriented. Lists
/// made only of scalars stay on one line.
fn render(v: &RawValue, parsed: &Parsed, depth: usize, out: &mut String) {
    use RawValue::*;
    let pad = "  ".repeat(depth);
    match v {
        List(items) if !items.is_empty() && !items.iter().all(is_scalar) => {
            writeln!(out, "{pad}[").unwrap();
            for item in items {
                render(item, parsed, depth + 1, out);
            }
            writeln!(out, "{pad}]").unwrap();
        }
        Struct(fields) if !fields.is_empty() => {
            writeln!(out, "{pad}{{").unwrap();
            for (f, x) in fields {
                let name = parsed.sym_or_id(*f);
                if is_scalar(x) || matches!(x, List(items) if items.iter().all(is_scalar)) {
                    writeln!(out, "{pad}  {name}: {}", render_inline(x, parsed)).unwrap();
                } else {
                    writeln!(out, "{pad}  {name}:").unwrap();
                    render(x, parsed, depth + 2, out);
                }
            }
            writeln!(out, "{pad}}}").unwrap();
        }
        Annotated(annots, inner) if !is_scalar(inner) => {
            let a: Vec<String> = annots.iter().map(|s| parsed.sym_or_id(*s)).collect();
            writeln!(out, "{pad}{}::", a.join("::")).unwrap();
            render(inner, parsed, depth + 1, out);
        }
        other => writeln!(out, "{pad}{}", render_inline(other, parsed)).unwrap(),
    }
}
