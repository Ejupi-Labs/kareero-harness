//! The fixed set of fonts, compiled in, and its order for a document.

use std::collections::HashMap;
use std::sync::Arc;

use parley::fontique::{Blob, Collection, CollectionOptions};
use skrifa::FontRef;

use crate::{Document, RegionalForm};

include!(concat!(env!("OUT_DIR"), "/font_files.rs"));

/// The East Asian and the emoji file. They stay as the writing library writes
/// them, so two characters can share one of their glyphs.
pub(crate) fn kept_as_they_are() -> impl Iterator<Item = &'static [u8]> {
    FONT_FILES
        .iter()
        .filter(|(file, _)| file.starts_with("NotoSansCJK") || file.starts_with("NotoEmoji"))
        .map(|(_, data)| *data)
}

/// Families every document can fall back on, after Noto Sans and the family of
/// its own script. The everyday scripts come first, in this order.
const EVERYDAY: [&str; 21] = [
    "Arabic",
    "Hebrew",
    "Armenian",
    "Georgian",
    "Ethiopic",
    "Devanagari",
    "Bengali",
    "Gurmukhi",
    "Gujarati",
    "Oriya",
    "Tamil",
    "Telugu",
    "Kannada",
    "Malayalam",
    "Sinhala",
    "Thai",
    "Lao",
    "Khmer",
    "Myanmar",
    "Thaana",
    "Tibetan",
];

#[derive(Clone)]
pub(crate) struct Face {
    pub name: String,
    data: Blob<u8>,
    index: u32,
}

impl Face {
    /// The regular face of the family, for asking which characters it holds.
    pub fn font(&self) -> Option<FontRef<'_>> {
        FontRef::from_index(self.data.data(), self.index).ok()
    }
}

pub struct FontSet {
    pub(crate) collection: Collection,
    /// Keyed by the file name before the hyphen; the East Asian file by form.
    families: HashMap<String, Face>,
}

impl Default for FontSet {
    fn default() -> Self {
        Self::new()
    }
}

impl FontSet {
    /// Every file of `fonts/sources.json`, from the program itself. No file is
    /// read and no font of the computer is used.
    pub fn new() -> Self {
        let mut collection = Collection::new(CollectionOptions {
            shared: false,
            system_fonts: false,
        });
        let mut families = HashMap::new();
        for &(file, data) in FONT_FILES {
            let data = Blob::new(Arc::new(data));
            let regular = !file.contains("-Bold.");
            for (family, faces) in collection.register_fonts(data.clone(), None) {
                let Some(name) = collection.family_name(family).map(str::to_string) else {
                    continue;
                };
                let key = if file.starts_with("NotoSansCJK") {
                    // The file also holds a monospaced family for each region.
                    if name.contains("Mono") {
                        continue;
                    }
                    format!("CJK {}", name.rsplit(' ').next().unwrap_or_default())
                } else {
                    file.split('-').next().unwrap_or(file).to_string()
                };
                if let (true, Some(face)) = (regular, faces.first()) {
                    families.insert(
                        key,
                        Face {
                            name,
                            data: data.clone(),
                            index: face.index(),
                        },
                    );
                }
            }
        }
        Self {
            collection,
            families,
        }
    }

    /// The families of a document in the order in which a character is looked up.
    pub(crate) fn chain(&self, document: &Document) -> Vec<Face> {
        let mut parts = document.language.split('-');
        let language = parts.next().unwrap_or_default().to_ascii_lowercase();
        let written = parts
            .find(|part| part.len() == 4)
            .map(str::to_ascii_lowercase);
        let form = document.regional_form;
        let east_asian_first = RegionalForm::from_language(&document.language).is_some();
        let east_asian = format!(
            "CJK {}",
            match form.unwrap_or(RegionalForm::Japanese) {
                RegionalForm::Japanese => "JP",
                RegionalForm::Korean => "KR",
                RegionalForm::Simplified => "SC",
                RegionalForm::Taiwan => "TC",
                RegionalForm::HongKong => "HK",
            }
        );

        let mut keys = Vec::new();
        if east_asian_first {
            keys.push(east_asian.clone());
        }
        keys.push("NotoSans".into());
        if let Some(script) = own_script(&language, written.as_deref()) {
            keys.push(family_of(script));
        }
        keys.extend(EVERYDAY.map(family_of));
        let mut others: Vec<&String> = self
            .families
            .keys()
            .filter(|key| {
                !key.starts_with("CJK ")
                    && !key.starts_with("NotoSansSymbols")
                    && !matches!(key.as_str(), "NotoSansMath" | "NotoEmoji")
            })
            .collect();
        others.sort();
        keys.extend(others.into_iter().cloned());
        keys.extend(
            [
                "NotoSansSymbols",
                "NotoSansSymbols2",
                "NotoSansMath",
                "NotoEmoji",
            ]
            .map(String::from),
        );
        keys.push(east_asian);

        let mut chain: Vec<Face> = Vec::new();
        for key in keys {
            if let Some(face) = self.families.get(&key)
                && chain.iter().all(|taken| taken.name != face.name)
            {
                chain.push(face.clone());
            }
        }
        chain
    }
}

fn family_of(script: &str) -> String {
    match script {
        "Tibetan" => "NotoSerifTibetan".into(),
        _ => format!("NotoSans{script}"),
    }
}

/// The script a document is mostly written in, when it has a family of its own.
fn own_script(language: &str, written: Option<&str>) -> Option<&'static str> {
    if let Some(written) = written {
        return EVERYDAY.into_iter().find(|name| {
            let code = match *name {
                "Arabic" => "arab",
                "Hebrew" => "hebr",
                "Armenian" => "armn",
                "Georgian" => "geor",
                "Ethiopic" => "ethi",
                "Devanagari" => "deva",
                "Bengali" => "beng",
                "Gurmukhi" => "guru",
                "Gujarati" => "gujr",
                "Oriya" => "orya",
                "Tamil" => "taml",
                "Telugu" => "telu",
                "Kannada" => "knda",
                "Malayalam" => "mlym",
                "Sinhala" => "sinh",
                "Thai" => "thai",
                "Lao" => "laoo",
                "Khmer" => "khmr",
                "Myanmar" => "mymr",
                "Thaana" => "thaa",
                _ => "tibt",
            };
            code == written
        });
    }
    Some(match language {
        "ar" | "fa" | "ur" | "sd" | "ps" | "ug" | "ks" | "ckb" => "Arabic",
        "he" | "yi" => "Hebrew",
        "hy" => "Armenian",
        "ka" => "Georgian",
        "am" | "ti" => "Ethiopic",
        "hi" | "mr" | "ne" | "sa" | "kok" | "mai" | "doi" | "bho" => "Devanagari",
        "bn" | "as" => "Bengali",
        "pa" => "Gurmukhi",
        "gu" => "Gujarati",
        "or" => "Oriya",
        "ta" => "Tamil",
        "te" => "Telugu",
        "kn" => "Kannada",
        "ml" => "Malayalam",
        "si" => "Sinhala",
        "th" => "Thai",
        "lo" => "Lao",
        "km" => "Khmer",
        "my" => "Myanmar",
        "dv" => "Thaana",
        "bo" | "dz" => "Tibetan",
        _ => return None,
    })
}
