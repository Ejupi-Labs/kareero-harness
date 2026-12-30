//! The font set for the tests, from the folder named by `KAREERO_PDF_FONTS`.
//! `fonts/sources.json` names the files. They are not committed yet.

use std::path::PathBuf;
use std::sync::OnceLock;

use pdf_document::FontSet;

pub fn font_folder() -> PathBuf {
    std::env::var_os("KAREERO_PDF_FONTS")
        .expect("set KAREERO_PDF_FONTS to the folder with the files of fonts/sources.json")
        .into()
}

pub fn fonts() -> &'static FontSet {
    static FONTS: OnceLock<FontSet> = OnceLock::new();
    FONTS.get_or_init(|| FontSet::load(&font_folder()).expect("the font set loads"))
}
