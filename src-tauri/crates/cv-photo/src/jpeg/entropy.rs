//! Validate entropy coverage before handing the JPEG to the pinned pixel decoder.
//! jpeg-decoder 0.3.2 fills its bit buffer with zeros after a marker, so a present
//! EOI alone does not demonstrate that the declared blocks were actually encoded.
//! This pass tracks only coefficient presence, not pixel values or DCT arithmetic.

use super::Frame;
use crate::PhotoError;

pub(super) struct Huffman {
    first: [u32; 16],
    count: [u8; 16],
    offset: [usize; 16],
    values: Vec<u8>,
}

impl Huffman {
    pub(super) fn new(count: &[u8; 16], values: &[u8]) -> Result<Self, PhotoError> {
        if values.is_empty() || values.len() > 256 {
            return Err(PhotoError::Malformed);
        }
        let mut first = [0; 16];
        let mut offset = [0; 16];
        let mut code = 0u32;
        let mut start = 0usize;
        for (index, &number) in count.iter().enumerate() {
            first[index] = code;
            offset[index] = start;
            code += u32::from(number);
            start += usize::from(number);
            // No JPEG Huffman code may be all ones, which is reserved for padding.
            if code >= (1 << (index + 1)) {
                return Err(PhotoError::Malformed);
            }
            code <<= 1;
        }
        Ok(Self {
            first,
            count: *count,
            offset,
            values: values.to_vec(),
        })
    }

    fn symbol(&self, bits: &mut Bits<'_>) -> Result<u8, PhotoError> {
        let mut code = 0u32;
        for index in 0..16 {
            code = (code << 1) | bits.read(1)?;
            if let Some(position) = code.checked_sub(self.first[index])
                && position < u32::from(self.count[index])
            {
                return Ok(self.values[self.offset[index] + position as usize]);
            }
        }
        Err(PhotoError::Malformed)
    }
}

struct Bits<'a> {
    bytes: &'a [u8],
    at: usize,
    byte: u8,
    remaining: u8,
}

impl<'a> Bits<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            at: 0,
            byte: 0,
            remaining: 0,
        }
    }

    fn read(&mut self, n: u8) -> Result<u32, PhotoError> {
        let mut output = 0;
        for _ in 0..n {
            if self.remaining == 0 {
                self.byte = *self.bytes.get(self.at).ok_or(PhotoError::Malformed)?;
                self.at += 1;
                if self.byte == 0xff {
                    if self.bytes.get(self.at) != Some(&0) {
                        return Err(PhotoError::Malformed);
                    }
                    self.at += 1;
                }
                self.remaining = 8;
            }
            self.remaining -= 1;
            output = (output << 1) | u32::from((self.byte >> self.remaining) & 1);
        }
        Ok(output)
    }

    fn signed(&mut self, length: u8) -> Result<i32, PhotoError> {
        if length == 0 {
            return Ok(0);
        }
        let value = self.read(length)? as i32;
        let threshold = 1 << (length - 1);
        Ok(if value < threshold {
            value - ((1 << length) - 1)
        } else {
            value
        })
    }

    fn align(&mut self) -> Result<(), PhotoError> {
        let padding = (1u16 << self.remaining) - 1;
        if u16::from(self.byte) & padding != padding {
            return Err(PhotoError::Malformed);
        }
        self.remaining = 0;
        Ok(())
    }

    fn restart(&mut self, index: usize) -> Result<(), PhotoError> {
        self.align()?;
        let start = self.at;
        while self.bytes.get(self.at) == Some(&0xff) {
            self.at += 1;
        }
        if self.at == start || self.bytes.get(self.at) != Some(&(0xd0 + index as u8)) {
            return Err(PhotoError::Malformed);
        }
        self.at += 1;
        Ok(())
    }

    fn finish(mut self) -> Result<(), PhotoError> {
        self.align()?;
        if self.at != self.bytes.len() {
            return Err(PhotoError::Malformed);
        }
        Ok(())
    }
}

struct ScanComponent {
    index: usize,
    dc: usize,
    ac: usize,
}

pub(super) struct Scan {
    components: Vec<ScanComponent>,
    first: usize,
    last: usize,
    high: u8,
    low: u8,
}

impl Scan {
    pub(super) fn parse(
        data: &[u8],
        frame: &mut Frame,
        quant: &[bool; 4],
        huffman: &[[Option<Huffman>; 4]; 2],
    ) -> Result<Self, PhotoError> {
        let count = usize::from(*data.first().ok_or(PhotoError::Malformed)?);
        if !(1..=frame.components.len()).contains(&count) || data.len() != 4 + 2 * count {
            return Err(PhotoError::Malformed);
        }
        let first = usize::from(data[1 + 2 * count]);
        let last = usize::from(data[2 + 2 * count]);
        let high = data[3 + 2 * count] >> 4;
        let low = data[3 + 2 * count] & 15;
        if !frame.progressive && (first != 0 || last != 63 || high != 0 || low != 0) {
            return Err(PhotoError::Malformed);
        }
        if frame.progressive
            && (first > last
                || last > 63
                || (first == 0 && last != 0)
                || (first != 0 && count != 1)
                || low > 7
                || high > 13
                || (high != 0 && high != low + 1))
        {
            return Err(PhotoError::Malformed);
        }
        let mut components: Vec<ScanComponent> = Vec::with_capacity(count);
        let mut blocks_per_mcu = 0;
        for entry in data[1..1 + 2 * count].chunks_exact(2) {
            let index = frame
                .components
                .iter()
                .position(|component| component.id == entry[0])
                .ok_or(PhotoError::Malformed)?;
            let dc = usize::from(entry[1] >> 4);
            let ac = usize::from(entry[1] & 15);
            let limit = if frame.progressive { 3 } else { 1 };
            if dc > limit
                || ac > limit
                || components
                    .last()
                    .is_some_and(|component| component.index >= index)
            {
                return Err(PhotoError::Malformed);
            }
            if first == 0 && high == 0 && huffman[0][dc].is_none() {
                return Err(PhotoError::Malformed);
            }
            if (first != 0 || !frame.progressive) && huffman[1][ac].is_none() {
                return Err(PhotoError::Malformed);
            }
            let component = &mut frame.components[index];
            // The pinned reader's non-interleaved traversal clips padded blocks at
            // the full image sides. Refuse sampling geometries for which that does
            // not coincide with the component's real entropy grid.
            if count == 1
                && (component.scan_width
                    != component
                        .block_width
                        .min((frame.dimensions.width as usize).div_ceil(8))
                    || component.scan_height
                        != component
                            .block_height
                            .min((frame.dimensions.height as usize).div_ceil(8)))
            {
                return Err(PhotoError::Unsupported);
            }
            if !quant[component.quant] || (first > 0 && component.levels[0] == -1) {
                return Err(PhotoError::Malformed);
            }
            for level in &mut component.levels[first..=last] {
                if (high == 0 && *level != -1) || (high != 0 && *level != high as i8) {
                    return Err(PhotoError::Malformed);
                }
                *level = low as i8;
            }
            blocks_per_mcu += component.h * component.v;
            components.push(ScanComponent { index, dc, ac });
        }
        if count > 1 && blocks_per_mcu > 10 {
            return Err(PhotoError::Unsupported);
        }
        Ok(Self {
            components,
            first,
            last,
            high,
            low,
        })
    }

    pub(super) fn validate(
        &self,
        bytes: &[u8],
        frame: &mut Frame,
        huffman: &[[Option<Huffman>; 4]; 2],
        restart_interval: usize,
    ) -> Result<(), PhotoError> {
        let mut bits = Bits::new(bytes);
        let mut eob_run = 0u32;
        let interleaved = self.components.len() > 1;
        let (width, height) = if interleaved {
            (frame.mcu_width, frame.mcu_height)
        } else {
            let component = &frame.components[self.components[0].index];
            (component.scan_width, component.scan_height)
        };
        let progressive = frame.progressive;
        let mut restart_index = 0;
        let mut dc_predictors = [0i32; 4];
        for y in 0..height {
            for x in 0..width {
                let mcu = y * width + x;
                if restart_interval != 0 && mcu != 0 && mcu % restart_interval == 0 {
                    if eob_run != 0 {
                        return Err(PhotoError::Malformed);
                    }
                    bits.restart(restart_index)?;
                    dc_predictors = [0; 4];
                    restart_index = (restart_index + 1) % 8;
                }
                for spec in &self.components {
                    let component = &mut frame.components[spec.index];
                    let (h, v) = if interleaved {
                        (component.h, component.v)
                    } else {
                        (1, 1)
                    };
                    let dc = huffman[0][spec.dc].as_ref();
                    let ac = huffman[1][spec.ac].as_ref();
                    for block_y in 0..v {
                        for block_x in 0..h {
                            if self.first == 0 {
                                if self.high == 0 {
                                    let length =
                                        dc.ok_or(PhotoError::Malformed)?.symbol(&mut bits)?;
                                    if length > 11 {
                                        return Err(PhotoError::Malformed);
                                    }
                                    // For 8-bit sequential/progressive DCT data the DC
                                    // coefficient is signed 11-bit. The pinned pixel
                                    // decoder wraps malicious predictor additions.
                                    let predictor = &mut dc_predictors[spec.index];
                                    *predictor += bits.signed(length)?;
                                    let coefficient = *predictor * (1 << self.low);
                                    if !(-1024..=1023).contains(&coefficient) {
                                        return Err(PhotoError::Malformed);
                                    }
                                } else {
                                    bits.read(1)?;
                                }
                            }
                            if !progressive {
                                baseline_ac(&mut bits, ac.ok_or(PhotoError::Malformed)?)?;
                            } else if self.first != 0 {
                                let index =
                                    (y * v + block_y) * component.block_width + x * h + block_x;
                                let mask = &mut component.nonzero[index];
                                if self.high == 0 {
                                    self.ac_first(
                                        &mut bits,
                                        ac.ok_or(PhotoError::Malformed)?,
                                        mask,
                                        &mut eob_run,
                                    )?;
                                } else {
                                    self.ac_refine(
                                        &mut bits,
                                        ac.ok_or(PhotoError::Malformed)?,
                                        mask,
                                        &mut eob_run,
                                    )?;
                                }
                            }
                        }
                    }
                }
            }
        }
        if eob_run != 0 {
            return Err(PhotoError::Malformed);
        }
        bits.finish()
    }

    fn ac_first(
        &self,
        bits: &mut Bits<'_>,
        table: &Huffman,
        mask: &mut u64,
        eob_run: &mut u32,
    ) -> Result<(), PhotoError> {
        if *eob_run != 0 {
            *eob_run -= 1;
            return Ok(());
        }
        let mut position = self.first;
        while position <= self.last {
            let symbol = table.symbol(bits)?;
            let run = symbol >> 4;
            let length = symbol & 15;
            if length == 0 {
                if run == 15 {
                    position += 16;
                    if position > self.last + 1 {
                        return Err(PhotoError::Malformed);
                    }
                    continue;
                }
                *eob_run = (1 << run) + bits.read(run)? - 1;
                return Ok(());
            }
            position += usize::from(run);
            if length > 10 || position > self.last {
                return Err(PhotoError::Malformed);
            }
            let coefficient = bits.signed(length)? * (1 << self.low);
            if !(-1023..=1023).contains(&coefficient) {
                return Err(PhotoError::Malformed);
            }
            *mask |= 1u64 << position;
            position += 1;
        }
        Ok(())
    }

    fn ac_refine(
        &self,
        bits: &mut Bits<'_>,
        table: &Huffman,
        mask: &mut u64,
        eob_run: &mut u32,
    ) -> Result<(), PhotoError> {
        let mut position = self.first;
        if *eob_run == 0 {
            while position <= self.last {
                let symbol = table.symbol(bits)?;
                let run = symbol >> 4;
                let size = symbol & 15;
                if size > 1 {
                    return Err(PhotoError::Malformed);
                }
                if size == 0 && run != 15 {
                    *eob_run = (1 << run) + bits.read(run)?;
                    break;
                }
                if size == 1 {
                    bits.read(1)?;
                } // sign of the newly nonzero coefficient
                let mut zeros = usize::from(run) + usize::from(size == 0);
                while position <= self.last {
                    if *mask & (1u64 << position) != 0 {
                        bits.read(1)?;
                    } else if zeros == 0 {
                        break;
                    } else {
                        zeros -= 1;
                    }
                    position += 1;
                    if size == 0 && zeros == 0 {
                        break;
                    }
                }
                if zeros != 0 || (size == 1 && position > self.last) {
                    return Err(PhotoError::Malformed);
                }
                if size == 1 {
                    *mask |= 1u64 << position;
                    position += 1;
                }
            }
        }
        if *eob_run != 0 {
            while position <= self.last {
                if *mask & (1u64 << position) != 0 {
                    bits.read(1)?;
                }
                position += 1;
            }
            *eob_run -= 1;
        }
        Ok(())
    }
}

fn baseline_ac(bits: &mut Bits<'_>, table: &Huffman) -> Result<(), PhotoError> {
    let mut position = 1usize;
    while position <= 63 {
        let symbol = table.symbol(bits)?;
        let run = symbol >> 4;
        let size = symbol & 15;
        match (run, size) {
            (0, 0) => return Ok(()),
            (15, 0) => {
                position += 16;
                if position > 64 {
                    return Err(PhotoError::Malformed);
                }
            }
            (_, 1..=10) => {
                position += usize::from(run);
                if position > 63 {
                    return Err(PhotoError::Malformed);
                }
                bits.read(size)?;
                position += 1;
            }
            _ => return Err(PhotoError::Malformed),
        }
    }
    Ok(())
}
