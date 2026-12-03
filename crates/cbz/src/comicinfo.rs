//! ComicInfo.xml extraction via roxmltree (real files carry BOMs,
//! entities, CDATA, comments, self-closed tags, and ComicRack namespace
//! headers — never hand-roll this).

use crate::{CbzError, EntryMeta};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComicInfo {
    pub title: Option<String>,
    pub series: Option<String>,
    pub writer: Option<String>,
    pub publisher: Option<String>,
    pub language_iso: Option<String>,
    pub year: Option<i32>,
    pub month: Option<u32>,
    pub day: Option<u32>,
    /// Raw `Manga` element value (e.g. `YesAndRightToLeft`).
    pub manga: Option<String>,
}

impl ComicInfo {
    /// Issue date as YYYY-MM-DD (month/day default to 01); None without
    /// a year.
    pub fn issue_date(&self) -> Option<String> {
        let year = self.year?;
        Some(format!(
            "{:04}-{:02}-{:02}",
            year,
            self.month.unwrap_or(1).clamp(1, 12),
            self.day.unwrap_or(1).clamp(1, 31)
        ))
    }
}

/// Locate a ComicInfo.xml entry: root-level preferred, else the
/// shallowest match in central-directory order.
pub fn find_comicinfo(entries: &[EntryMeta]) -> Option<usize> {
    let mut best: Option<(usize, usize)> = None; // (depth, index)
    for e in entries {
        if e.is_dir {
            continue;
        }
        let norm = crate::select::normalize_path(&e.name);
        let base = norm.rsplit('/').next().unwrap_or_default();
        if base.eq_ignore_ascii_case("comicinfo.xml") {
            let depth = norm.matches('/').count();
            if best.is_none_or(|(d, _)| depth < d) {
                best = Some((depth, e.index));
            }
        }
    }
    best.map(|(_, i)| i)
}

/// Parse ComicInfo.xml bytes (strips a UTF-8 BOM first).
pub fn parse(bytes: &[u8]) -> Result<ComicInfo, CbzError> {
    let text = std::str::from_utf8(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes))
        .map_err(|e| CbzError::ComicInfo(format!("not UTF-8: {e}")))?;
    let doc = roxmltree::Document::parse(text)
        .map_err(|e| CbzError::ComicInfo(format!("XML parse error: {e}")))?;
    let root = doc.root_element();
    if root.tag_name().name() != "ComicInfo" {
        return Err(CbzError::ComicInfo(format!(
            "unexpected root element <{}>",
            root.tag_name().name()
        )));
    }
    let mut info = ComicInfo::default();
    for child in root.children().filter(|n| n.is_element()) {
        let text = || {
            let t = child.text().unwrap_or_default().trim().to_string();
            if t.is_empty() {
                None
            } else {
                Some(t)
            }
        };
        match child.tag_name().name() {
            "Title" => info.title = text(),
            "Series" => info.series = text(),
            "Writer" => info.writer = text(),
            "Publisher" => info.publisher = text(),
            "LanguageISO" => info.language_iso = text(),
            "Year" => info.year = text().and_then(|t| t.parse().ok()),
            "Month" => info.month = text().and_then(|t| t.parse().ok()),
            "Day" => info.day = text().and_then(|t| t.parse().ok()),
            "Manga" => info.manga = text(),
            _ => {}
        }
    }
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_file() {
        let xml = br#"<?xml version="1.0"?>
<ComicInfo>
  <Title>Vol 1</Title>
  <Writer>Someone</Writer>
  <Year>2024</Year><Month>4</Month><Day>16</Day>
  <Manga>YesAndRightToLeft</Manga>
</ComicInfo>"#;
        let info = parse(xml).unwrap();
        assert_eq!(info.title.as_deref(), Some("Vol 1"));
        assert_eq!(info.writer.as_deref(), Some("Someone"));
        assert_eq!(info.issue_date().as_deref(), Some("2024-04-16"));
        assert_eq!(info.manga.as_deref(), Some("YesAndRightToLeft"));
    }

    #[test]
    fn bom_entities_selfclosed_and_namespace() {
        // UTF-8 BOM + ComicRack xsi namespace header + &amp; in Title +
        // self-closed empty tag + comment + CDATA
        let mut xml = b"\xEF\xBB\xBF".to_vec();
        xml.extend_from_slice(
            br#"<?xml version="1.0" encoding="utf-8"?>
<ComicInfo xmlns:xsd="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
  <!-- exported by ComicRack -->
  <Title>Cats &amp; Dogs</Title>
  <Series><![CDATA[A & B]]></Series>
  <Writer/>
  <Publisher>Pub</Publisher>
  <LanguageISO>ja</LanguageISO>
  <Year>2020</Year>
</ComicInfo>"#,
        );
        let info = parse(&xml).unwrap();
        assert_eq!(info.title.as_deref(), Some("Cats & Dogs"));
        assert_eq!(info.series.as_deref(), Some("A & B"));
        assert_eq!(info.writer, None); // self-closed empty
        assert_eq!(info.publisher.as_deref(), Some("Pub"));
        assert_eq!(info.language_iso.as_deref(), Some("ja"));
        assert_eq!(info.issue_date().as_deref(), Some("2020-01-01"));
    }

    #[test]
    fn find_prefers_root() {
        let entries = vec![
            EntryMeta {
                index: 0,
                name: "deep/ComicInfo.xml".into(),
                size: 1,
                crc32: 0,
                compressed_size: 1,
                method: 0,
                local_offset: 0,
                encrypted: false,
                is_dir: false,
            },
            EntryMeta {
                index: 1,
                name: "comicinfo.XML".into(),
                size: 1,
                crc32: 0,
                compressed_size: 1,
                method: 0,
                local_offset: 0,
                encrypted: false,
                is_dir: false,
            },
        ];
        assert_eq!(find_comicinfo(&entries), Some(1));
    }
}
