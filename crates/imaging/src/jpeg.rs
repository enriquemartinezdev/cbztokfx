//! JPEG segment walking: dimensions, JFIF classification, the lossless
//! APP0 splice, and segment-aware restart-marker detection.
//!
//! Restart detection is deliberately NOT a naive whole-file
//! `FF D0..D7` scan: bytes inside APPn payloads (EXIF thumbnails, ICC
//! profiles) are data, not markers. We count a DRI segment (nonzero
//! interval) before SOS, or genuine `FF D0`–`FF D7` in entropy-coded
//! scan data.

use std::borrow::Cow;

use crate::ImagingError;

/// The standard 18-byte JFIF APP0 to splice after SOI when absent.
pub const JFIF_APP0: [u8; 18] = [
    0xFF, 0xE0, 0x00, 0x10, 0x4A, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x00, 0x00, 0x01, 0x00, 0x01,
    0x00, 0x00,
];

#[derive(Clone, Copy, Debug)]
pub struct JpegInfo {
    pub width: u32,
    pub height: u32,
    pub components: u8,
    /// File begins SOI + APP0/JFIF.
    pub jfif_first: bool,
    /// Genuine restart markers: DRI (nonzero) before SOS, or RSTn in
    /// entropy-coded data.
    pub has_rst: bool,
}

fn bad(msg: impl Into<String>) -> ImagingError {
    ImagingError::BadJpeg(msg.into())
}

/// Full segment walk (including scan data) over a complete JPEG.
pub fn parse_info(data: &[u8]) -> Result<JpegInfo, ImagingError> {
    if data.len() < 4 || data[0] != 0xFF || data[1] != 0xD8 {
        return Err(bad("missing SOI"));
    }
    let mut pos = 2usize;
    let mut info = JpegInfo {
        width: 0,
        height: 0,
        components: 0,
        jfif_first: false,
        has_rst: false,
    };
    let mut first_segment = true;
    let mut sof_seen = false;
    let mut dri_nonzero = false;

    loop {
        // find the next marker (skip fill bytes)
        while pos < data.len() && data[pos] == 0xFF && data.get(pos + 1) == Some(&0xFF) {
            pos += 1;
        }
        if pos + 1 >= data.len() {
            break; // truncated tail after last scan is tolerated
        }
        if data[pos] != 0xFF {
            return Err(bad(format!("expected marker at offset {pos}")));
        }
        let marker = data[pos + 1];
        pos += 2;
        match marker {
            0xD9 => break, // EOI
            0x01 | 0xD0..=0xD7 => {
                // TEM / stray RST between segments
                continue;
            }
            _ => {}
        }
        if pos + 2 > data.len() {
            return Err(bad("truncated segment length"));
        }
        let seg_len = u16::from_be_bytes([data[pos], data[pos + 1]]) as usize;
        if seg_len < 2 || pos + seg_len > data.len() {
            return Err(bad(format!("segment 0x{marker:02X} overruns file")));
        }
        let payload = &data[pos + 2..pos + seg_len];

        if first_segment {
            info.jfif_first = marker == 0xE0 && payload.starts_with(b"JFIF\0");
            first_segment = false;
        }

        match marker {
            // SOFn (not DHT C4 / JPG C8 / DAC CC)
            0xC0..=0xCF if marker != 0xC4 && marker != 0xC8 && marker != 0xCC => {
                if payload.len() < 6 {
                    return Err(bad("SOF too short"));
                }
                info.height = u16::from_be_bytes([payload[1], payload[2]]) as u32;
                info.width = u16::from_be_bytes([payload[3], payload[4]]) as u32;
                info.components = payload[5];
                sof_seen = true;
            }
            0xDD => {
                // DRI
                if payload.len() >= 2 && u16::from_be_bytes([payload[0], payload[1]]) != 0 {
                    dri_nonzero = true;
                }
            }
            0xDA => {
                // SOS: walk entropy-coded data
                pos += seg_len;
                loop {
                    match data[pos..].iter().position(|&b| b == 0xFF) {
                        None => {
                            pos = data.len();
                            break;
                        }
                        Some(rel) => {
                            pos += rel;
                            let next = match data.get(pos + 1) {
                                Some(&b) => b,
                                None => {
                                    pos = data.len();
                                    break;
                                }
                            };
                            match next {
                                0x00 | 0xFF => pos += if next == 0x00 { 2 } else { 1 }, // stuffing / fill
                                0xD0..=0xD7 => {
                                    info.has_rst = true;
                                    pos += 2;
                                }
                                _ => break, // real marker ends the scan
                            }
                        }
                    }
                }
                continue; // pos already sits at the next marker (or EOF)
            }
            _ => {}
        }
        pos += seg_len;
    }

    if !sof_seen {
        return Err(bad("no SOF segment"));
    }
    if dri_nonzero {
        info.has_rst = true;
    }
    Ok(info)
}

/// Guarantee JFIF-first: splice the standard APP0 after SOI when the
/// file does not already start SOI + APP0/JFIF. Lossless — all other
/// bytes are preserved verbatim.
pub fn ensure_jfif(data: &[u8]) -> Result<Cow<'_, [u8]>, ImagingError> {
    if data.len() < 2 || data[0] != 0xFF || data[1] != 0xD8 {
        return Err(bad("missing SOI"));
    }
    let jfif_first = data.len() >= 4
        && data[2] == 0xFF
        && data[3] == 0xE0
        && data.len() >= 11
        && data[6..11] == *b"JFIF\0";
    if jfif_first {
        return Ok(Cow::Borrowed(data));
    }
    let mut out = Vec::with_capacity(data.len() + JFIF_APP0.len());
    out.extend_from_slice(&data[..2]);
    out.extend_from_slice(&JFIF_APP0);
    out.extend_from_slice(&data[2..]);
    Ok(Cow::Owned(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Minimal syntactically-valid JPEG: SOI + optional extra segments +
    /// SOF0 + SOS + scan bytes + EOI.
    fn build_jpeg(pre_sof: &[Vec<u8>], scan: &[u8]) -> Vec<u8> {
        let mut v = vec![0xFF, 0xD8];
        for seg in pre_sof {
            v.extend_from_slice(seg);
        }
        // SOF0: precision 8, 32x64, 3 components
        v.extend_from_slice(&[
            0xFF, 0xC0, 0x00, 0x11, 0x08, 0x00, 0x20, 0x00, 0x40, 0x03, 0x01, 0x22, 0x00, 0x02,
            0x11, 0x01, 0x03, 0x11, 0x01,
        ]);
        // SOS: 3 components
        v.extend_from_slice(&[
            0xFF, 0xDA, 0x00, 0x0C, 0x03, 0x01, 0x00, 0x02, 0x11, 0x03, 0x11, 0x00, 0x3F, 0x00,
        ]);
        v.extend_from_slice(scan);
        v.extend_from_slice(&[0xFF, 0xD9]);
        v
    }

    fn app0_jfif() -> Vec<u8> {
        JFIF_APP0.to_vec()
    }

    fn app1_with_rst_bytes() -> Vec<u8> {
        // APP1 whose payload contains FF D5 — data, not a marker
        let payload = [b'E', b'x', b'i', b'f', 0, 0, 0xFF, 0xD5, 0x12, 0x34];
        let mut seg = vec![0xFF, 0xE1];
        seg.extend_from_slice(&((payload.len() + 2) as u16).to_be_bytes());
        seg.extend_from_slice(&payload);
        seg
    }

    #[test]
    fn dims_and_components() {
        let j = build_jpeg(&[app0_jfif()], &[0x12, 0x34]);
        let info = parse_info(&j).unwrap();
        assert_eq!((info.width, info.height, info.components), (64, 32, 3));
        assert!(info.jfif_first);
        assert!(!info.has_rst);
    }

    #[test]
    fn rst_in_appn_payload_is_ignored() {
        // The naive-scan false-positive case: our detector must
        // NOT count marker-like bytes inside an APPn payload.
        let j = build_jpeg(&[app0_jfif(), app1_with_rst_bytes()], &[0x12, 0x34]);
        let info = parse_info(&j).unwrap();
        assert!(!info.has_rst, "APPn payload bytes are data, not markers");
    }

    #[test]
    fn genuine_rst_in_scan_detected() {
        let j = build_jpeg(&[app0_jfif()], &[0x12, 0xFF, 0xD0, 0x34, 0xFF, 0x00, 0x56]);
        let info = parse_info(&j).unwrap();
        assert!(info.has_rst);
    }

    #[test]
    fn dri_before_sos_detected() {
        let dri = vec![0xFF, 0xDD, 0x00, 0x04, 0x00, 0x10];
        let j = build_jpeg(&[app0_jfif(), dri], &[0x12, 0x34]);
        assert!(parse_info(&j).unwrap().has_rst);
        // zero interval disables restarts
        let dri0 = vec![0xFF, 0xDD, 0x00, 0x04, 0x00, 0x00];
        let j = build_jpeg(&[app0_jfif(), dri0], &[0x12, 0x34]);
        assert!(!parse_info(&j).unwrap().has_rst);
    }

    #[test]
    fn splice_on_stripped_app0() {
        let j = build_jpeg(&[], &[0x12, 0x34]);
        assert!(!parse_info(&j).unwrap().jfif_first);
        let fixed = ensure_jfif(&j).unwrap();
        assert_eq!(&fixed[..2], &[0xFF, 0xD8]);
        assert_eq!(&fixed[2..20], &JFIF_APP0);
        assert_eq!(&fixed[20..], &j[2..]); // rest verbatim
        assert!(parse_info(&fixed).unwrap().jfif_first);
    }

    #[test]
    fn splice_on_exif_first() {
        let j = build_jpeg(&[app1_with_rst_bytes()], &[0x12, 0x34]);
        assert!(!parse_info(&j).unwrap().jfif_first);
        let fixed = ensure_jfif(&j).unwrap();
        assert!(parse_info(&fixed).unwrap().jfif_first);
        // spliced APP0 sits before the original APP1
        assert_eq!(&fixed[2..20], &JFIF_APP0);
        assert_eq!(fixed[20], 0xFF);
        assert_eq!(fixed[21], 0xE1);
    }

    #[test]
    fn passthrough_when_already_jfif() {
        let j = build_jpeg(&[app0_jfif()], &[0x12]);
        let fixed = ensure_jfif(&j).unwrap();
        assert!(matches!(fixed, Cow::Borrowed(_)));
    }
}
