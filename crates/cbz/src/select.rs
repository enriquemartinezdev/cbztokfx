//! Page selection: normalization, filtering, natural ordering, and
//! duplicate handling.

use crate::natsort::cmp_natural_ci;

use crate::EntryMeta;

/// Normalize to forward slashes and strip leading `./`.
pub fn normalize_path(name: &str) -> String {
    let mut s = name.replace('\\', "/");
    while let Some(rest) = s.strip_prefix("./") {
        s = rest.to_string();
    }
    s
}

const IMAGE_EXTS: [&str; 5] = ["jpg", "jpeg", "png", "gif", "webp"];

/// Directories, dotfiles, AppleDouble, `__MACOSX/` at any depth, and
/// non-images are filtered (silently, per the edge-case policy).
pub fn is_page_candidate(meta: &EntryMeta, norm: &str) -> bool {
    if meta.is_dir || norm.is_empty() || norm.ends_with('/') {
        return false;
    }
    for comp in norm.split('/') {
        if comp.starts_with('.') || comp == "__MACOSX" {
            return false;
        }
    }
    let ext = norm
        .rsplit('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    norm.contains('.') && IMAGE_EXTS.contains(&ext.as_str())
}

/// A selected page: archive entry + its normalized path.
#[derive(Clone, Debug)]
pub struct Page {
    pub meta: EntryMeta,
    pub path: String,
}

/// Filter, dedupe (keep first in central-directory order, with a
/// warning), and natural-sort (case-insensitive) the archive entries.
pub fn select_pages(entries: &[EntryMeta]) -> (Vec<Page>, Vec<String>) {
    let mut warnings = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut pages: Vec<Page> = Vec::new();
    for meta in entries {
        let norm = normalize_path(&meta.name);
        if !is_page_candidate(meta, &norm) {
            continue;
        }
        if !seen.insert(norm.clone()) {
            warnings.push(format!(
                "duplicate entry name {:?}: keeping the first occurrence",
                norm
            ));
            continue;
        }
        pages.push(Page {
            meta: meta.clone(),
            path: norm,
        });
    }
    pages.sort_by(|a, b| cmp_natural_ci(&a.path, &b.path));
    (pages, warnings)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(name: &str) -> EntryMeta {
        EntryMeta {
            index: 0,
            name: name.into(),
            size: 1,
            crc32: 0,
            compressed_size: 1,
            method: 0,
            local_offset: 0,
            encrypted: false,
            is_dir: name.ends_with('/'),
        }
    }

    fn select(names: &[&str]) -> (Vec<String>, Vec<String>) {
        let entries: Vec<EntryMeta> = names
            .iter()
            .enumerate()
            .map(|(i, n)| EntryMeta {
                index: i,
                ..meta(n)
            })
            .collect();
        let (pages, warnings) = select_pages(&entries);
        (pages.into_iter().map(|p| p.path).collect(), warnings)
    }

    #[test]
    fn filters_junk() {
        let (pages, warnings) = select(&[
            "vol1/",
            "vol1/p001.jpg",
            "vol1/.hidden.jpg",
            "vol1/._p001.jpg",
            "__MACOSX/vol1/p001.jpg",
            "a/__MACOSX/p9.jpg",
            "ComicInfo.xml",
            "vol1/readme.txt",
            "vol1/p002.png",
        ]);
        assert_eq!(pages, vec!["vol1/p001.jpg", "vol1/p002.png"]);
        assert!(warnings.is_empty());
    }

    #[test]
    fn windows_paths_normalized() {
        let (pages, _) = select(&["vol1\\p002.jpg", ".\\vol1\\p001.jpg"]);
        assert_eq!(pages, vec!["vol1/p001.jpg", "vol1/p002.jpg"]);
    }

    #[test]
    fn natural_case_insensitive_order() {
        let (pages, _) = select(&["Page10.jpg", "page2.jpg", "PAGE1.jpg"]);
        assert_eq!(pages, vec!["PAGE1.jpg", "page2.jpg", "Page10.jpg"]);
    }

    #[test]
    fn digit_runs_overflow_safe() {
        let big1 = format!("p{}.jpg", "9".repeat(30));
        let big2 = format!("p1{}.jpg", "0".repeat(30));
        let (pages, _) = select(&[&big2, &big1]);
        assert_eq!(pages, vec![big1, big2]);
    }

    #[test]
    fn duplicates_keep_first_with_warning() {
        let entries = vec![
            EntryMeta {
                index: 0,
                name: "p1.jpg".into(),
                size: 10,
                crc32: 111,
                compressed_size: 10,
                method: 0,
                local_offset: 0,
                encrypted: false,
                is_dir: false,
            },
            EntryMeta {
                index: 1,
                name: "p1.jpg".into(),
                size: 20,
                crc32: 222,
                compressed_size: 20,
                method: 0,
                local_offset: 0,
                encrypted: false,
                is_dir: false,
            },
        ];
        let (pages, warnings) = select_pages(&entries);
        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0].meta.index, 0);
        assert_eq!(pages[0].meta.crc32, 111);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("duplicate"));
    }
}
