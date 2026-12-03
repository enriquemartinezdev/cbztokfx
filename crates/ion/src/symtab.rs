//! Symbol table: the YJ_symbols import plus per-book locals.
//!
//! No name catalog is in the tree. Shared symbols are [`crate::Sid`]s,
//! written by number; the table only knows the size of the import and
//! the text of the document's local symbols.

use std::collections::HashMap;

use crate::syms;
use crate::value::Value;
use crate::write::encode_top_level;
use crate::IonError;

/// The on-disk import max_id: 9 system symbols + the 825 names of
/// YJ_symbols version 10. It is the only import max_id the converter
/// writes.
pub const YJ_SYMBOLS_MAX_ID: u32 = 834;

/// A KFX document symbol table: YJ_symbols import + local symbols.
///
/// On-disk convention: the import `max_id` INCLUDES the 9 system symbols;
/// locals start at `YJ_SYMBOLS_MAX_ID + 1`.
pub struct SymTable {
    locals: Vec<String>,
    local_ids: HashMap<String, u32>,
}

impl SymTable {
    /// A table importing YJ_symbols v10 and declaring `locals`, in order.
    ///
    /// Empty and duplicate locals are rejected: neither could be
    /// referenced unambiguously. Local text is not compared against
    /// shared-symbol names — none are known here — and it does not need
    /// to be: shared symbols are written as [`crate::Sid`] numbers and
    /// never looked up by text, so a local can only resolve to its own
    /// SID.
    pub fn new(locals: Vec<String>) -> Result<SymTable, IonError> {
        let mut local_ids = HashMap::with_capacity(locals.len());
        for (i, name) in locals.iter().enumerate() {
            if name.is_empty() {
                return Err(IonError::Invalid("empty local symbol name".into()));
            }
            if local_ids
                .insert(name.clone(), YJ_SYMBOLS_MAX_ID + 1 + i as u32)
                .is_some()
            {
                return Err(IonError::Invalid(format!(
                    "duplicate local symbol {name:?}"
                )));
            }
        }
        Ok(SymTable { locals, local_ids })
    }

    /// Struct-level max_id: import + locals.
    fn total_max_id(&self) -> u32 {
        YJ_SYMBOLS_MAX_ID + self.locals.len() as u32
    }

    /// The SID of a declared local symbol.
    pub fn local_sid(&self, text: &str) -> Option<u32> {
        self.local_ids.get(text).copied()
    }

    /// The document symbol table as an Ion value (field order: max_id,
    /// imports, symbols — the on-disk order).
    fn doc_symbols_value(&self) -> Value {
        Value::Annotated(
            vec![syms::ION_SYMBOL_TABLE],
            Box::new(Value::Struct(vec![
                (syms::MAX_ID, Value::Int(self.total_max_id() as i64)),
                (
                    syms::IMPORTS,
                    Value::List(vec![Value::Struct(vec![
                        (syms::NAME, Value::str("YJ_symbols")),
                        (syms::VERSION, Value::Int(10)),
                        (syms::MAX_ID, Value::Int(YJ_SYMBOLS_MAX_ID as i64)),
                    ])]),
                ),
                (
                    syms::SYMBOLS,
                    Value::List(self.locals.iter().map(Value::str).collect()),
                ),
            ])),
        )
    }

    /// Encoded document symbol table (BVM + annotated struct).
    pub fn doc_symbols_bytes(&self) -> Result<Vec<u8>, IonError> {
        encode_top_level(&self.doc_symbols_value(), self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn err_of(locals: &[&str]) -> IonError {
        SymTable::new(locals.iter().map(|s| s.to_string()).collect())
            .err()
            .expect("locals must be rejected")
    }

    #[test]
    fn duplicate_local_is_error() {
        assert!(matches!(err_of(&["c0", "c0"]), IonError::Invalid(_)));
    }

    #[test]
    fn empty_local_is_error() {
        assert!(matches!(err_of(&[""]), IonError::Invalid(_)));
    }

    #[test]
    fn generated_style_locals_construct() {
        let st = SymTable::new(vec!["c0".into(), "e1H".into(), "resource/rsrc1".into()]).unwrap();
        assert_eq!(st.local_sid("c0"), Some(YJ_SYMBOLS_MAX_ID + 1));
        assert_eq!(st.local_sid("resource/rsrc1"), Some(YJ_SYMBOLS_MAX_ID + 3));
        assert_eq!(st.local_sid("c1"), None);
    }
}
