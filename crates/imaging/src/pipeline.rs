//! Decode/transcode/downscale pipeline over in-memory bytes.

use image::{DynamicImage, GenericImageView, RgbImage};

use crate::{ImagingError, BOMB_PIXEL_LIMIT};

/// Source formats the converter accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SrcFormat {
    Jpeg,
    Png,
    Gif,
    WebP,
}

impl SrcFormat {
    pub fn name(self) -> &'static str {
        match self {
            SrcFormat::Jpeg => "JPEG",
            SrcFormat::Png => "PNG",
            SrcFormat::Gif => "GIF",
            SrcFormat::WebP => "WebP",
        }
    }

    fn to_image(self) -> image::ImageFormat {
        match self {
            SrcFormat::Jpeg => image::ImageFormat::Jpeg,
            SrcFormat::Png => image::ImageFormat::Png,
            SrcFormat::Gif => image::ImageFormat::Gif,
            SrcFormat::WebP => image::ImageFormat::WebP,
        }
    }
}

/// Sniff the container format from magic bytes.
pub fn sniff(data: &[u8]) -> Option<SrcFormat> {
    if data.starts_with(&[0xFF, 0xD8]) {
        Some(SrcFormat::Jpeg)
    } else if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(SrcFormat::Png)
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        Some(SrcFormat::Gif)
    } else if data.len() >= 12 && &data[0..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        Some(SrcFormat::WebP)
    } else {
        None
    }
}

/// Header-only dimensions (no full decode).
pub fn dims(data: &[u8], fmt: SrcFormat) -> Result<(u32, u32), ImagingError> {
    if fmt == SrcFormat::Jpeg {
        let info = crate::jpeg::parse_info(data)?;
        return Ok((info.width, info.height));
    }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(data));
    reader.set_format(fmt.to_image());
    reader
        .into_dimensions()
        .map_err(|e| ImagingError::Decode(e.to_string()))
}

/// Bomb guard: reject before full decode when declared pixels exceed the cap.
pub fn guard_dims(width: u32, height: u32) -> Result<(), ImagingError> {
    if width as u64 * height as u64 > BOMB_PIXEL_LIMIT {
        Err(ImagingError::TooLarge { width, height })
    } else {
        Ok(())
    }
}

/// Full decode (callers must run [`guard_dims`] first).
pub fn decode(data: &[u8], fmt: SrcFormat) -> Result<DynamicImage, ImagingError> {
    image::load_from_memory_with_format(data, fmt.to_image())
        .map_err(|e| ImagingError::Decode(e.to_string()))
}

/// Flatten any alpha onto white and return RGB (transcodes always
/// produce 3-component color).
pub fn flatten_to_rgb(img: &DynamicImage) -> RgbImage {
    let (w, h) = img.dimensions();
    let rgba = img.to_rgba8();
    let mut out = RgbImage::new(w, h);
    for (o, p) in out.pixels_mut().zip(rgba.pixels()) {
        let a = p[3] as u32;
        for c in 0..3 {
            o[c] = ((p[c] as u32 * a + 255 * (255 - a) + 127) / 255) as u8;
        }
    }
    out
}

/// Pinned downscale formula: `round_half_up(width × target_height /
/// height)`, min 1 — so independent implementations agree byte-for-byte.
pub fn downscale_dims(width: u32, height: u32, target_height: u32) -> (u32, u32) {
    let num = width as u64 * target_height as u64;
    // .max(1): total on a zero height instead of trusting callers to
    // have rejected zero-sized images.
    let den = (height as u64).max(1);
    let w = ((2 * num + den) / (2 * den)).max(1) as u32;
    (w, target_height)
}

/// Thumbnail dims: 512-px box, floor-rounded minor dimension
/// (900×1350 → 341×512).
pub fn thumb_dims(width: u32, height: u32) -> (u32, u32) {
    if height >= width {
        let w = ((width as u64 * 512) / (height as u64).max(1)).max(1) as u32;
        (w, 512)
    } else {
        let h = ((height as u64 * 512) / (width as u64).max(1)).max(1) as u32;
        (512, h)
    }
}

/// Resize to exact target dims (Lanczos3, deterministic pure-Rust path).
pub fn resize(img: &RgbImage, w: u32, h: u32) -> RgbImage {
    image::imageops::resize(img, w, h, image::imageops::FilterType::Lanczos3)
}

/// Encode RGB to a baseline JFIF JPEG, 4:2:0, no restart intervals.
pub fn encode_jpeg(rgb: &RgbImage, quality: u8) -> Result<Vec<u8>, ImagingError> {
    let (w, h) = rgb.dimensions();
    if w > u16::MAX as u32 || h > u16::MAX as u32 {
        return Err(ImagingError::Encode(format!(
            "dimensions {w}x{h} exceed JPEG limits"
        )));
    }
    let mut out = Vec::new();
    let mut enc = jpeg_encoder::Encoder::new(&mut out, quality);
    enc.set_sampling_factor(jpeg_encoder::SamplingFactor::F_2_2); // 4:2:0
    enc.encode(
        rgb.as_raw(),
        w as u16,
        h as u16,
        jpeg_encoder::ColorType::Rgb,
    )
    .map_err(|e| ImagingError::Encode(e.to_string()))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_dims_do_not_divide_by_zero() {
        // Callers reject zero-sized images, but these are pub fns: a
        // zero divisor must degrade, not panic.
        assert_eq!(downscale_dims(100, 0, 1350).1, 1350);
        let _ = thumb_dims(0, 0);
        let _ = thumb_dims(100, 0);
        let _ = thumb_dims(0, 100);
    }

    #[test]
    fn downscale_formula_pinned() {
        // round_half_up: 900 * 1350 / 2000 = 607.5 -> 608
        assert_eq!(downscale_dims(900, 2000, 1350), (608, 1350));
        assert_eq!(downscale_dims(1000, 2000, 1350), (675, 1350));
        assert_eq!(downscale_dims(999, 2000, 1350), (674, 1350)); // 674.325
        assert_eq!(downscale_dims(1, 100_000, 1350), (1, 1350)); // min 1
    }

    #[test]
    fn thumb_dims_floor_minor() {
        assert_eq!(thumb_dims(900, 1350), (341, 512)); // ledger example
        assert_eq!(thumb_dims(1350, 900), (512, 341));
        assert_eq!(thumb_dims(512, 512), (512, 512));
    }

    #[test]
    fn flatten_alpha_onto_white() {
        let mut img = image::RgbaImage::new(2, 1);
        img.put_pixel(0, 0, image::Rgba([0, 0, 0, 0])); // fully transparent
        img.put_pixel(1, 0, image::Rgba([255, 0, 0, 128]));
        let rgb = flatten_to_rgb(&DynamicImage::ImageRgba8(img));
        assert_eq!(rgb.get_pixel(0, 0).0, [255, 255, 255]);
        let p = rgb.get_pixel(1, 0).0;
        assert!(p[0] > 200 && p[1] > 100 && p[1] < 160, "{p:?}");
    }

    #[test]
    fn encode_is_jfif_color_no_rst() {
        let rgb = RgbImage::from_pixel(32, 48, image::Rgb([120, 130, 140]));
        let bytes = encode_jpeg(&rgb, 90).unwrap();
        let info = crate::jpeg::parse_info(&bytes).unwrap();
        assert!(info.jfif_first);
        assert_eq!(info.components, 3);
        assert!(!info.has_rst);
        assert_eq!((info.width, info.height), (32, 48));
    }

    #[test]
    fn sniff_formats() {
        assert_eq!(sniff(&[0xFF, 0xD8, 0xFF]), Some(SrcFormat::Jpeg));
        assert_eq!(sniff(b"\x89PNG\r\n\x1a\nxxxx"), Some(SrcFormat::Png));
        assert_eq!(sniff(b"GIF89a...."), Some(SrcFormat::Gif));
        assert_eq!(
            sniff(b"RIFF\x00\x00\x00\x00WEBPVP8 "),
            Some(SrcFormat::WebP)
        );
        assert_eq!(sniff(b"not an image"), None);
    }

    #[test]
    fn bomb_guard() {
        assert!(guard_dims(10_000, 11_000).is_ok());
        assert!(guard_dims(11_000, 11_000).is_err());
    }
}
