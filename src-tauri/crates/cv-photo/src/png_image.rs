use crate::{
    Dimensions, MAX_EMBEDDED_SIDE, MAX_INPUT_BYTES, MAX_METADATA, MAX_PNG_BYTES, MIB, PhotoError,
    buffer, checked_budget, digest, half_up, orientation_from_tiff, oriented_index,
};
use flate2::{Compression, Decompress, FlushDecompress, Status, write::ZlibEncoder};
use png::{BitDepth, ColorType, Decoder, Limits, Transformations};
use std::io::{Cursor, Write};

pub(crate) const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
const DECODER_LIMIT: usize = 16 * MIB;

struct Header {
    dimensions: Dimensions,
    color: u8,
    depth: u8,
    expanded_size: u64,
}

fn header(bytes: &[u8], embedded: bool) -> Result<Header, PhotoError> {
    if bytes.len() != 13 || bytes[10..13] != [0, 0, 0] {
        return Err(PhotoError::Unsupported);
    }
    let dimensions = Dimensions {
        width: u32::from_be_bytes(bytes[..4].try_into().unwrap()),
        height: u32::from_be_bytes(bytes[4..8].try_into().unwrap()),
    };
    if embedded {
        if [dimensions.width, dimensions.height]
            .into_iter()
            .any(|side| !(1..=MAX_EMBEDDED_SIDE).contains(&side))
            || bytes[8..10] != [8, 2]
        {
            return Err(PhotoError::Verification);
        }
    } else {
        dimensions.validate_capture()?;
    }
    let depth = bytes[8];
    let color = bytes[9];
    let channels = match color {
        0 if [1, 2, 4, 8, 16].contains(&depth) => 1,
        2 if [8, 16].contains(&depth) => 3,
        3 if [1, 2, 4, 8].contains(&depth) => 1,
        4 if [8, 16].contains(&depth) => 2,
        6 if [8, 16].contains(&depth) => 4,
        _ => return Err(PhotoError::Unsupported),
    };
    let row = (u64::from(dimensions.width) * u64::from(depth) * channels).div_ceil(8) + 1;
    Ok(Header {
        dimensions,
        color,
        depth,
        expanded_size: row * u64::from(dimensions.height),
    })
}

// The pinned PNG reader intentionally allows trailing compressed data and a missing
// Adler checksum when the image rows are otherwise readable. Validate the entire
// zlib stream independently, bounding expansion before passing it to that reader.
struct Expansion {
    stream: Decompress,
    expected: u64,
    ended: bool,
}

impl Expansion {
    fn new(expected: u64) -> Self {
        Self {
            stream: Decompress::new(true),
            expected,
            ended: false,
        }
    }

    fn feed(&mut self, mut input: &[u8], finish: bool) -> Result<(), PhotoError> {
        let mut scratch = [0; 32 * 1024];
        loop {
            if self.ended {
                return if input.is_empty() {
                    Ok(())
                } else {
                    Err(PhotoError::Malformed)
                };
            }
            let before_in = self.stream.total_in();
            let before_out = self.stream.total_out();
            let status = self
                .stream
                .decompress(
                    input,
                    &mut scratch,
                    if finish {
                        FlushDecompress::Finish
                    } else {
                        FlushDecompress::None
                    },
                )
                .map_err(|_| PhotoError::Malformed)?;
            let consumed = (self.stream.total_in() - before_in) as usize;
            let produced = (self.stream.total_out() - before_out) as usize;
            if self.stream.total_out() > self.expected {
                return Err(PhotoError::Malformed);
            }
            input = &input[consumed..];
            if status == Status::StreamEnd {
                if !input.is_empty() || self.stream.total_out() != self.expected {
                    return Err(PhotoError::Malformed);
                }
                self.ended = true;
                return Ok(());
            }
            if consumed == 0 && produced == 0 {
                return if input.is_empty() && !finish {
                    Ok(())
                } else {
                    Err(PhotoError::Malformed)
                };
            }
            if input.is_empty() && !finish && produced < scratch.len() {
                return Ok(());
            }
        }
    }
}

fn parse(source: &[u8], embedded: bool) -> Result<(Header, u8, Vec<u8>), PhotoError> {
    if !source.starts_with(SIGNATURE) {
        return Err(PhotoError::Malformed);
    }
    // Only the image-critical byte stream is given to the library. One allocation
    // is bounded by the source length, regardless of compressed ancillary chunks.
    let mut clean = Vec::new();
    clean
        .try_reserve_exact(source.len())
        .map_err(|_| PhotoError::Budget)?;
    clean.extend_from_slice(SIGNATURE);
    let mut at = SIGNATURE.len();
    let mut orientation = None;
    let mut metadata = 0usize;
    let mut hdr: Option<Header> = None;
    let mut expanded: Option<Expansion> = None;
    let mut palette_entries = 0usize;
    let mut transparency = false;
    let mut idat = false;
    let mut after_idat = false;
    while at < source.len() {
        let start = at;
        let prefix = source.get(at..at + 8).ok_or(PhotoError::Malformed)?;
        let length = u32::from_be_bytes(prefix[..4].try_into().unwrap()) as usize;
        let name: &[u8; 4] = prefix[4..8].try_into().unwrap();
        if length > 0x7fff_ffff
            || !name.iter().all(u8::is_ascii_alphabetic)
            || !name[2].is_ascii_uppercase()
        {
            return Err(PhotoError::Malformed);
        }
        let end = at
            .checked_add(12)
            .and_then(|offset| offset.checked_add(length))
            .ok_or(PhotoError::Malformed)?;
        let data = source.get(at + 8..end - 4).ok_or(PhotoError::Malformed)?;
        let expected_crc = source.get(end - 4..end).ok_or(PhotoError::Malformed)?;
        let mut crc = crc32fast::Hasher::new();
        crc.update(name);
        crc.update(data);
        if crc.finalize().to_be_bytes() != expected_crc {
            return Err(PhotoError::Malformed);
        }
        if hdr.is_none() && name != b"IHDR" {
            return Err(PhotoError::Malformed);
        }
        if idat && name != b"IDAT" {
            after_idat = true;
        }
        at = end;
        if name[0].is_ascii_lowercase() {
            metadata = metadata
                .checked_add(length + 12)
                .ok_or(PhotoError::Metadata)?;
            if embedded || metadata > MAX_METADATA {
                return Err(PhotoError::Metadata);
            }
        }
        let keep = match name {
            b"IHDR" => {
                if hdr.is_some() {
                    return Err(PhotoError::Malformed);
                }
                let info = header(data, embedded)?;
                // The input, clean copy, row decoder allocations, owned RGB and
                // conservative zlib/reader scratch allowance can overlap. No full
                // decoded RGBA/16-bit image is allocated: normalization is per row.
                checked_budget(
                    MAX_INPUT_BYTES as u64
                        + source.len() as u64
                        + info.dimensions.area() * 3
                        + DECODER_LIMIT as u64
                        + 2 * MIB as u64,
                )?;
                expanded = Some(Expansion::new(info.expanded_size));
                hdr = Some(info);
                true
            }
            b"PLTE" => {
                let info = hdr.as_ref().unwrap();
                if embedded
                    || palette_entries != 0
                    || transparency
                    || idat
                    || matches!(info.color, 0 | 4)
                    || !(3..=768).contains(&length)
                    || !length.is_multiple_of(3)
                    || (info.color == 3 && length / 3 > (1usize << info.depth))
                {
                    return Err(PhotoError::Malformed);
                }
                palette_entries = length / 3;
                true
            }
            b"tRNS" => {
                let info = hdr.as_ref().unwrap();
                if transparency || idat {
                    return Err(PhotoError::Malformed);
                }
                match info.color {
                    0 if length == 2 => (),
                    2 if length == 6 => (),
                    3 if (1..=palette_entries).contains(&length) => (),
                    _ => return Err(PhotoError::Malformed),
                }
                if matches!(info.color, 0 | 2)
                    && data.chunks_exact(2).any(|sample| {
                        u32::from(u16::from_be_bytes([sample[0], sample[1]]))
                            >= (1u32 << info.depth)
                    })
                {
                    return Err(PhotoError::Malformed);
                }
                transparency = true;
                true
            }
            b"IDAT" => {
                if after_idat
                    || (embedded && idat)
                    || (hdr.as_ref().unwrap().color == 3 && palette_entries == 0)
                {
                    return Err(PhotoError::Malformed);
                }
                idat = true;
                expanded.as_mut().unwrap().feed(data, false)?;
                true
            }
            b"IEND" => {
                if length != 0 || !idat || at != source.len() {
                    return Err(PhotoError::Malformed);
                }
                expanded.as_mut().unwrap().feed(&[], true)?;
                clean.extend_from_slice(&source[start..end]);
                return Ok((hdr.unwrap(), orientation.unwrap_or(1), clean));
            }
            b"eXIf" => {
                if orientation.is_some() {
                    return Err(PhotoError::Metadata);
                }
                orientation = Some(orientation_from_tiff(data)?);
                false
            }
            b"acTL" | b"fcTL" | b"fdAT" => return Err(PhotoError::Unsupported),
            _ if name[0].is_ascii_lowercase() => false,
            _ => return Err(PhotoError::Unsupported),
        };
        if keep {
            clean.extend_from_slice(&source[start..end]);
        }
    }
    Err(PhotoError::Malformed)
}

fn decode_rows(clean: &[u8], header: Header, orientation: u8) -> Result<Vec<u8>, PhotoError> {
    let mut decoder = Decoder::new_with_limits(
        Cursor::new(clean),
        Limits {
            bytes: DECODER_LIMIT,
        },
    );
    // The pinned EXPAND path replaces invalid palette indices with opaque black.
    // Keep indexed samples packed and validate the index before mapping it.
    if header.color != 3 {
        decoder.set_transformations(Transformations::EXPAND);
    }
    let dimensions = header.dimensions;
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    let mut reader = decoder.read_info().map_err(|_| PhotoError::Decode)?;
    if (reader.info().width, reader.info().height) != (dimensions.width, dimensions.height) {
        return Err(PhotoError::Dimensions);
    }
    let (color, depth) = reader.output_color_type();
    if color == ColorType::Indexed {
        return decode_indexed(&mut reader, dimensions, orientation, header.depth);
    }
    let (channels, grayscale, alpha) = match color {
        ColorType::Grayscale => (1, true, false),
        ColorType::GrayscaleAlpha => (2, true, true),
        ColorType::Rgb => (3, false, false),
        ColorType::Rgba => (4, false, true),
        ColorType::Indexed => return Err(PhotoError::Decode),
    };
    let (sample_bytes, max_sample) = match depth {
        BitDepth::Eight => (1, 255u64),
        BitDepth::Sixteen => (2, 65535u64),
        _ => return Err(PhotoError::Decode),
    };
    let stride = channels * sample_bytes;
    let mut rgb = buffer((dimensions.area() * 3) as usize)?;
    for y in 0..dimensions.height {
        let row = reader
            .next_row()
            .map_err(|_| PhotoError::Decode)?
            .ok_or(PhotoError::Decode)?;
        if row.data().len() != dimensions.width as usize * stride {
            return Err(PhotoError::Decode);
        }
        for (x, pixel) in row.data().chunks_exact(stride).enumerate() {
            let sample = |channel: usize| -> u64 {
                let offset = channel * sample_bytes;
                if sample_bytes == 1 {
                    u64::from(pixel[offset])
                } else {
                    u64::from(u16::from_be_bytes([pixel[offset], pixel[offset + 1]]))
                }
            };
            let opacity = if alpha {
                sample(channels - 1)
            } else {
                max_sample
            };
            let index = oriented_index(dimensions, orientation, x as u32, y);
            for channel in 0..3 {
                let value = sample(if grayscale { 0 } else { channel });
                let numerator = (value * opacity + max_sample * (max_sample - opacity)) * 255;
                rgb[index + channel] = half_up(numerator, max_sample * max_sample) as u8;
            }
        }
    }
    if reader.next_row().map_err(|_| PhotoError::Decode)?.is_some() {
        return Err(PhotoError::Decode);
    }
    Ok(rgb)
}

fn decode_indexed<R: std::io::BufRead + std::io::Seek>(
    reader: &mut png::Reader<R>,
    dimensions: Dimensions,
    orientation: u8,
    depth: u8,
) -> Result<Vec<u8>, PhotoError> {
    let palette = reader
        .info()
        .palette
        .as_deref()
        .ok_or(PhotoError::Decode)?
        .to_vec();
    let alpha = reader.info().trns.as_deref().unwrap_or(&[]).to_vec();
    let depth = usize::from(depth);
    let mask = (1u16 << depth) - 1;
    let row_bytes = (dimensions.width as usize * depth).div_ceil(8);
    let mut rgb = buffer((dimensions.area() * 3) as usize)?;
    for y in 0..dimensions.height {
        let row = reader
            .next_row()
            .map_err(|_| PhotoError::Decode)?
            .ok_or(PhotoError::Decode)?;
        if row.data().len() != row_bytes {
            return Err(PhotoError::Decode);
        }
        for x in 0..dimensions.width {
            let bit = x as usize * depth;
            let pixel = ((u16::from(row.data()[bit / 8]) >> (8 - depth - bit % 8)) & mask) as usize;
            let color = palette
                .get(pixel * 3..pixel * 3 + 3)
                .ok_or(PhotoError::Malformed)?;
            let opacity = u64::from(alpha.get(pixel).copied().unwrap_or(255));
            let at = oriented_index(dimensions, orientation, x, y);
            for channel in 0..3 {
                rgb[at + channel] = half_up(
                    u64::from(color[channel]) * opacity + 255 * (255 - opacity),
                    255,
                ) as u8;
            }
        }
    }
    if reader.next_row().map_err(|_| PhotoError::Decode)?.is_some() {
        return Err(PhotoError::Decode);
    }
    Ok(rgb)
}

pub(crate) fn decode_source(source: &[u8]) -> Result<(Dimensions, u8, Vec<u8>), PhotoError> {
    let (header, orientation, clean) = parse(source, false)?;
    let dimensions = header.dimensions;
    let rgb = decode_rows(&clean, header, orientation)?;
    Ok((dimensions, orientation, rgb))
}

fn chunk(output: &mut Vec<u8>, tag: &[u8; 4], bytes: &[u8]) {
    output.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
    output.extend_from_slice(tag);
    output.extend_from_slice(bytes);
    let mut crc = crc32fast::Hasher::new();
    crc.update(tag);
    crc.update(bytes);
    output.extend_from_slice(&crc.finalize().to_be_bytes());
}

pub(crate) fn encode(dimensions: Dimensions, rgb: &[u8]) -> Result<Vec<u8>, PhotoError> {
    let mut compressed = Vec::new();
    compressed
        .try_reserve_exact(rgb.len() + dimensions.height as usize + 64 * 1024)
        .map_err(|_| PhotoError::Budget)?;
    let mut zlib = ZlibEncoder::new(compressed, Compression::default());
    for row in rgb.chunks_exact(dimensions.width as usize * 3) {
        zlib.write_all(&[0]).map_err(|_| PhotoError::Encode)?;
        zlib.write_all(row).map_err(|_| PhotoError::Encode)?;
    }
    let compressed = zlib.finish().map_err(|_| PhotoError::Encode)?;
    let mut output = Vec::new();
    output
        .try_reserve_exact(compressed.len() + 57)
        .map_err(|_| PhotoError::Budget)?;
    output.extend_from_slice(SIGNATURE);
    let mut header = [0; 13];
    header[..4].copy_from_slice(&dimensions.width.to_be_bytes());
    header[4..8].copy_from_slice(&dimensions.height.to_be_bytes());
    header[8..10].copy_from_slice(&[8, 2]);
    chunk(&mut output, b"IHDR", &header);
    chunk(&mut output, b"IDAT", &compressed);
    chunk(&mut output, b"IEND", &[]);
    if output.len() > MAX_PNG_BYTES {
        return Err(PhotoError::Encode);
    }
    Ok(output)
}

pub(crate) fn verify(
    png: &[u8],
    dimensions: Dimensions,
    rgb_sha256: [u8; 32],
) -> Result<Vec<u8>, PhotoError> {
    if png.len() > MAX_PNG_BYTES {
        return Err(PhotoError::Verification);
    }
    let (header, orientation, clean) = parse(png, true)?;
    if dimensions != header.dimensions || orientation != 1 {
        return Err(PhotoError::Verification);
    }
    let rgb = decode_rows(&clean, header, orientation)?;
    if digest(&rgb) != rgb_sha256 {
        return Err(PhotoError::Verification);
    }
    Ok(rgb)
}
