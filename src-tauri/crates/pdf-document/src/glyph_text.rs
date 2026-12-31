//! Which characters each glyph of a piece of text carries.
//!
//! A reader which takes text from a PDF gets it from a map with one entry for
//! each glyph. The writing library gives every glyph of a letter the text of the
//! whole letter, which such a reader then repeats. So a letter which is not one
//! glyph for one character gets new glyphs, one for each character.

use crate::characters::is_invisible_sign;
use crate::private_font::{Part, PrivateFont, TooManyGlyphs};
use icu_properties::CodePointMapData;
use icu_properties::props::{GeneralCategory, GeneralCategoryGroup, Script};

/// A glyph, measured in points.
#[derive(Clone, Copy)]
pub(crate) struct PageGlyph {
    pub id: u32,
    pub advance: f32,
    pub x_offset: f32,
    /// Downwards.
    pub y_offset: f32,
}

/// The script of a text: of its first character which has one of its own.
pub(crate) fn script_of(text: &str) -> Option<Script> {
    let scripts = CodePointMapData::<Script>::new();
    text.chars()
        .map(|character| scripts.get(character))
        .find(|script| {
            !matches!(
                *script,
                Script::Common | Script::Inherited | Script::Unknown
            )
        })
}

fn is_joiner(character: char) -> bool {
    matches!(character, '\u{200c}' | '\u{200d}')
}

/// Whether a letter goes on: this character has no place of its own.
pub(crate) fn belongs_to_the_letter_before(character: char) -> bool {
    is_joiner(character)
        || GeneralCategoryGroup::Mark
            .contains(CodePointMapData::<GeneralCategory>::new().get(character))
}

/// The least width of a new glyph, in font units. Chrome's engine, asked for the
/// text of an area, gives no character whose glyph has no width.
const LEAST: u16 = 1;

/// Characters which take no width of their own when a letter is shared out.
/// pdf.js moves no further after a nonspacing mark, whatever its width, and
/// would see a gap, which it reads as a space.
fn takes_no_width(character: char) -> bool {
    is_joiner(character)
        || GeneralCategoryGroup::NonspacingMark
            .contains(CodePointMapData::<GeneralCategory>::new().get(character))
}

/// The width of each new glyph of a letter `width` font units wide. The visible
/// characters share it equally; the others get the least width, taken from the
/// first visible one. Together they are wider than the letter only when the
/// letter is narrower than one unit for each character.
pub(crate) fn share(text: &str, width: u16) -> Vec<u16> {
    let characters: Vec<char> = text.chars().collect();
    let visible = characters.iter().filter(|&&c| !takes_no_width(c)).count() as u16;
    let rest = width.saturating_sub((characters.len() as u16 - visible) * LEAST);
    let each = rest / visible.max(1);
    let mut widths: Vec<u16> = characters
        .iter()
        .map(|&c| if takes_no_width(c) { LEAST } else { each })
        .collect();
    // What does not share out evenly, or all of it, goes to one character.
    let one = characters
        .iter()
        .position(|&c| !takes_no_width(c))
        .unwrap_or(0);
    if let Some(one) = widths.get_mut(one) {
        *one += rest - each * visible;
    }
    widths.iter().map(|&width| width.max(LEAST)).collect()
}

/// The room of one letter: the widths of its new glyphs from left to right, and
/// how far it has to move to stand where it was shaped, in points.
pub(crate) struct Room {
    pub widths: Vec<u16>,
    pub moved_by: f32,
}

/// New glyphs for a letter: as many as it has characters, the first drawing the
/// whole letter, each as wide as `room` says. The answer is in the order on the
/// page, each with its text.
pub(crate) fn new_glyphs(
    text: &str,
    glyphs: &[PageGlyph],
    room: &Room,
    right_to_left: bool,
    size: f32,
    font: &mut PrivateFont,
) -> Result<Vec<(PageGlyph, String)>, TooManyGlyphs> {
    let scale = font.units_per_em() / size;
    let units = |points: f32| {
        (points * scale)
            .round()
            .clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16
    };
    let widths = &room.widths[..];
    let mut pen = room.moved_by;
    let parts: Vec<Part> = glyphs
        .iter()
        .map(|glyph| {
            let part = Part {
                glyph: glyph.id,
                x: units(pen + glyph.x_offset),
                y: units(-glyph.y_offset),
            };
            pen += glyph.advance;
            part
        })
        .collect();

    // The first glyph draws the letter. Right to left it stands last on the
    // page, after the others, so its parts move back by their widths.
    // So does an invisible sign, which is drawn with the glyph of a space and
    // takes next to no width: a reader would be led back over the space's width,
    // and poppler and Firefox then lose a space which follows.
    let own_width = right_to_left || widths.len() > 1 || text.chars().all(is_invisible_sign);
    let before: i32 = if right_to_left {
        widths.iter().skip(1).map(|&width| i32::from(width)).sum()
    } else {
        0
    };
    let moved: Vec<Part> = parts
        .iter()
        .map(|part| Part {
            x: (i32::from(part.x) - before).clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16,
            ..*part
        })
        .collect();
    let mut made = Vec::with_capacity(widths.len());
    for (place, (character, &advance)) in text.chars().zip(widths).enumerate() {
        let parts = if place == 0 {
            moved.clone()
        } else {
            Vec::new()
        };
        let id = font.glyph(parts, advance, character.to_string(), own_width)?;
        made.push((
            PageGlyph {
                id,
                advance: f32::from(advance) / scale,
                x_offset: 0.0,
                y_offset: 0.0,
            },
            character.to_string(),
        ));
    }
    if right_to_left {
        made.reverse();
    }
    Ok(made)
}
