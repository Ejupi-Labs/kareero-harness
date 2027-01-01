//! Ordered lines in, the bytes of a tagged PDF out, and what such a file says.
//!
//! The PDF library writes the file; the crate says which characters each glyph
//! carries. See the contract
//! `specs/share-documents-as-pdf/contracts/write-pdf-pages.md`, and
//! `read-a-prepared-pdf.md` for reading a file back. The application does not
//! use the crate.

use std::panic::{AssertUnwindSafe, catch_unwind};

mod characters;
mod fonts;
mod glyph_text;
mod layout;
mod page_images;
mod pages;
mod pdf_syntax;
mod private_font;
mod read;
mod write;

pub use fonts::FontSet;
pub use page_images::{
    MOST_BYTES_IN_A_PAGE_IMAGE, MOST_BYTES_IN_ALL_PAGE_IMAGES, NoPageImages, page_images,
};
pub use read::{ReadLine, Reading, Refusal, read};

/// More than these is answered with [`Answer::TooLarge`].
pub const MOST_LINES: usize = 2_000;
pub const MOST_CHARACTERS: usize = 100_000;
pub const MOST_CHARACTERS_IN_A_LINE: usize = 10_000;
/// Characters drawn as one piece, such as a letter with its marks.
pub const MOST_CHARACTERS_IN_A_CLUSTER: usize = 64;
pub const MOST_PAGES: usize = 100;
pub const MOST_BYTES: usize = 1 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Title,
    Heading,
    Body,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    LeftToRight,
    RightToLeft,
}

/// The shapes of Chinese characters differ between these.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegionalForm {
    Japanese,
    Korean,
    Simplified,
    Taiwan,
    HongKong,
}

impl RegionalForm {
    /// The form a language tag asks for, or `None` when the tag does not say.
    pub fn from_language(tag: &str) -> Option<Self> {
        let mut parts = tag.split('-').map(str::to_ascii_lowercase);
        let language = parts.next()?;
        let (mut script, mut region) = (None, None);
        for part in parts {
            if part.len() == 4 && script.is_none() && region.is_none() {
                script = Some(part);
            } else if (part.len() == 2 || part.len() == 3) && region.is_none() {
                region = Some(part);
            }
        }
        match language.as_str() {
            "ja" => return Some(Self::Japanese),
            "ko" => return Some(Self::Korean),
            "zh" | "yue" => {}
            _ => return None,
        }
        let hong_kong = matches!(region.as_deref(), Some("hk" | "mo"));
        Some(match script.as_deref() {
            Some("hans") => Self::Simplified,
            Some("hant") if hong_kong => Self::HongKong,
            Some("hant") => Self::Taiwan,
            _ if language == "yue" || hong_kong => Self::HongKong,
            _ if region.as_deref() == Some("tw") => Self::Taiwan,
            _ => Self::Simplified,
        })
    }
}

#[derive(Clone, Debug)]
pub struct Line {
    pub style: Style,
    pub direction: Direction,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct Document {
    pub title: String,
    /// A language tag such as `it` or `zh-Hant-HK`.
    pub language: String,
    pub regional_form: Option<RegionalForm>,
    /// A letter keeps its paragraphs further apart than a CV does.
    pub letter: bool,
    pub lines: Vec<Line>,
}

/// Something of one line which cannot be written. `line` counts from zero.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unwritable {
    pub line: usize,
    /// A character, a character with its variation selector, or the letters
    /// which no one font holds together.
    pub characters: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    Lines,
    Characters,
    CharactersInALine,
    CharactersInACluster,
    Pages,
    Bytes,
    /// Glyphs of one font.
    Glyphs,
}

/// What became of a document which could be read.
#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    Written {
        bytes: Vec<u8>,
        pages: usize,
    },
    /// No font can show these.
    MissingCharacters(Vec<Unwritable>),
    /// No font has the exact form these variation selectors ask for.
    MissingForms(Vec<Unwritable>),
    /// These lines hold Chinese characters and no regional form was given.
    RegionalFormNeeded(Vec<usize>),
    TooLarge(Limit),
}

#[derive(Debug, PartialEq, Eq)]
pub enum WriteError {
    Language,
    Title,
    NoText,
    /// A library failed. Nothing was written.
    Library(String),
}

impl std::fmt::Display for WriteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Language => f.write_str("the language tag is not well formed"),
            Self::Title => f.write_str("the title is empty"),
            Self::NoText => f.write_str("there is no text"),
            Self::Library(message) => write!(f, "the PDF could not be written: {message}"),
        }
    }
}

impl std::error::Error for WriteError {}

/// Write a document, or say why it cannot be written as it is.
pub fn write(fonts: &FontSet, document: &Document) -> Result<Answer, WriteError> {
    let well_formed = |(index, part): (usize, &str)| {
        (1..=8).contains(&part.len())
            && part.bytes().all(|byte| byte.is_ascii_alphanumeric())
            && (index > 0 || part.len() >= 2 && part.bytes().all(|b| b.is_ascii_alphabetic()))
    };
    if document.language.len() > 64 || !document.language.split('-').enumerate().all(well_formed) {
        return Err(WriteError::Language);
    }
    if document.title.trim().is_empty() || document.title.chars().any(char::is_control) {
        return Err(WriteError::Title);
    }
    if let Some(limit) = characters::over_a_limit(document) {
        return Ok(Answer::TooLarge(limit));
    }
    if document
        .lines
        .iter()
        .all(|line| line.text.trim().is_empty())
    {
        return Err(WriteError::NoText);
    }
    // The libraries stop the thread on some inputs which nothing here foresees.
    catch_unwind(AssertUnwindSafe(|| answer(fonts, document))).unwrap_or_else(|panic| {
        let message = panic
            .downcast_ref::<&str>()
            .map(|message| message.to_string())
            .or_else(|| panic.downcast_ref::<String>().cloned())
            .unwrap_or_default();
        Err(WriteError::Library(message))
    })
}

fn answer(fonts: &FontSet, document: &Document) -> Result<Answer, WriteError> {
    let chain = fonts.chain(document);
    if let Some(answer) = characters::check(&chain, document) {
        return Ok(answer);
    }
    let paragraphs = match layout::lay_out(fonts, &chain, document)? {
        Ok(paragraphs) => paragraphs,
        Err(answer) => return Ok(answer),
    };
    let placed = pages::paginate(&paragraphs, document.letter);
    if placed.pages > MOST_PAGES {
        return Ok(Answer::TooLarge(Limit::Pages));
    }
    let bytes = write::pdf(document, &paragraphs, &placed)?;
    if bytes.len() > MOST_BYTES {
        return Ok(Answer::TooLarge(Limit::Bytes));
    }
    Ok(Answer::Written {
        bytes,
        pages: placed.pages,
    })
}

#[cfg(test)]
mod tests {
    use super::RegionalForm::{self, HongKong, Japanese, Korean, Simplified, Taiwan};

    #[test]
    fn language_tags_give_their_regional_form() {
        for (tag, form) in [
            ("zh-Hant-HK", Some(HongKong)),
            ("zh-Hant-MO", Some(HongKong)),
            ("zh-MO", Some(HongKong)),
            ("zh-HK", Some(HongKong)),
            ("zh-Hans-HK", Some(Simplified)),
            ("zh-TW", Some(Taiwan)),
            ("zh-Hant", Some(Taiwan)),
            ("zh", Some(Simplified)),
            ("zh-CN", Some(Simplified)),
            ("yue", Some(HongKong)),
            ("yue-Hans", Some(Simplified)),
            ("ja-JP", Some(Japanese)),
            ("ko", Some(Korean)),
            ("en-HK", None),
        ] {
            assert_eq!(RegionalForm::from_language(tag), form, "{tag}");
        }
    }
}
