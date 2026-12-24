//! Bounded, local CV photo pixel admission and canonical rendering.
//!
//! The caller owns file custody and document identity. Only the normalized RGB8 and
//! its provenance survive capture. Embedded and preview PNGs contain no source metadata.

mod jpeg;
mod png_image;

use sha2::{Digest, Sha256};
use std::{fmt, sync::Mutex};

const MIB: usize = 1024 * 1024;
pub const MAX_INPUT_BYTES: usize = 8 * MIB;
const MAX_CAPTURE_BYTES: u64 = 128 * MIB as u64;
const MAX_METADATA: usize = 256 * 1024;
const MAX_ORIENTATION: usize = 64 * 1024;
const MAX_SIDE: u32 = 4096;
const MIN_SIDE: u32 = 64;
const MAX_EMBEDDED_SIDE: u32 = 1200;
const MAX_PREVIEW_SIDE: u32 = 512;
const MAX_PNG_BYTES: usize = 5 * MIB;
const DRAWING_EMU: u32 = 1_152_000;
const EMU_PER_INCH: u64 = 914_400;

// A source-dimension limit does not bound the combined workspace of parallel decodes.
static CAPTURE: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    Jpeg,
    Png,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dimensions {
    pub width: u32,
    pub height: u32,
}

impl Dimensions {
    fn validate_capture(self) -> Result<(), PhotoError> {
        if !(MIN_SIDE..=MAX_SIDE).contains(&self.width)
            || !(MIN_SIDE..=MAX_SIDE).contains(&self.height)
        {
            return Err(PhotoError::Dimensions);
        }
        Ok(())
    }

    fn area(self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }

    fn bounded(self, max_side: u32) -> Self {
        let long = self.width.max(self.height);
        if long <= max_side {
            return self;
        }
        Self {
            width: half_up(u64::from(self.width) * u64::from(max_side), u64::from(long)).max(1),
            height: half_up(
                u64::from(self.height) * u64::from(max_side),
                u64::from(long),
            )
            .max(1),
        }
    }

    fn orient(self, orientation: u8) -> Self {
        if orientation >= 5 {
            Self {
                width: self.height,
                height: self.width,
            }
        } else {
            self
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Crop {
    pub x: u32,
    pub y: u32,
    pub side: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhotoMode {
    Fit,
    Crop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureInfo {
    pub source_kind: SourceKind,
    pub source_bytes: usize,
    pub source_sha256: [u8; 32],
    pub source_dimensions: Dimensions,
    pub orientation: u8,
    pub oriented_dimensions: Dimensions,
    pub rgb_sha256: [u8; 32],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhotoMetrics {
    pub source_rect: Rect,
    pub embedded_dimensions: Dimensions,
    pub width_emu: u32,
    pub height_emu: u32,
    pub low_resolution: bool,
}

impl PhotoMetrics {
    pub fn ppi_x(&self) -> f64 {
        f64::from(self.embedded_dimensions.width) * EMU_PER_INCH as f64 / f64::from(self.width_emu)
    }

    pub fn ppi_y(&self) -> f64 {
        f64::from(self.embedded_dimensions.height) * EMU_PER_INCH as f64
            / f64::from(self.height_emu)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedPhoto {
    pub metrics: PhotoMetrics,
    pub png_dimensions: Dimensions,
    pub png: Vec<u8>,
    pub png_rgb_sha256: [u8; 32],
}

pub struct Asset {
    info: CaptureInfo,
    rgb: Vec<u8>,
}

impl fmt::Debug for Asset {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Asset(..)")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhotoError {
    InputLimit,
    Dimensions,
    Unsupported,
    Malformed,
    Metadata,
    Budget,
    Decode,
    Crop,
    Verification,
    Encode,
}

impl fmt::Display for PhotoError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::InputLimit => "The photo exceeds the input limit.",
            Self::Dimensions => "The photo dimensions are outside the allowed range.",
            Self::Unsupported => "This photo format or feature is unsupported.",
            Self::Malformed => "The photo structure is invalid or incomplete.",
            Self::Metadata => "The photo orientation or metadata is invalid or excessive.",
            Self::Budget => "The photo exceeds safe capture resources.",
            Self::Decode => "The photo pixels could not be decoded.",
            Self::Crop => "The photo crop is outside the allowed image area.",
            Self::Verification => "The retained photo pixels could not be verified.",
            Self::Encode => "The normalized photo could not be encoded.",
        })
    }
}

impl std::error::Error for PhotoError {}

impl Asset {
    pub fn capture(source: &[u8]) -> Result<Self, PhotoError> {
        if source.is_empty() || source.len() > MAX_INPUT_BYTES {
            return Err(PhotoError::InputLimit);
        }
        let _capture = CAPTURE.lock().map_err(|_| PhotoError::Budget)?;
        let source_kind = if source.starts_with(b"\xff\xd8") {
            SourceKind::Jpeg
        } else if source.starts_with(png_image::SIGNATURE) {
            SourceKind::Png
        } else {
            return Err(PhotoError::Unsupported);
        };
        let (source_dimensions, orientation, rgb) = match source_kind {
            SourceKind::Jpeg => jpeg::decode(source)?,
            SourceKind::Png => png_image::decode_source(source)?,
        };
        let info = CaptureInfo {
            source_kind,
            source_bytes: source.len(),
            source_sha256: digest(source),
            source_dimensions,
            orientation,
            oriented_dimensions: source_dimensions.orient(orientation),
            rgb_sha256: digest(&rgb),
        };
        Ok(Self { info, rgb })
    }

    pub fn restore(info: CaptureInfo, rgb: Vec<u8>) -> Result<Self, PhotoError> {
        info.source_dimensions.validate_capture()?;
        if !(1..=8).contains(&info.orientation)
            || !(1..=MAX_INPUT_BYTES).contains(&info.source_bytes)
            || info.oriented_dimensions != info.source_dimensions.orient(info.orientation)
            || rgb.len() as u64 != info.oriented_dimensions.area() * 3
            || digest(&rgb) != info.rgb_sha256
        {
            return Err(PhotoError::Verification);
        }
        Ok(Self { info, rgb })
    }

    pub fn info(&self) -> &CaptureInfo {
        &self.info
    }

    pub fn rgb(&self) -> &[u8] {
        &self.rgb
    }

    pub fn centered_crop(&self) -> Crop {
        let dimensions = self.info.oriented_dimensions;
        let side = dimensions.width.min(dimensions.height);
        Crop {
            x: (dimensions.width - side) / 2,
            y: (dimensions.height - side) / 2,
            side,
        }
    }

    pub fn render(&self, mode: PhotoMode, crop: Crop) -> Result<RenderedPhoto, PhotoError> {
        self.render_at(mode, crop, MAX_EMBEDDED_SIDE)
    }

    pub fn preview(&self, mode: PhotoMode, crop: Crop) -> Result<RenderedPhoto, PhotoError> {
        self.render_at(mode, crop, MAX_PREVIEW_SIDE)
    }

    fn render_at(
        &self,
        mode: PhotoMode,
        crop: Crop,
        max_side: u32,
    ) -> Result<RenderedPhoto, PhotoError> {
        let metrics = photo_metrics(self.info.oriented_dimensions, mode, crop)?;
        let rect = metrics.source_rect;
        let png_dimensions = Dimensions {
            width: rect.width,
            height: rect.height,
        }
        .bounded(max_side);
        let pixels = resize(
            &self.rgb,
            self.info.oriented_dimensions,
            rect,
            png_dimensions,
        )?;
        let png_rgb_sha256 = digest(&pixels);
        let png = png_image::encode(png_dimensions, &pixels)?;
        Ok(RenderedPhoto {
            metrics,
            png_dimensions,
            png,
            png_rgb_sha256,
        })
    }
}

pub fn photo_metrics(
    dimensions: Dimensions,
    mode: PhotoMode,
    crop: Crop,
) -> Result<PhotoMetrics, PhotoError> {
    dimensions.validate_capture()?;
    if !(MIN_SIDE..=dimensions.width.min(dimensions.height)).contains(&crop.side)
        || crop.x > dimensions.width - crop.side
        || crop.y > dimensions.height - crop.side
    {
        return Err(PhotoError::Crop);
    }
    let source_rect = match mode {
        PhotoMode::Fit => Rect {
            x: 0,
            y: 0,
            width: dimensions.width,
            height: dimensions.height,
        },
        PhotoMode::Crop => Rect {
            x: crop.x,
            y: crop.y,
            width: crop.side,
            height: crop.side,
        },
    };
    let selected = Dimensions {
        width: source_rect.width,
        height: source_rect.height,
    };
    let embedded_dimensions = selected.bounded(MAX_EMBEDDED_SIDE);
    let long = u64::from(selected.width.max(selected.height));
    let width_emu = half_up(u64::from(selected.width) * u64::from(DRAWING_EMU), long).max(1);
    let height_emu = half_up(u64::from(selected.height) * u64::from(DRAWING_EMU), long).max(1);
    let low_resolution = u64::from(embedded_dimensions.width) * EMU_PER_INCH
        < 300 * u64::from(width_emu)
        || u64::from(embedded_dimensions.height) * EMU_PER_INCH < 300 * u64::from(height_emu);
    Ok(PhotoMetrics {
        source_rect,
        embedded_dimensions,
        width_emu,
        height_emu,
        low_resolution,
    })
}

pub fn verify_embedded_png(
    png: &[u8],
    dimensions: Dimensions,
    rgb_sha256: [u8; 32],
) -> Result<(), PhotoError> {
    let _capture = CAPTURE.lock().map_err(|_| PhotoError::Budget)?;
    png_image::verify(png, dimensions, rgb_sha256).map(|_| ())
}

/// Produce a new, bounded preview from the verified embedded image itself.
/// Its pixels already represent the saved framing, including any crop.
pub fn preview_embedded_png(
    png: &[u8],
    dimensions: Dimensions,
    rgb_sha256: [u8; 32],
) -> Result<Vec<u8>, PhotoError> {
    let _capture = CAPTURE.lock().map_err(|_| PhotoError::Budget)?;
    let rgb = png_image::verify(png, dimensions, rgb_sha256)?;
    let output = dimensions.bounded(MAX_PREVIEW_SIDE);
    let pixels = if output == dimensions {
        rgb
    } else {
        resize(
            &rgb,
            dimensions,
            Rect {
                x: 0,
                y: 0,
                width: dimensions.width,
                height: dimensions.height,
            },
            output,
        )?
    };
    let preview = png_image::encode(output, &pixels)?;
    if preview.len() > MIB {
        return Err(PhotoError::Encode);
    }
    Ok(preview)
}

fn digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn half_up(numerator: u64, denominator: u64) -> u32 {
    ((numerator + denominator / 2) / denominator) as u32
}

fn checked_budget(bytes: u64) -> Result<(), PhotoError> {
    if bytes > MAX_CAPTURE_BYTES {
        return Err(PhotoError::Budget);
    }
    Ok(())
}

fn buffer(size: usize) -> Result<Vec<u8>, PhotoError> {
    let mut buffer = Vec::new();
    buffer
        .try_reserve_exact(size)
        .map_err(|_| PhotoError::Budget)?;
    buffer.resize(size, 0);
    Ok(buffer)
}

fn oriented_index(dimensions: Dimensions, orientation: u8, x: u32, y: u32) -> usize {
    let right = dimensions.width - 1 - x;
    let bottom = dimensions.height - 1 - y;
    let (x, y) = match orientation {
        1 => (x, y),
        2 => (right, y),
        3 => (right, bottom),
        4 => (x, bottom),
        5 => (y, x),
        6 => (bottom, x),
        7 => (bottom, right),
        8 => (y, right),
        _ => unreachable!("orientation already verified"),
    };
    ((y * dimensions.orient(orientation).width + x) * 3) as usize
}

fn resize(
    rgb: &[u8],
    source: Dimensions,
    rect: Rect,
    output: Dimensions,
) -> Result<Vec<u8>, PhotoError> {
    let mut result = buffer((output.area() * 3) as usize)?;
    // The overlap numerators use the output side as their common denominator.
    // The rectangle of one target pixel has area rect.width * rect.height in
    // those units, so a single final half-up division is exact on both axes.
    let weight = u64::from(rect.width) * u64::from(rect.height);
    for y in 0..output.height {
        let top = y * rect.height;
        let bottom = top + rect.height;
        for x in 0..output.width {
            let left = x * rect.width;
            let right = left + rect.width;
            let mut sum = [0u64; 3];
            for sy in top / output.height..bottom.div_ceil(output.height) {
                let vertical = bottom.min((sy + 1) * output.height) - top.max(sy * output.height);
                for sx in left / output.width..right.div_ceil(output.width) {
                    let horizontal =
                        right.min((sx + 1) * output.width) - left.max(sx * output.width);
                    let overlap = u64::from(vertical) * u64::from(horizontal);
                    let at = (((rect.y + sy) * source.width + rect.x + sx) * 3) as usize;
                    for channel in 0..3 {
                        sum[channel] += u64::from(rgb[at + channel]) * overlap;
                    }
                }
            }
            let at = ((y * output.width + x) * 3) as usize;
            for channel in 0..3 {
                result[at + channel] = half_up(sum[channel], weight) as u8;
            }
        }
    }
    Ok(result)
}

// The TIFF byte order and first-directory entry bounds are checked before reading
// the inline orientation. Other entries are validated structurally but their values
// are never decoded, including pointers to EXIF/location metadata.
fn orientation_from_tiff(tiff: &[u8]) -> Result<u8, PhotoError> {
    if tiff.len() > MAX_ORIENTATION || tiff.len() < 8 {
        return Err(PhotoError::Metadata);
    }
    let little = match &tiff[..2] {
        b"II" => true,
        b"MM" => false,
        _ => return Err(PhotoError::Metadata),
    };
    let short = |bytes: &[u8]| {
        let value = [bytes[0], bytes[1]];
        if little {
            u16::from_le_bytes(value)
        } else {
            u16::from_be_bytes(value)
        }
    };
    let long = |bytes: &[u8]| {
        let value = [bytes[0], bytes[1], bytes[2], bytes[3]];
        if little {
            u32::from_le_bytes(value)
        } else {
            u32::from_be_bytes(value)
        }
    };
    if short(&tiff[2..4]) != 42 {
        return Err(PhotoError::Metadata);
    }
    let start = long(&tiff[4..8]) as usize;
    if start < 8 || start > tiff.len() - 2 || !start.is_multiple_of(2) {
        return Err(PhotoError::Metadata);
    }
    let count = usize::from(short(&tiff[start..start + 2]));
    let end = start + 2 + count * 12;
    if end + 4 > tiff.len() {
        return Err(PhotoError::Metadata);
    }
    let mut orientation = None;
    for entry in tiff[start + 2..end].chunks_exact(12) {
        let tag = short(&entry[..2]);
        let format = short(&entry[2..4]);
        let count = u64::from(long(&entry[4..8]));
        let unit = match format {
            1 | 2 | 6 | 7 => 1,
            3 | 8 => 2,
            4 | 9 | 11 | 13 => 4,
            5 | 10 | 12 => 8,
            _ => return Err(PhotoError::Metadata),
        };
        if count == 0 {
            return Err(PhotoError::Metadata);
        }
        if count * unit > 4 {
            let offset = u64::from(long(&entry[8..12]));
            if offset < 8 || offset + count * unit > tiff.len() as u64 {
                return Err(PhotoError::Metadata);
            }
        }
        if tag == 0x0112 {
            let value = short(&entry[8..10]);
            if orientation.is_some() || format != 3 || count != 1 || !(1..=8).contains(&value) {
                return Err(PhotoError::Metadata);
            }
            orientation = Some(value as u8);
        }
    }
    let next = long(&tiff[end..end + 4]) as usize;
    if next != 0 && (next < 8 || next > tiff.len() - 2 || !next.is_multiple_of(2)) {
        return Err(PhotoError::Metadata);
    }
    Ok(orientation.unwrap_or(1))
}
