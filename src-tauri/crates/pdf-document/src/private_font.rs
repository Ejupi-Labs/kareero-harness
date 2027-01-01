//! A copy of a font, kept only inside one file, with further glyphs: each draws
//! glyphs of the font as parts, or nothing, and can so carry one character of
//! its own in the file's map from glyphs to text. Outlines of another font can
//! be taken in as further parts.

use std::collections::HashMap;

use skrifa::{FontRef, MetadataProvider, Tag};
use write_fonts::FontBuilder;

/// One glyph of the font as a part of a new glyph, moved by font units.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Part {
    pub glyph: u32,
    pub x: i16,
    pub y: i16,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct NewGlyph {
    parts: Vec<Part>,
    advance: u16,
    text: String,
}

#[derive(Clone)]
enum Added {
    Made(NewGlyph),
    /// The outline of a glyph of another font, with its left edge. It is only
    /// ever a part.
    Borrowed {
        record: Vec<u8>,
        advance: u16,
    },
}

/// The tables which a copy keeps. The writing library does not use the others.
const KEPT: [&[u8; 4]; 11] = [
    b"head", b"hhea", b"hmtx", b"maxp", b"loca", b"glyf", b"name", b"post", b"OS/2", b"cvt ",
    b"fpgm",
];

/// The glyphs asked of one font.
pub(crate) struct PrivateFont {
    /// Glyphs of the font before any was added.
    original: u32,
    units_per_em: u16,
    advances: Vec<u16>,
    /// The text of each glyph of the font which carries one already.
    carried: HashMap<u32, String>,
    added: Vec<Added>,
    known: HashMap<NewGlyph, u32>,
    /// The glyph taken in for a glyph of another font, by that font.
    borrowed: HashMap<(u64, u32), u32>,
}

/// A font holds no more glyphs than its numbers can name.
#[derive(Debug)]
pub(crate) struct TooManyGlyphs;

impl PrivateFont {
    /// `None` for a font whose glyphs cannot be parts of others: one with
    /// outlines of another kind, or one which varies.
    pub fn new(data: &[u8], index: u32) -> Option<Self> {
        let font = FontRef::from_index(data, index).ok()?;
        for needed in [b"glyf", b"loca", b"hmtx", b"maxp", b"head", b"hhea"] {
            font.table_data(Tag::new(needed))?;
        }
        if !font.axes().is_empty() {
            return None;
        }
        let maxp = font.table_data(Tag::new(b"maxp"))?;
        let original = u32::from(read_u16(maxp.as_bytes(), 4)?);
        let hmtx = font.table_data(Tag::new(b"hmtx"))?;
        let hhea = font.table_data(Tag::new(b"hhea"))?;
        let metrics = usize::from(read_u16(hhea.as_bytes(), 34)?);
        let mut advances = Vec::with_capacity(original as usize);
        for glyph in 0..original as usize {
            let at = glyph.min(metrics.checked_sub(1)?) * 4;
            advances.push(read_u16(hmtx.as_bytes(), at)?);
        }
        let head = font.table_data(Tag::new(b"head"))?;
        Some(Self {
            original,
            units_per_em: read_u16(head.as_bytes(), 18)?,
            advances,
            carried: HashMap::new(),
            added: Vec::new(),
            known: HashMap::new(),
            borrowed: HashMap::new(),
        })
    }

    pub fn units_per_em(&self) -> f32 {
        f32::from(self.units_per_em)
    }

    /// The glyph which draws `parts`, is `advance` wide and carries `text`. The
    /// glyph of the font itself serves when it is that already.
    /// `own_width` says that the advance has to be the one of the font, so that
    /// the glyph can stand in one string with its neighbours.
    pub fn glyph(
        &mut self,
        parts: Vec<Part>,
        advance: u16,
        text: String,
        own_width: bool,
    ) -> Result<u32, TooManyGlyphs> {
        if let [Part { glyph, x: 0, y: 0 }] = parts[..]
            && (!own_width || self.advances.get(glyph as usize) == Some(&advance))
            && *self.carried.entry(glyph).or_insert_with(|| text.clone()) == text
        {
            return Ok(glyph);
        }
        let new = NewGlyph {
            parts,
            advance,
            text,
        };
        if let Some(&glyph) = self.known.get(&new) {
            return Ok(glyph);
        }
        let glyph = self.add(Added::Made(new.clone()))?;
        self.known.insert(new, glyph);
        Ok(glyph)
    }

    fn add(&mut self, added: Added) -> Result<u32, TooManyGlyphs> {
        let glyph = self.original + self.added.len() as u32;
        if glyph >= u32::from(u16::MAX) {
            return Err(TooManyGlyphs);
        }
        self.added.push(added);
        Ok(glyph)
    }

    /// Take in a glyph of another font, named by `font`, and answer its number
    /// here. `None` when the two fonts do not measure alike or the glyph cannot
    /// be read.
    pub fn borrow(
        &mut self,
        font: u64,
        data: &[u8],
        index: u32,
        glyph: u32,
    ) -> Result<Option<u32>, TooManyGlyphs> {
        self.borrow_part(font, data, index, glyph, 0)
    }

    fn borrow_part(
        &mut self,
        font: u64,
        data: &[u8],
        index: u32,
        glyph: u32,
        depth: u8,
    ) -> Result<Option<u32>, TooManyGlyphs> {
        if let Some(&here) = self.borrowed.get(&(font, glyph)) {
            return Ok(Some(here));
        }
        let Some((mut record, advance, units)) = outline(data, index, glyph) else {
            return Ok(None);
        };
        if units != self.units_per_em || depth > 4 {
            return Ok(None);
        }
        // An outline made of parts brings them with it.
        if read_u16(&record, 0).is_some_and(|contours| contours as i16 == -1) {
            let mut at = 10;
            loop {
                let (Some(flags), Some(part)) = (read_u16(&record, at), read_u16(&record, at + 2))
                else {
                    return Ok(None);
                };
                let Some(here) = self.borrow_part(font, data, index, u32::from(part), depth + 1)?
                else {
                    return Ok(None);
                };
                if write_u16(&mut record, at + 2, here as u16).is_none() {
                    return Ok(None);
                }
                at += 4 + if flags & 0x0001 != 0 { 4 } else { 2 };
                at += match flags {
                    flags if flags & 0x0008 != 0 => 2,
                    flags if flags & 0x0040 != 0 => 4,
                    flags if flags & 0x0080 != 0 => 8,
                    _ => 0,
                };
                if flags & 0x0020 == 0 {
                    break;
                }
            }
            // Instructions of the other font are left behind.
            record.truncate(at);
            let mut at = 10;
            while let Some(flags) = read_u16(&record, at) {
                let _ = write_u16(&mut record, at, flags & !0x0100);
                at += 4 + if flags & 0x0001 != 0 { 4 } else { 2 };
                at += match flags {
                    flags if flags & 0x0008 != 0 => 2,
                    flags if flags & 0x0040 != 0 => 4,
                    flags if flags & 0x0080 != 0 => 8,
                    _ => 0,
                };
            }
        }
        let here = self.add(Added::Borrowed { record, advance })?;
        self.borrowed.insert((font, glyph), here);
        Ok(Some(here))
    }

    /// The copy with its glyphs, or `None` when nothing was added.
    pub fn build(&self, data: &[u8], index: u32) -> Option<Result<Vec<u8>, &'static str>> {
        if self.added.is_empty() {
            return None;
        }
        Some(self.copy(data, index).ok_or("a font cannot be copied"))
    }

    fn copy(&self, data: &[u8], index: u32) -> Option<Vec<u8>> {
        let font = FontRef::from_index(data, index).ok()?;
        let table = |tag: &[u8; 4]| Some(font.table_data(Tag::new(tag))?.as_bytes().to_vec());

        let mut head = table(b"head")?;
        let mut hhea = table(b"hhea")?;
        let mut maxp = table(b"maxp")?;
        let old_loca = table(b"loca")?;
        let mut glyf = table(b"glyf")?;
        let long = read_u16(&head, 50)? == 1;
        let offset = |glyph: u32| -> Option<usize> {
            let at = glyph as usize;
            if long {
                Some(read_u32(&old_loca, at * 4)? as usize)
            } else {
                Some(usize::from(read_u16(&old_loca, at * 2)?) * 2)
            }
        };
        // Left, bottom, right and top of a glyph, `None` for one without outline.
        let bounds = |record: &[u8]| -> Option<Option<[i16; 4]>> {
            if record.is_empty() {
                return Some(None);
            }
            let value = |at: usize| Some(read_u16(record, at)? as i16);
            Some(Some([value(2)?, value(4)?, value(6)?, value(8)?]))
        };

        let mut loca = Vec::new();
        let mut all_bounds = Vec::new();
        for glyph in 0..self.original {
            let (start, end) = (offset(glyph)?, offset(glyph + 1)?);
            loca.push(start as u32);
            all_bounds.push(bounds(glyf.get(start..end.max(start))?)?);
        }
        loca.push(offset(self.original)? as u32);
        glyf.truncate(offset(self.original)?);
        let mut metrics_of_added = Vec::with_capacity(self.added.len());
        let mut most_parts = 0;
        for added in &self.added {
            let (record, advance) = match added {
                Added::Borrowed { record, advance } => {
                    let mut record = record.clone();
                    record.resize(record.len().next_multiple_of(4), 0);
                    (record, *advance)
                }
                Added::Made(new) => {
                    let mut parts = Vec::new();
                    let mut all: Option<[i16; 4]> = None;
                    for part in &new.parts {
                        let Some([left, bottom, right, top]) =
                            *all_bounds.get(part.glyph as usize)?
                        else {
                            continue;
                        };
                        let moved = [
                            left.saturating_add(part.x),
                            bottom.saturating_add(part.y),
                            right.saturating_add(part.x),
                            top.saturating_add(part.y),
                        ];
                        all = Some(all.map_or(moved, |all| {
                            [
                                all[0].min(moved[0]),
                                all[1].min(moved[1]),
                                all[2].max(moved[2]),
                                all[3].max(moved[3]),
                            ]
                        }));
                        parts.push(*part);
                    }
                    let mut record = Vec::new();
                    if let Some(all) = all {
                        record.extend((-1_i16).to_be_bytes());
                        for value in all {
                            record.extend(value.to_be_bytes());
                        }
                        for (place, part) in parts.iter().enumerate() {
                            // Offsets in two bytes each; further parts follow.
                            let more = if place + 1 < parts.len() { 0x20 } else { 0 };
                            record.extend((0x0003_u16 | more).to_be_bytes());
                            record.extend((part.glyph as u16).to_be_bytes());
                            record.extend(part.x.to_be_bytes());
                            record.extend(part.y.to_be_bytes());
                        }
                        record.resize(record.len().next_multiple_of(4), 0);
                    }
                    most_parts = most_parts.max(parts.len());
                    (record, new.advance)
                }
            };
            let own = bounds(&record)?;
            all_bounds.push(own);
            metrics_of_added.push((advance, own.map_or(0, |own| own[0])));
            glyf.extend(record);
            loca.push(glyf.len() as u32);
        }

        let old_hmtx = table(b"hmtx")?;
        let metrics = usize::from(read_u16(&hhea, 34)?);
        let mut hmtx = Vec::new();
        for glyph in 0..self.original as usize {
            hmtx.extend(self.advances[glyph].to_be_bytes());
            let left = if glyph < metrics {
                glyph * 4 + 2
            } else {
                metrics * 4 + (glyph - metrics) * 2
            };
            hmtx.extend(old_hmtx.get(left..left + 2)?);
        }
        for (advance, left) in metrics_of_added {
            hmtx.extend(advance.to_be_bytes());
            hmtx.extend(left.to_be_bytes());
        }

        let glyphs = (self.original as usize + self.added.len()) as u16;
        write_u16(&mut maxp, 4, glyphs)?;
        if maxp.len() >= 32 {
            write_u16(&mut maxp, 10, u16::MAX)?;
            write_u16(&mut maxp, 12, u16::MAX)?;
            let parts = read_u16(&maxp, 28)?.max(most_parts as u16);
            write_u16(&mut maxp, 28, parts)?;
            let depth = read_u16(&maxp, 30)?.max(5).saturating_add(1);
            write_u16(&mut maxp, 30, depth)?;
        }
        write_u16(&mut hhea, 34, glyphs)?;
        write_u16(&mut head, 50, 1)?;
        // Without glyph names: the new glyphs have none.
        let mut post = table(b"post")?;
        post.resize(32, 0);
        post[0..4].copy_from_slice(&0x0003_0000_u32.to_be_bytes());

        let loca: Vec<u8> = loca
            .iter()
            .flat_map(|offset| offset.to_be_bytes())
            .collect();
        let mut builder = FontBuilder::new();
        for tag in KEPT.iter().copied().chain([b"prep"]) {
            let made = match tag {
                b"head" => Some(head.clone()),
                b"hhea" => Some(hhea.clone()),
                b"hmtx" => Some(hmtx.clone()),
                b"maxp" => Some(maxp.clone()),
                b"loca" => Some(loca.clone()),
                b"glyf" => Some(glyf.clone()),
                b"post" => Some(post.clone()),
                _ => table(tag),
            };
            if let Some(made) = made {
                builder.add_raw(write_fonts::types::Tag::new(tag), made);
            }
        }
        Some(builder.build())
    }
}

/// The record of one glyph, its advance and the units of its font.
fn outline(data: &[u8], index: u32, glyph: u32) -> Option<(Vec<u8>, u16, u16)> {
    let font = FontRef::from_index(data, index).ok()?;
    if !font.axes().is_empty() {
        return None;
    }
    let table = |tag: &[u8; 4]| Some(font.table_data(Tag::new(tag))?.as_bytes());
    let head = table(b"head")?;
    let loca = table(b"loca")?;
    let at = glyph as usize;
    let (start, end) = if read_u16(head, 50)? == 1 {
        (
            read_u32(loca, at * 4)? as usize,
            read_u32(loca, at * 4 + 4)? as usize,
        )
    } else {
        (
            usize::from(read_u16(loca, at * 2)?) * 2,
            usize::from(read_u16(loca, at * 2 + 2)?) * 2,
        )
    };
    let record = table(b"glyf")?.get(start..end.max(start))?.to_vec();
    let metrics = usize::from(read_u16(table(b"hhea")?, 34)?);
    let advance = read_u16(table(b"hmtx")?, at.min(metrics.checked_sub(1)?) * 4)?;
    Some((record, advance, read_u16(head, 18)?))
}

fn read_u16(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

fn read_u32(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

fn write_u16(data: &mut [u8], at: usize, value: u16) -> Option<()> {
    data.get_mut(at..at + 2)?
        .copy_from_slice(&value.to_be_bytes());
    Some(())
}

#[cfg(test)]
mod tests {
    use super::{PrivateFont, TooManyGlyphs};

    #[test]
    fn a_full_font_takes_no_further_glyph() {
        let data = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fonts/NotoSans-Regular.ttf"
        ))
        .expect("a font of the set");
        let mut font = PrivateFont::new(&data, 0).expect("a copy");
        let full = (0..u32::from(u16::MAX)).find_map(|number| {
            let text = number.to_string();
            font.glyph(Vec::new(), 1, text, false)
                .err()
                .map(|error| (number, error))
        });
        let Some((added, TooManyGlyphs)) = full else {
            panic!("every glyph was taken");
        };
        assert_eq!(font.original + added, u32::from(u16::MAX));
    }
}
