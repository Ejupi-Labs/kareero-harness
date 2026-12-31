//! Which characters each glyph of a piece of text carries.
//!
//! A reader which takes text from a PDF gets it from a map with one entry for
//! each glyph. The writing library gives every glyph of a letter the text of the
//! whole letter, which such a reader then repeats. So a letter which is not one
//! glyph for one character gets new glyphs, one for each character.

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

/// Characters which take no width of their own when a letter is shared out.
/// pdf.js moves no further after a nonspacing mark, whatever its width, and
/// would see a gap, which it reads as a space.
fn takes_no_width(character: char) -> bool {
    is_joiner(character)
        || GeneralCategoryGroup::NonspacingMark
            .contains(CodePointMapData::<GeneralCategory>::new().get(character))
}

/// New glyphs for a letter: as many as it has characters, the first drawing the
/// whole letter. The answer is in the order on the page, each with its text.
pub(crate) fn new_glyphs(
    text: &str,
    glyphs: &[PageGlyph],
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
    let mut pen = 0.0;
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
    let width = (pen * scale).round().clamp(0.0, f32::from(u16::MAX)) as u32;

    let characters: Vec<char> = text.chars().collect();
    let visible = characters.iter().filter(|&&c| !takes_no_width(c)).count() as u32;
    let share = width / visible.max(1);
    let mut widths: Vec<u16> = characters
        .iter()
        .map(|&c| if takes_no_width(c) { 0 } else { share as u16 })
        .collect();
    // What does not share out evenly, or all of it, goes to one character.
    let one = characters
        .iter()
        .position(|&c| !takes_no_width(c))
        .unwrap_or(0);
    if let Some(one) = widths.get_mut(one) {
        *one += (width - share * visible) as u16;
    }

    // The first glyph draws the letter. Right to left it stands last on the
    // page, after the others, so its parts move back by their widths.
    let own_width = right_to_left || characters.len() > 1;
    let before: i32 = if right_to_left {
        widths[1..].iter().map(|&width| i32::from(width)).sum()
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
    let mut made = Vec::with_capacity(characters.len());
    for (place, (&character, &advance)) in characters.iter().zip(&widths).enumerate() {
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
