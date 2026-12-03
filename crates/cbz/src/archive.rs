//! Random-access ZIP reading, hand-rolled: the central directory is the
//! authority for sizes/CRCs/offsets, duplicate entry names are preserved
//! in central-directory order, ZIP64 is fully supported (EOCD locator,
//! ZIP64 EOCD record, and the `0x0001` extra field with present-only
//! fields in uncompressed/compressed/offset order), CRC-32 is verified
//! on every entry read, and decompression is bounded.
//!
//! (The popular `zip` crate keys entries by name and silently drops
//! duplicates, hence this reader.)

use std::io::{Read, Seek, SeekFrom};

use crate::{CbzError, ENTRY_SIZE_CAP};

/// Central-directory metadata for one entry, in central-directory order.
#[derive(Clone, Debug)]
pub struct EntryMeta {
    pub index: usize,
    pub name: String,
    pub size: u64,
    pub compressed_size: u64,
    pub crc32: u32,
    pub method: u16,
    pub local_offset: u64,
    pub is_dir: bool,
    pub encrypted: bool,
}

pub struct Archive<R: Read + Seek> {
    reader: R,
    entries: Vec<EntryMeta>,
}

fn bad(msg: impl Into<String>) -> CbzError {
    CbzError::BadArchive(msg.into())
}

fn rd_u16(b: &[u8], off: usize) -> u64 {
    u16::from_le_bytes([b[off], b[off + 1]]) as u64
}

fn rd_u32(b: &[u8], off: usize) -> u64 {
    u32::from_le_bytes(b[off..off + 4].try_into().unwrap()) as u64
}

fn rd_u64(b: &[u8], off: usize) -> u64 {
    u64::from_le_bytes(b[off..off + 8].try_into().unwrap())
}

impl<R: Read + Seek> Archive<R> {
    pub fn open(mut reader: R) -> Result<Self, CbzError> {
        let entries = read_central_directory(&mut reader)?;
        Ok(Archive { reader, entries })
    }

    /// All entries in central-directory order (duplicates preserved).
    pub fn entries(&mut self) -> Result<Vec<EntryMeta>, CbzError> {
        Ok(self.entries.clone())
    }

    /// Read one entry fully: locate the payload via the local header
    /// (sizes come from the central directory — the local ones may be
    /// zeroed with a data descriptor), bound decompression, and verify
    /// the CRC-32 against the central directory value.
    pub fn read_entry(&mut self, index: usize, cap: u64) -> Result<Vec<u8>, CbzError> {
        let meta = self
            .entries
            .get(index)
            .ok_or_else(|| bad(format!("entry index {index} out of range")))?
            .clone();
        let name = meta.name.clone();
        let entry_err = |msg: String| CbzError::Entry {
            name: name.clone(),
            msg,
        };
        if meta.encrypted {
            return Err(entry_err("encrypted entries are not supported".into()));
        }
        if meta.size > cap {
            return Err(CbzError::TooLarge {
                name,
                size: meta.size,
                cap,
            });
        }

        // local header: only to locate the payload
        self.reader
            .seek(SeekFrom::Start(meta.local_offset))
            .map_err(|e| entry_err(format!("seek failed: {e}")))?;
        let mut lh = [0u8; 30];
        self.reader
            .read_exact(&mut lh)
            .map_err(|e| entry_err(format!("local header read failed: {e}")))?;
        if &lh[0..4] != b"PK\x03\x04" {
            return Err(entry_err("bad local header signature".into()));
        }
        let name_len = rd_u16(&lh, 26);
        let extra_len = rd_u16(&lh, 28);
        self.reader
            .seek(SeekFrom::Current((name_len + extra_len) as i64))
            .map_err(|e| entry_err(format!("seek failed: {e}")))?;

        let compressed = (&mut self.reader).take(meta.compressed_size);
        let mut buf = Vec::with_capacity(meta.size.min(ENTRY_SIZE_CAP) as usize);
        match meta.method {
            0 => {
                // stored
                let mut r = compressed.take(meta.size.saturating_add(1));
                r.read_to_end(&mut buf)
                    .map_err(|e| entry_err(format!("read failed: {e}")))?;
            }
            8 => {
                // deflate, bounded: stop inflating past the declared size
                let mut r =
                    flate2::read::DeflateDecoder::new(compressed).take(meta.size.saturating_add(1));
                r.read_to_end(&mut buf)
                    .map_err(|e| entry_err(format!("inflate failed: {e}")))?;
            }
            m => {
                return Err(entry_err(format!("unsupported compression method {m}")));
            }
        }
        if buf.len() as u64 > meta.size {
            return Err(entry_err(format!(
                "decompressed data exceeds declared size {}",
                meta.size
            )));
        }
        if (buf.len() as u64) < meta.size {
            return Err(entry_err(format!(
                "truncated: {} of {} bytes",
                buf.len(),
                meta.size
            )));
        }

        let mut hasher = crc32fast::Hasher::new();
        hasher.update(&buf);
        if hasher.finalize() != meta.crc32 {
            return Err(CbzError::CrcMismatch { name });
        }
        Ok(buf)
    }
}

/// Locate the EOCD (scanning back past any archive comment), follow the
/// ZIP64 locator when present, and parse every central-directory record.
fn read_central_directory<R: Read + Seek>(reader: &mut R) -> Result<Vec<EntryMeta>, CbzError> {
    let file_len = reader
        .seek(SeekFrom::End(0))
        .map_err(|e| bad(format!("seek failed: {e}")))?;
    if file_len < 22 {
        return Err(bad("file too small to be a ZIP archive"));
    }
    // EOCD is within the last 22 + 65535 bytes
    let tail_len = file_len.min(22 + 65535);
    let tail_start = file_len - tail_len;
    reader
        .seek(SeekFrom::Start(tail_start))
        .map_err(|e| bad(format!("seek failed: {e}")))?;
    let mut tail = vec![0u8; tail_len as usize];
    reader
        .read_exact(&mut tail)
        .map_err(|e| bad(format!("read failed: {e}")))?;
    // Locate the EOCD by scanning back from EOF. Prefer a record whose
    // comment-length field (offset 20) accounts for exactly the bytes to EOF:
    // that rules out a stray `PK\x05\x06` sitting inside an archive comment.
    // If no such record exists — e.g. non-spec tools that append bytes after
    // the comment — fall back to the last record whose comment merely fits
    // within the file, preserving the previous leniency while still skipping
    // any signature whose declared comment overshoots EOF (a genuine EOCD
    // never overshoots, so this can only drop provably-bogus candidates).
    let range = 0..=tail.len().saturating_sub(22);
    let is_sig = |i: usize| tail[i..i + 4] == *b"PK\x05\x06";
    // End offset implied by treating `i` as an EOCD: record + comment.
    let implied_end = |i: usize| tail_start + i as u64 + 22 + rd_u16(&tail, i + 20);
    let eocd_rel = range
        .clone()
        .rev()
        .find(|&i| is_sig(i) && implied_end(i) == file_len)
        .or_else(|| {
            range
                .rev()
                .find(|&i| is_sig(i) && implied_end(i) <= file_len)
        })
        .ok_or_else(|| bad("no end-of-central-directory record found"))?;
    let eocd = &tail[eocd_rel..];
    let eocd_pos = tail_start + eocd_rel as u64;

    let mut entry_count = rd_u16(eocd, 10);
    let mut cd_size = rd_u32(eocd, 12);
    let mut cd_offset = rd_u32(eocd, 16);

    // ZIP64: locator sits immediately before the EOCD
    if eocd_pos >= 20 {
        let loc_pos = eocd_pos - 20;
        let loc = if loc_pos >= tail_start {
            let i = (loc_pos - tail_start) as usize;
            tail[i..i + 20].to_vec()
        } else {
            let mut b = vec![0u8; 20];
            reader
                .seek(SeekFrom::Start(loc_pos))
                .map_err(|e| bad(format!("seek failed: {e}")))?;
            reader
                .read_exact(&mut b)
                .map_err(|e| bad(format!("read failed: {e}")))?;
            b
        };
        if &loc[0..4] == b"PK\x06\x07" {
            let z64_pos = rd_u64(&loc, 8);
            let mut z64 = [0u8; 56];
            reader
                .seek(SeekFrom::Start(z64_pos))
                .map_err(|e| bad(format!("seek failed: {e}")))?;
            reader
                .read_exact(&mut z64)
                .map_err(|e| bad(format!("ZIP64 EOCD read failed: {e}")))?;
            if &z64[0..4] != b"PK\x06\x06" {
                return Err(bad("ZIP64 EOCD locator points at a non-EOCD64 record"));
            }
            entry_count = rd_u64(&z64, 32);
            cd_size = rd_u64(&z64, 40);
            cd_offset = rd_u64(&z64, 48);
        }
    }
    if entry_count == 0xFFFF || cd_offset == 0xFFFF_FFFF {
        return Err(bad(
            "EOCD carries ZIP64 sentinels but no ZIP64 locator was found",
        ));
    }

    // The central directory must lie within the file. Checking before the
    // allocation below stops a forged `cd_size` (up to u64 via the ZIP64
    // EOCD) from triggering a huge `vec![0u8; cd_size]` that aborts the
    // process instead of failing as a catchable error. Written as a
    // subtraction to avoid overflowing the `cd_offset + cd_size` sum.
    if cd_offset > file_len || cd_size > file_len - cd_offset {
        return Err(bad("central directory extends past end of file"));
    }

    // parse the central directory
    reader
        .seek(SeekFrom::Start(cd_offset))
        .map_err(|e| bad(format!("seek failed: {e}")))?;
    let mut cd = vec![0u8; cd_size as usize];
    reader
        .read_exact(&mut cd)
        .map_err(|e| bad(format!("central directory read failed: {e}")))?;

    // Bound the speculative preallocation by data that actually exists: each
    // central-directory record is at least 46 bytes, so a forged `entry_count`
    // (up to u64 via the ZIP64 EOCD) cannot drive a large allocation from a
    // tiny file.
    let cap_hint = entry_count.min(1 << 20).min(cd.len() as u64 / 46);
    let mut entries = Vec::with_capacity(cap_hint as usize);
    let mut pos = 0usize;
    for index in 0..entry_count as usize {
        if pos + 46 > cd.len() {
            return Err(bad(format!(
                "central directory truncated at record {index} of {entry_count}"
            )));
        }
        let rec = &cd[pos..];
        if &rec[0..4] != b"PK\x01\x02" {
            return Err(bad(format!(
                "bad central directory signature at record {index}"
            )));
        }
        let flags = rd_u16(rec, 8);
        let method = rd_u16(rec, 10) as u16;
        let crc32 = rd_u32(rec, 16) as u32;
        let mut compressed_size = rd_u32(rec, 20);
        let mut size = rd_u32(rec, 24);
        let name_len = rd_u16(rec, 28) as usize;
        let extra_len = rd_u16(rec, 30) as usize;
        let comment_len = rd_u16(rec, 32) as usize;
        let mut local_offset = rd_u32(rec, 42);
        if pos + 46 + name_len + extra_len + comment_len > cd.len() {
            return Err(bad(format!("central directory record {index} overruns")));
        }
        let name = String::from_utf8_lossy(&rec[46..46 + name_len]).into_owned();

        // 0x0001 ZIP64 extra: present only for the fields holding the
        // sentinel, in uncompressed/compressed/offset order
        let extra = &rec[46 + name_len..46 + name_len + extra_len];
        let mut ep = 0usize;
        while ep + 4 <= extra.len() {
            let tag = rd_u16(extra, ep);
            let len = rd_u16(extra, ep + 2) as usize;
            let body_start = ep + 4;
            if body_start + len > extra.len() {
                break;
            }
            if tag == 0x0001 {
                let body = &extra[body_start..body_start + len];
                let mut bp = 0usize;
                if size == 0xFFFF_FFFF && bp + 8 <= body.len() {
                    size = rd_u64(body, bp);
                    bp += 8;
                }
                if compressed_size == 0xFFFF_FFFF && bp + 8 <= body.len() {
                    compressed_size = rd_u64(body, bp);
                    bp += 8;
                }
                if local_offset == 0xFFFF_FFFF && bp + 8 <= body.len() {
                    local_offset = rd_u64(body, bp);
                }
            }
            ep = body_start + len;
        }

        entries.push(EntryMeta {
            index,
            is_dir: name.ends_with('/'),
            encrypted: flags & 0x1 != 0,
            name,
            size,
            compressed_size,
            crc32,
            method,
            local_offset,
        });
        pos += 46 + name_len + extra_len + comment_len;
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// Build a 98-byte ZIP64 tail (ZIP64 EOCD record + locator + EOCD, no
    /// entries) whose ZIP64 EOCD advertises the given directory geometry.
    /// Handy for feeding the reader forged sizes/counts.
    fn zip64_tail(entry_count: u64, cd_size: u64, cd_offset: u64) -> Vec<u8> {
        let mut buf = Vec::new();

        // ZIP64 EOCD record (56 bytes) at offset 0.
        buf.extend_from_slice(b"PK\x06\x06");
        buf.extend_from_slice(&44u64.to_le_bytes()); // record size (unused)
        buf.extend_from_slice(&0u16.to_le_bytes()); // version made by
        buf.extend_from_slice(&0u16.to_le_bytes()); // version needed
        buf.extend_from_slice(&0u32.to_le_bytes()); // this disk
        buf.extend_from_slice(&0u32.to_le_bytes()); // disk with cd start
        buf.extend_from_slice(&entry_count.to_le_bytes()); // entries on this disk
        buf.extend_from_slice(&entry_count.to_le_bytes()); // total entries
        buf.extend_from_slice(&cd_size.to_le_bytes()); // cd_size
        buf.extend_from_slice(&cd_offset.to_le_bytes()); // cd_offset
        assert_eq!(buf.len(), 56);

        // ZIP64 EOCD locator (20 bytes) pointing back at the record above.
        buf.extend_from_slice(b"PK\x06\x07");
        buf.extend_from_slice(&0u32.to_le_bytes()); // disk with zip64 eocd
        buf.extend_from_slice(&0u64.to_le_bytes()); // relative offset = 0
        buf.extend_from_slice(&1u32.to_le_bytes()); // total disks

        // EOCD (22 bytes), no comment.
        buf.extend_from_slice(b"PK\x05\x06");
        buf.extend_from_slice(&0u16.to_le_bytes()); // this disk
        buf.extend_from_slice(&0u16.to_le_bytes()); // disk with cd
        buf.extend_from_slice(&0u16.to_le_bytes()); // entries this disk
        buf.extend_from_slice(&0u16.to_le_bytes()); // total entries
        buf.extend_from_slice(&0u32.to_le_bytes()); // cd size (32-bit; ZIP64 wins)
        buf.extend_from_slice(&0u32.to_le_bytes()); // cd offset
        buf.extend_from_slice(&0u16.to_le_bytes()); // comment length

        assert_eq!(buf.len(), 98);
        buf
    }

    /// A ZIP of STORED entries, including what ZIP libraries will not
    /// produce: duplicate entry names, and true ZIP64 archives (0xFFFFFFFF/0xFFFF
    /// sentinels with `0x0001` extra fields, ZIP64 EOCD record + locator).
    fn stored_zip(entries: &[(&str, &[u8])], zip64: bool) -> Vec<u8> {
        let mut out: Vec<u8> = Vec::new();
        let mut centrals: Vec<u8> = Vec::new();
        let version: u16 = if zip64 { 45 } else { 20 };
        for (name, data) in entries {
            let mut h = crc32fast::Hasher::new();
            h.update(data);
            let crc = h.finalize();
            let offset = out.len() as u64;
            let (lsizes, lextra): ([u8; 8], Vec<u8>) = if zip64 {
                let mut e = vec![0x01, 0x00, 16, 0]; // 0x0001, len 16
                e.extend_from_slice(&(data.len() as u64).to_le_bytes()); // uncompressed
                e.extend_from_slice(&(data.len() as u64).to_le_bytes()); // compressed
                ([0xFF; 8], e)
            } else {
                let mut s = [0u8; 8];
                s[0..4].copy_from_slice(&(data.len() as u32).to_le_bytes());
                s[4..8].copy_from_slice(&(data.len() as u32).to_le_bytes());
                (s, Vec::new())
            };
            // local file header
            out.extend_from_slice(b"PK\x03\x04");
            out.extend_from_slice(&version.to_le_bytes());
            out.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0x21, 0x00]); // flags, method 0, time, date
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(&lsizes); // comp, uncomp
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&(lextra.len() as u16).to_le_bytes());
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(&lextra);
            out.extend_from_slice(data);

            // central directory record
            centrals.extend_from_slice(b"PK\x01\x02");
            centrals.extend_from_slice(&version.to_le_bytes()); // made by
            centrals.extend_from_slice(&version.to_le_bytes()); // needed
            centrals.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0x21, 0x00]);
            centrals.extend_from_slice(&crc.to_le_bytes());
            let cextra: Vec<u8> = if zip64 {
                // 0x0001 extra: uncompressed, compressed, offset — only the
                // fields whose fixed slots hold the sentinel, in that order
                let mut e = vec![0x01, 0x00, 24, 0];
                e.extend_from_slice(&(data.len() as u64).to_le_bytes());
                e.extend_from_slice(&(data.len() as u64).to_le_bytes());
                e.extend_from_slice(&offset.to_le_bytes());
                centrals.extend_from_slice(&[0xFF; 8]); // comp, uncomp sentinels
                e
            } else {
                centrals.extend_from_slice(&(data.len() as u32).to_le_bytes());
                centrals.extend_from_slice(&(data.len() as u32).to_le_bytes());
                Vec::new()
            };
            centrals.extend_from_slice(&(name.len() as u16).to_le_bytes());
            centrals.extend_from_slice(&(cextra.len() as u16).to_le_bytes());
            centrals.extend_from_slice(&[0, 0, 0, 0, 0, 0]); // comment, disk, int attrs
            centrals.extend_from_slice(&[0, 0, 0, 0]); // ext attrs
            if zip64 {
                centrals.extend_from_slice(&[0xFF; 4]); // offset sentinel
            } else {
                centrals.extend_from_slice(&(offset as u32).to_le_bytes());
            }
            centrals.extend_from_slice(name.as_bytes());
            centrals.extend_from_slice(&cextra);
        }

        let cd_offset = out.len() as u64;
        out.extend_from_slice(&centrals);
        let cd_size = centrals.len() as u64;
        let n = entries.len() as u64;

        if zip64 {
            let z64_off = out.len() as u64;
            // ZIP64 EOCD record
            out.extend_from_slice(b"PK\x06\x06");
            out.extend_from_slice(&44u64.to_le_bytes()); // record size
            out.extend_from_slice(&45u16.to_le_bytes());
            out.extend_from_slice(&45u16.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes()); // this disk
            out.extend_from_slice(&0u32.to_le_bytes()); // cd disk
            out.extend_from_slice(&n.to_le_bytes());
            out.extend_from_slice(&n.to_le_bytes());
            out.extend_from_slice(&cd_size.to_le_bytes());
            out.extend_from_slice(&cd_offset.to_le_bytes());
            // ZIP64 EOCD locator
            out.extend_from_slice(b"PK\x06\x07");
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&z64_off.to_le_bytes());
            out.extend_from_slice(&1u32.to_le_bytes());
            // EOCD with sentinels
            out.extend_from_slice(b"PK\x05\x06");
            out.extend_from_slice(&[0, 0, 0, 0]);
            out.extend_from_slice(&0xFFFFu16.to_le_bytes());
            out.extend_from_slice(&0xFFFFu16.to_le_bytes());
            out.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
            out.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
            out.extend_from_slice(&[0, 0]);
        } else {
            out.extend_from_slice(b"PK\x05\x06");
            out.extend_from_slice(&[0, 0, 0, 0]);
            out.extend_from_slice(&(n as u16).to_le_bytes());
            out.extend_from_slice(&(n as u16).to_le_bytes());
            out.extend_from_slice(&(cd_size as u32).to_le_bytes());
            out.extend_from_slice(&(cd_offset as u32).to_le_bytes());
            out.extend_from_slice(&[0, 0]);
        }
        out
    }

    #[test]
    fn zip64_entries_read_back() {
        let buf = stored_zip(&[("p0.jpg", b"first"), ("p1.jpg", b"second page")], true);
        assert!(buf.windows(4).any(|w| w == b"PK\x06\x06"), "ZIP64 EOCD");
        let mut a = Archive::open(Cursor::new(buf)).unwrap();
        let entries = a.entries().unwrap();
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["p0.jpg", "p1.jpg"]);
        assert_eq!(entries[1].size, 11);
        assert_eq!(a.read_entry(0, ENTRY_SIZE_CAP).unwrap(), b"first");
        assert_eq!(a.read_entry(1, ENTRY_SIZE_CAP).unwrap(), b"second page");
    }

    /// Entries that share a name stay separate entries, in
    /// central-directory order, each with its own bytes.
    #[test]
    fn duplicate_names_are_preserved_in_directory_order() {
        let buf = stored_zip(
            &[("p1.jpg", b"one"), ("p2.jpg", b"two"), ("p1.jpg", b"again")],
            false,
        );
        let mut a = Archive::open(Cursor::new(buf)).unwrap();
        let names: Vec<String> = a.entries().unwrap().into_iter().map(|e| e.name).collect();
        assert_eq!(names, ["p1.jpg", "p2.jpg", "p1.jpg"]);
        assert_eq!(a.read_entry(0, ENTRY_SIZE_CAP).unwrap(), b"one");
        assert_eq!(a.read_entry(2, ENTRY_SIZE_CAP).unwrap(), b"again");
    }

    #[test]
    fn corrupted_entry_fails_its_crc() {
        let mut buf = stored_zip(&[("p1.jpg", b"payload bytes")], false);
        let at = buf.windows(7).position(|w| w == b"payload").unwrap();
        buf[at] ^= 0x5A;
        let mut a = Archive::open(Cursor::new(buf)).unwrap();
        assert!(matches!(
            a.read_entry(0, ENTRY_SIZE_CAP),
            Err(CbzError::CrcMismatch { .. })
        ));
    }

    /// A forged central directory that claims to be far larger than the file
    /// itself must be rejected as a `BadArchive`, not turned into a giant
    /// `vec![0u8; cd_size]` that aborts the process. This exercises the
    /// ZIP64 path, where `cd_size` is a full `u64` taken from the input.
    #[test]
    fn forged_zip64_cd_size_is_rejected_not_allocated() {
        let buf = zip64_tail(1, 256 * 1024 * 1024 * 1024, 0); // cd_size: 256 GiB
        match Archive::open(Cursor::new(buf)) {
            Err(CbzError::BadArchive(_)) => {}
            Err(other) => panic!("expected BadArchive, got {other:?}"),
            Ok(_) => panic!("expected BadArchive, got Ok"),
        }
    }

    /// A forged `entry_count` must not drive a large speculative
    /// `Vec::with_capacity`: with an empty central directory the reader should
    /// fail cleanly at the first (missing) record rather than preallocating
    /// ~64 MiB for the claimed million entries.
    #[test]
    fn forged_zip64_entry_count_does_not_overallocate() {
        let buf = zip64_tail(1 << 20, 0, 0); // 1,048,576 entries, empty cd
        match Archive::open(Cursor::new(buf)) {
            Err(CbzError::BadArchive(_)) => {}
            Err(other) => panic!("expected BadArchive, got {other:?}"),
            Ok(_) => panic!("expected BadArchive, got Ok"),
        }
    }

    /// A stray `PK\x05\x06` inside an archive comment must not be mistaken
    /// for the real EOCD: the comment-length sanity check should skip it and
    /// the genuine (empty) archive should open cleanly.
    #[test]
    fn stray_eocd_signature_in_comment_is_skipped() {
        let mut buf = Vec::new();

        // Real EOCD (22 bytes) at offset 0, declaring an empty archive with a
        // 22-byte comment that follows.
        buf.extend_from_slice(b"PK\x05\x06");
        buf.extend_from_slice(&0u16.to_le_bytes()); // this disk
        buf.extend_from_slice(&0u16.to_le_bytes()); // disk with cd
        buf.extend_from_slice(&0u16.to_le_bytes()); // entries this disk
        buf.extend_from_slice(&0u16.to_le_bytes()); // total entries
        buf.extend_from_slice(&0u32.to_le_bytes()); // cd size
        buf.extend_from_slice(&0u32.to_le_bytes()); // cd offset
        buf.extend_from_slice(&22u16.to_le_bytes()); // comment length = 22

        // The comment is itself a stray EOCD-looking record. If picked, its
        // 0xFFFFFFFF cd_offset would trip the ZIP64-sentinel error, so a
        // successful open proves the real EOCD at offset 0 was chosen.
        buf.extend_from_slice(b"PK\x05\x06");
        buf.extend_from_slice(&0u16.to_le_bytes()); // this disk
        buf.extend_from_slice(&0u16.to_le_bytes()); // disk with cd
        buf.extend_from_slice(&0u16.to_le_bytes()); // entries this disk
        buf.extend_from_slice(&0u16.to_le_bytes()); // total entries
        buf.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes()); // cd size
        buf.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes()); // cd offset (sentinel)
        buf.extend_from_slice(&0xFFFFu16.to_le_bytes()); // comment length (mismatches EOF)

        assert_eq!(buf.len(), 44);

        let mut archive = Archive::open(Cursor::new(buf)).expect("real EOCD should win");
        assert_eq!(archive.entries().unwrap().len(), 0);
    }

    /// Non-spec trailing bytes after the EOCD (some tools append them) make
    /// the comment-length check fail for the genuine record. The reader must
    /// still find it via the signature-only fallback rather than rejecting
    /// the archive.
    #[test]
    fn trailing_bytes_after_eocd_fall_back_to_signature_match() {
        let mut buf = Vec::new();

        // EOCD (22 bytes) for an empty archive, comment length 0.
        buf.extend_from_slice(b"PK\x05\x06");
        buf.extend_from_slice(&0u16.to_le_bytes()); // this disk
        buf.extend_from_slice(&0u16.to_le_bytes()); // disk with cd
        buf.extend_from_slice(&0u16.to_le_bytes()); // entries this disk
        buf.extend_from_slice(&0u16.to_le_bytes()); // total entries
        buf.extend_from_slice(&0u32.to_le_bytes()); // cd size
        buf.extend_from_slice(&0u32.to_le_bytes()); // cd offset
        buf.extend_from_slice(&0u16.to_le_bytes()); // comment length = 0

        // Bytes past the EOCD that the (zero) comment length does not cover.
        buf.extend_from_slice(&[0xAA; 10]);

        let mut archive =
            Archive::open(Cursor::new(buf)).expect("signature fallback should find the EOCD");
        assert_eq!(archive.entries().unwrap().len(), 0);
    }

    /// When trailing bytes force the fallback, a stray signature whose
    /// declared comment overshoots EOF must be skipped in favor of the real
    /// EOCD. (A genuine EOCD never overshoots, so the fallback's fit check can
    /// only drop bogus candidates.) Without that check the fallback would grab
    /// the stray and trip its 0xFFFFFFFF cd_offset sentinel error.
    #[test]
    fn fallback_skips_stray_whose_comment_overshoots_eof() {
        let mut buf = Vec::new();

        // Real EOCD (22 bytes) for an empty archive, comment length 0.
        buf.extend_from_slice(b"PK\x05\x06");
        buf.extend_from_slice(&0u16.to_le_bytes()); // this disk
        buf.extend_from_slice(&0u16.to_le_bytes()); // disk with cd
        buf.extend_from_slice(&0u16.to_le_bytes()); // entries this disk
        buf.extend_from_slice(&0u16.to_le_bytes()); // total entries
        buf.extend_from_slice(&0u32.to_le_bytes()); // cd size
        buf.extend_from_slice(&0u32.to_le_bytes()); // cd offset
        buf.extend_from_slice(&0u16.to_le_bytes()); // comment length = 0

        // A higher-offset stray whose comment length (0xFFFF) overshoots EOF,
        // and whose sentinel cd_offset would error if the stray were selected.
        buf.extend_from_slice(b"PK\x05\x06");
        buf.extend_from_slice(&0u16.to_le_bytes()); // this disk
        buf.extend_from_slice(&0u16.to_le_bytes()); // disk with cd
        buf.extend_from_slice(&0u16.to_le_bytes()); // entries this disk
        buf.extend_from_slice(&0u16.to_le_bytes()); // total entries
        buf.extend_from_slice(&0u32.to_le_bytes()); // cd size
        buf.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes()); // cd offset (sentinel)
        buf.extend_from_slice(&0xFFFFu16.to_le_bytes()); // comment length overshoots EOF

        // Trailing bytes so neither record satisfies the exact first pass.
        buf.extend_from_slice(&[0xBB; 10]);
        assert_eq!(buf.len(), 54);

        let mut archive = Archive::open(Cursor::new(buf))
            .expect("overshooting stray should be skipped for the real EOCD");
        assert_eq!(archive.entries().unwrap().len(), 0);
    }
}
