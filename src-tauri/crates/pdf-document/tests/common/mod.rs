//! The font set, shared by the tests of one program.

use std::sync::OnceLock;

use pdf_document::FontSet;

pub fn fonts() -> &'static FontSet {
    static FONTS: OnceLock<FontSet> = OnceLock::new();
    FONTS.get_or_init(FontSet::new)
}
