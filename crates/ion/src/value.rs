//! Ion value model with shared symbol positions typed as [`Sid`].

use std::fmt;

use crate::symtab::YJ_SYMBOLS_MAX_ID;

/// A shared symbol: Ion system (1-9) or YJ_symbols import (10-834).
///
/// Shared symbols are addressed by number only; the constants in
/// [`crate::syms`] are the intended way to obtain one. Distinct from a
/// string value: passing a string where a symbol belongs is a type error.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Sid(u32);

impl Sid {
    /// Panics (at compile time, in a const) outside
    /// `1..=YJ_SYMBOLS_MAX_ID`.
    pub const fn new(sid: u32) -> Sid {
        assert!(
            sid >= 1 && sid <= YJ_SYMBOLS_MAX_ID,
            "SID outside the system + YJ_symbols range"
        );
        Sid(sid)
    }

    pub const fn get(self) -> u32 {
        self.0
    }
}

/// On-disk SIDs stay `u32` (they may be local or undefined); these let
/// one be compared with a shared-symbol constant directly.
impl PartialEq<Sid> for u32 {
    fn eq(&self, other: &Sid) -> bool {
        *self == other.get()
    }
}

impl PartialEq<u32> for Sid {
    fn eq(&self, other: &u32) -> bool {
        self.get() == *other
    }
}

impl fmt::Debug for Sid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "${}", self.0)
    }
}

impl fmt::Display for Sid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "${}", self.0)
    }
}

/// The Ion subset this converter writes. Structs preserve field order.
///
/// Field names and annotations are always shared symbols. A symbol
/// *value* is either shared ([`Value::Sym`]) or document-local
/// ([`Value::LocalSym`], resolved through the symbol table's locals at
/// encode time).
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Int(i64),
    Str(String),
    Sym(Sid),
    LocalSym(String),
    List(Vec<Value>),
    Struct(Vec<(Sid, Value)>),
    Annotated(Vec<Sid>, Box<Value>),
}

impl Value {
    pub fn str(s: impl Into<String>) -> Value {
        Value::Str(s.into())
    }

    /// A document-local symbol value (an entity id).
    pub fn local_sym(text: impl Into<String>) -> Value {
        Value::LocalSym(text.into())
    }
}
