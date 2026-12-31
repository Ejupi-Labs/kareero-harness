//! What a person's text holds which cannot be written as it is.

use icu_properties::props::{Emoji, Script};
use icu_properties::{CodePointMapData, CodePointSetData};
use skrifa::MetadataProvider;

use crate::fonts::Face;
use crate::glyph_text::belongs_to_the_letter_before;
use crate::{
    Answer, Document, Limit, MOST_CHARACTERS, MOST_CHARACTERS_IN_A_LINE, MOST_LINES, Unwritable,
};

pub(crate) fn over_a_limit(document: &Document) -> Option<Limit> {
    if document.lines.len() > MOST_LINES {
        return Some(Limit::Lines);
    }
    let mut total = 0;
    for line in &document.lines {
        let count = line
            .text
            .chars()
            .take(MOST_CHARACTERS_IN_A_LINE + 1)
            .count();
        if count > MOST_CHARACTERS_IN_A_LINE {
            return Some(Limit::CharactersInALine);
        }
        total += count;
        if total > MOST_CHARACTERS {
            return Some(Limit::Characters);
        }
    }
    None
}

/// Signs which take effect without being drawn: soft hyphen, joiners and marks
/// of writing direction.
fn needs_no_glyph(character: char) -> bool {
    matches!(
        character,
        '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{2069}'
    )
}

/// Such a sign which stands for itself. A joiner or mark goes with its letter.
pub(crate) fn is_invisible_sign(character: char) -> bool {
    needs_no_glyph(character) && !belongs_to_the_letter_before(character)
}

/// Controls, line and paragraph separators, the byte order mark, the sign for a
/// removed object and two code points which are no characters. A library would
/// drop them or refuse the file. And the deprecated format characters U+206A to
/// U+206F, which draw nothing and which no file of the writer could be read
/// back with.
fn cannot_be_written(character: char) -> bool {
    character.is_control()
        || matches!(
            character,
            '\u{2028}' | '\u{2029}' | '\u{206a}'
                ..='\u{206f}' | '\u{feff}' | '\u{fffc}' | '\u{fffe}' | '\u{ffff}'
        )
}

fn is_variation_selector(character: char) -> bool {
    matches!(
        character,
        '\u{180b}'..='\u{180d}' | '\u{180f}' | '\u{fe00}'..='\u{fe0f}' | '\u{e0100}'..='\u{e01ef}'
    )
}

pub(crate) fn check(chain: &[Face], document: &Document) -> Option<Answer> {
    let faces: Vec<_> = chain.iter().filter_map(Face::font).collect();
    let charmaps: Vec<_> = faces.iter().map(|face| face.charmap()).collect();
    let scripts = CodePointMapData::<Script>::new();
    let emoji = CodePointSetData::new::<Emoji>();

    let mut characters = Vec::new();
    let mut forms = Vec::new();
    let mut chinese = Vec::new();
    for (line, entry) in document.lines.iter().enumerate() {
        let mut base: Option<char> = None;
        // The first character of the letter which the text has come to.
        let mut letter: Option<char> = None;
        for character in entry.text.chars() {
            if is_variation_selector(character) {
                let for_emoji = matches!(character, '\u{fe0e}' | '\u{fe0f}')
                    && base.is_some_and(|base| emoji.contains(base));
                // The font which is first to hold the character draws it.
                let has_form = base.is_some_and(|base| {
                    charmaps
                        .iter()
                        .find(|charmap| charmap.map(base).is_some())
                        .is_some_and(|charmap| charmap.map_variant(base, character).is_some())
                });
                if !for_emoji && !has_form {
                    note(
                        &mut forms,
                        line,
                        base.into_iter().chain([character]).collect(),
                    );
                }
                base = None;
                continue;
            }
            if !belongs_to_the_letter_before(character) {
                letter = Some(character);
            }
            // A Korean tone mark over an ASCII letter, also with other marks in
            // between, comes out as a letter of several glyphs, which no reading
            // of the file takes.
            let tone_over_ascii = matches!(character, '\u{302e}' | '\u{302f}')
                && letter.is_some_and(|letter| letter.is_ascii_alphanumeric());
            base = Some(character);
            if scripts.get(character) == Script::Han && chinese.last() != Some(&line) {
                chinese.push(line);
            }
            if cannot_be_written(character)
                || tone_over_ascii
                || !needs_no_glyph(character)
                    && !charmaps
                        .iter()
                        .any(|charmap| charmap.map(character).is_some())
            {
                note(&mut characters, line, character.to_string());
            }
        }
    }

    if !characters.is_empty() {
        Some(Answer::MissingCharacters(characters))
    } else if !forms.is_empty() {
        Some(Answer::MissingForms(forms))
    } else if document.regional_form.is_none() && !chinese.is_empty() {
        Some(Answer::RegionalFormNeeded(chinese))
    } else {
        None
    }
}

/// Name each thing once for each line.
pub(crate) fn note(found: &mut Vec<Unwritable>, line: usize, characters: String) {
    let entry = Unwritable { line, characters };
    if !found.contains(&entry) {
        found.push(entry);
    }
}
