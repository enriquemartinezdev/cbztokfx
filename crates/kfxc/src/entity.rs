//! Entity model: named/singleton fragments with Ion or lazy raw payloads.

use std::io::{self, Write};

use ion::{Sid, Value};

/// A lazy raw-media source. `write_to` is invoked exactly once, in
/// container storage order, and must return the number of bytes written.
pub trait RawSource {
    fn write_to(&mut self, w: &mut dyn Write) -> io::Result<u64>;
}

/// Any `FnMut(&mut dyn Write) -> io::Result<u64>` closure is a payload.
impl<F> RawSource for F
where
    F: FnMut(&mut dyn Write) -> io::Result<u64>,
{
    fn write_to(&mut self, w: &mut dyn Write) -> io::Result<u64> {
        self(w)
    }
}

/// Entity payload: an Ion fragment value, or raw bytes ($417 bcRawMedia).
pub enum Payload {
    Ion(Value),
    Raw(Box<dyn RawSource>),
}

/// One container entity. `id: None` marks a singleton fragment (stored
/// under the `$348` "null" id in the index table); a `Some` id is a
/// document-local symbol the writer declares in the doc symbol table.
/// The fragment type is a shared symbol, carried by number.
///
/// The writer stores entities in ascending fragment-type id, raw media
/// last; entities of one type keep the order in which they were supplied.
pub struct Entity {
    pub id: Option<String>,
    pub fragment_type: Sid,
    pub payload: Payload,
}

impl Entity {
    pub fn ion(id: Option<&str>, fragment_type: Sid, value: Value) -> Entity {
        Entity {
            id: id.map(str::to_string),
            fragment_type,
            payload: Payload::Ion(value),
        }
    }
}

/// Mandatory-dependency edges for `$419` (`entity id -> dependency ids`).
/// The writer keeps the order given, for the entries and for each
/// entry's targets.
#[derive(Default)]
pub struct Dependencies(pub Vec<(String, Vec<String>)>);
