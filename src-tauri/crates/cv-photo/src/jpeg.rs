mod entropy;

use crate::{
    Dimensions, MAX_INPUT_BYTES, MAX_METADATA, MIB, PhotoError, buffer, checked_budget, half_up,
    orientation_from_tiff, oriented_index,
};
use entropy::{Huffman, Scan};
use jpeg_decoder::{Decoder, PixelFormat};

struct Component {
    id: u8,
    h: usize,
    v: usize,
    quant: usize,
    block_width: usize,
    block_height: usize,
    scan_width: usize,
    scan_height: usize,
    levels: [i8; 64],
    nonzero: Vec<u64>,
}

struct Frame {
    dimensions: Dimensions,
    progressive: bool,
    mcu_width: usize,
    mcu_height: usize,
    components: Vec<Component>,
}

impl Frame {
    fn parse(data: &[u8], progressive: bool, source_bytes: usize) -> Result<Self, PhotoError> {
        if data.len() < 6 || data[0] != 8 || !matches!(data[5], 1 | 3 | 4) {
            return Err(PhotoError::Unsupported);
        }
        let count = usize::from(data[5]);
        if data.len() != 6 + 3 * count {
            return Err(PhotoError::Malformed);
        }
        let dimensions = Dimensions {
            width: u32::from(u16::from_be_bytes([data[3], data[4]])),
            height: u32::from(u16::from_be_bytes([data[1], data[2]])),
        };
        dimensions.validate_capture()?;
        let mut components: Vec<Component> = Vec::with_capacity(count);
        for entry in data[6..].chunks_exact(3) {
            let h = usize::from(entry[1] >> 4);
            let v = usize::from(entry[1] & 15);
            let quant = usize::from(entry[2]);
            if !(1..=4).contains(&h)
                || !(1..=4).contains(&v)
                || quant > 3
                || components.iter().any(|component| component.id == entry[0])
                || (count == 1 && (h != 1 || v != 1))
            {
                return Err(PhotoError::Unsupported);
            }
            components.push(Component {
                id: entry[0],
                h,
                v,
                quant,
                block_width: 0,
                block_height: 0,
                scan_width: 0,
                scan_height: 0,
                levels: [-1; 64],
                nonzero: Vec::new(),
            });
        }
        let hmax = components
            .iter()
            .map(|component| component.h)
            .max()
            .unwrap();
        let vmax = components
            .iter()
            .map(|component| component.v)
            .max()
            .unwrap();
        let width = dimensions.width as usize;
        let height = dimensions.height as usize;
        let mcu_width = width.div_ceil(hmax * 8);
        let mcu_height = height.div_ceil(vmax * 8);
        let mut planes = 0u64;
        let mut row_workspace = 0u64;
        for component in &mut components {
            if hmax % component.h != 0 || vmax % component.v != 0 {
                return Err(PhotoError::Unsupported);
            }
            component.block_width = mcu_width * component.h;
            component.block_height = mcu_height * component.v;
            component.scan_width = (width * component.h).div_ceil(hmax * 8);
            component.scan_height = (height * component.v).div_ceil(vmax * 8);
            planes += (component.block_width * component.block_height * 64) as u64;
            row_workspace += (component.block_width * component.v * 128) as u64;
        }
        // jpeg-decoder without Rayon still uses per-component MPSC workers for
        // large inputs. A whole frame of i16 coefficient rows can be queued while
        // the decoder holds progressive i16 coefficients and u8 component planes.
        // Output conversion follows worker drainage but overlaps retained progressive
        // coefficients and all planes. Normalization follows decoder destruction.
        let source = MAX_INPUT_BYTES as u64 + source_bytes as u64;
        let coeff = if progressive { planes * 2 } else { 0 };
        let decoder_scratch = 12 * MIB as u64; // worker stacks, messages, tables, row conversion
        let raw = dimensions.area() * count as u64;
        let validation = if progressive { planes / 8 } else { 0 }; // one u64 mask per block
        checked_budget(source + validation + decoder_scratch)?;
        checked_budget(source + coeff + planes * 3 + row_workspace + decoder_scratch)?;
        checked_budget(source + coeff + planes + raw + decoder_scratch)?;
        checked_budget(source + raw + dimensions.area() * 3 + decoder_scratch)?;
        if progressive {
            for component in &mut components {
                let size = component.block_width * component.block_height;
                component
                    .nonzero
                    .try_reserve_exact(size)
                    .map_err(|_| PhotoError::Budget)?;
                component.nonzero.resize(size, 0);
            }
        }
        Ok(Self {
            dimensions,
            progressive,
            mcu_width,
            mcu_height,
            components,
        })
    }
}

fn scan_end(source: &[u8], mut at: usize) -> Result<usize, PhotoError> {
    while at < source.len() {
        if source[at] != 0xff {
            at += 1;
            continue;
        }
        let start = at;
        at += 1;
        while source.get(at) == Some(&0xff) {
            at += 1;
        }
        match source.get(at) {
            Some(0) if at == start + 1 => at += 1, // stuffed entropy data
            Some(0xd0..=0xd7) => at += 1,          // restart markers belong to the scan
            Some(0) | None => return Err(PhotoError::Malformed),
            Some(_) => return Ok(start),
        }
    }
    Err(PhotoError::Malformed)
}

fn quant_tables(mut data: &[u8], present: &mut [bool; 4]) -> Result<(), PhotoError> {
    if data.is_empty() {
        return Err(PhotoError::Malformed);
    }
    while !data.is_empty() {
        let precision = data[0] >> 4;
        let index = usize::from(data[0] & 15);
        if precision > 1 || index > 3 {
            return Err(PhotoError::Malformed);
        }
        let width = usize::from(precision + 1);
        let table = data.get(1..1 + width * 64).ok_or(PhotoError::Malformed)?;
        if table
            .chunks_exact(width)
            .any(|bytes| bytes.iter().all(|&byte| byte == 0))
        {
            return Err(PhotoError::Malformed);
        }
        present[index] = true;
        data = &data[1 + width * 64..];
    }
    Ok(())
}

fn huffman_tables(
    mut data: &[u8],
    tables: &mut [[Option<Huffman>; 4]; 2],
) -> Result<(), PhotoError> {
    if data.is_empty() {
        return Err(PhotoError::Malformed);
    }
    while !data.is_empty() {
        let class = usize::from(data[0] >> 4);
        let index = usize::from(data[0] & 15);
        if class > 1 || index > 3 {
            return Err(PhotoError::Malformed);
        }
        let counts: &[u8; 16] = data
            .get(1..17)
            .ok_or(PhotoError::Malformed)?
            .try_into()
            .unwrap();
        let size = counts
            .iter()
            .map(|&count| usize::from(count))
            .sum::<usize>();
        let symbols = data.get(17..17 + size).ok_or(PhotoError::Malformed)?;
        tables[class][index] = Some(Huffman::new(counts, symbols)?);
        data = &data[17 + size..];
    }
    Ok(())
}

fn parse(source: &[u8]) -> Result<(Dimensions, u8, usize, Vec<u8>), PhotoError> {
    let mut clean = Vec::new();
    clean
        .try_reserve_exact(source.len())
        .map_err(|_| PhotoError::Budget)?;
    clean.extend_from_slice(b"\xff\xd8");
    let mut at = 2;
    let mut frame: Option<Frame> = None;
    let mut orientation = None;
    let mut metadata = 0usize;
    let mut scan_count = 0usize;
    let mut restart_interval = 0usize;
    let mut quant = [false; 4];
    let mut huffman: [[Option<Huffman>; 4]; 2] =
        std::array::from_fn(|_| std::array::from_fn(|_| None));
    let mut adobe = false;
    let mut jfif = false;
    while at < source.len() {
        let start = at;
        if source[at] != 0xff {
            return Err(PhotoError::Malformed);
        }
        while source.get(at) == Some(&0xff) {
            at += 1;
        }
        let marker = *source.get(at).ok_or(PhotoError::Malformed)?;
        at += 1;
        if marker == 0xd9 {
            let frame = frame.ok_or(PhotoError::Malformed)?;
            if at != source.len()
                || scan_count == 0
                || frame
                    .components
                    .iter()
                    .any(|component| component.levels.contains(&-1))
            {
                return Err(PhotoError::Malformed);
            }
            clean.extend_from_slice(&source[start..at]);
            return Ok((
                frame.dimensions,
                orientation.unwrap_or(1),
                frame.components.len(),
                clean,
            ));
        }
        if !matches!(
            marker,
            0xc0 | 0xc2 | 0xc4 | 0xdb | 0xdd | 0xda | 0xe0..=0xef | 0xfe
        ) {
            return Err(PhotoError::Unsupported);
        }
        let length = usize::from(u16::from_be_bytes(
            source
                .get(at..at + 2)
                .ok_or(PhotoError::Malformed)?
                .try_into()
                .unwrap(),
        ));
        if length < 2 {
            return Err(PhotoError::Malformed);
        }
        let end = at + length;
        let data = source.get(at + 2..end).ok_or(PhotoError::Malformed)?;
        at = end;
        if matches!(marker, 0xe0..=0xef | 0xfe) {
            metadata = metadata
                .checked_add(end - start)
                .ok_or(PhotoError::Metadata)?;
            if metadata > MAX_METADATA {
                return Err(PhotoError::Metadata);
            }
        }
        let keep = match marker {
            0xc0 | 0xc2 => {
                if frame.is_some() {
                    return Err(PhotoError::Malformed);
                }
                frame = Some(Frame::parse(data, marker == 0xc2, source.len())?);
                true
            }
            0xc4 => {
                huffman_tables(data, &mut huffman)?;
                true
            }
            0xdb => {
                quant_tables(data, &mut quant)?;
                true
            }
            0xdd => {
                if data.len() != 2 {
                    return Err(PhotoError::Malformed);
                }
                restart_interval = usize::from(u16::from_be_bytes(data.try_into().unwrap()));
                true
            }
            0xda => {
                scan_count += 1;
                if scan_count > 32 {
                    return Err(PhotoError::Unsupported);
                }
                let current = frame.as_mut().ok_or(PhotoError::Malformed)?;
                let scan = Scan::parse(data, current, &quant, &huffman)?;
                at = scan_end(source, at)?;
                scan.validate(&source[end..at], current, &huffman, restart_interval)?;
                true
            }
            0xe0 if data.starts_with(b"JFIF\0") => {
                if jfif
                    || data.len() < 14
                    || data.len() != 14 + 3 * usize::from(data[12]) * usize::from(data[13])
                {
                    return Err(PhotoError::Metadata);
                }
                jfif = true;
                // The reader needs only the color interpretation marker. It does
                // not consume the actual embedded thumbnail or source metadata.
                clean.extend_from_slice(
                    b"\xff\xe0\x00\x10JFIF\0\x01\x01\x00\x00\x01\x00\x01\x00\x00",
                );
                false
            }
            0xe1 if data.starts_with(b"Exif") => {
                if !data.starts_with(b"Exif\0\0") || orientation.is_some() {
                    return Err(PhotoError::Metadata);
                }
                orientation = Some(orientation_from_tiff(&data[6..])?);
                false
            }
            0xe2 if data.starts_with(b"MPF\0") => return Err(PhotoError::Unsupported),
            0xee if data.starts_with(b"Adobe") => {
                if adobe || data.len() != 12 || data[11] > 2 {
                    return Err(PhotoError::Metadata);
                }
                adobe = true;
                true
            }
            _ => false,
        };
        if keep {
            clean.extend_from_slice(&source[start..at]);
        }
    }
    Err(PhotoError::Malformed)
}

pub(crate) fn decode(source: &[u8]) -> Result<(Dimensions, u8, Vec<u8>), PhotoError> {
    let (dimensions, orientation, channels, clean) = parse(source)?;
    let expected = (dimensions.area() * channels as u64) as usize;
    // The pinned decoder's output limit is supplementary to the workspace bound
    // calculated from the actual sampling factors before any coefficient allocation.
    let raw = {
        let mut decoder = Decoder::new(clean.as_slice());
        decoder.set_max_decoding_buffer_size(expected);
        decoder.read_info().map_err(|_| PhotoError::Decode)?;
        let info = decoder.info().ok_or(PhotoError::Decode)?;
        let expected_format = match channels {
            1 => PixelFormat::L8,
            3 => PixelFormat::RGB24,
            4 => PixelFormat::CMYK32,
            _ => return Err(PhotoError::Unsupported),
        };
        if u32::from(info.width) != dimensions.width
            || u32::from(info.height) != dimensions.height
            || info.pixel_format != expected_format
        {
            return Err(PhotoError::Dimensions);
        }
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| decoder.decode()))
            .map_err(|_| PhotoError::Decode)?
            .map_err(|_| PhotoError::Decode)?
    };
    if raw.len() != expected {
        return Err(PhotoError::Decode);
    }
    if orientation == 1 && channels == 3 {
        return Ok((dimensions, orientation, raw));
    }
    let mut rgb = buffer((dimensions.area() * 3) as usize)?;
    for (index, pixel) in raw.chunks_exact(channels).enumerate() {
        let x = index as u32 % dimensions.width;
        let y = index as u32 / dimensions.width;
        let at = oriented_index(dimensions, orientation, x, y);
        match channels {
            1 => rgb[at..at + 3].fill(pixel[0]),
            3 => rgb[at..at + 3].copy_from_slice(pixel),
            4 => {
                for channel in 0..3 {
                    rgb[at + channel] = half_up(
                        u64::from(255 - pixel[channel]) * u64::from(255 - pixel[3]),
                        255,
                    ) as u8;
                }
            }
            _ => return Err(PhotoError::Unsupported),
        }
    }
    Ok((dimensions, orientation, rgb))
}
