//! The fixed set of fonts, compiled in, and its order for a document.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};

use parley::fontique::{Blob, Collection, CollectionOptions};
use skrifa::instance::{LocationRef, Size};
use skrifa::raw::TableProvider;
use skrifa::string::StringId;
use skrifa::{FontRef, MetadataProvider, Tag};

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

/// What a file of the writer says about a face of the set, as the writing
/// library takes it from the face.
pub(crate) struct Facts {
    /// Its outlines are of the CFF kind, else of the TrueType kind.
    pub cff: bool,
    pub emoji: bool,
    /// The East Asian or the emoji file.
    pub kept: bool,
    pub flags: u32,
    pub italic_angle: f32,
    /// These three in thousandths of the size.
    pub ascent: f32,
    pub descent: f32,
    pub cap_height: f32,
    pub stem_width: f32,
}

/// Every face of the set by its PostScript name.
pub(crate) fn faces() -> &'static HashMap<String, Facts> {
    static FACES: OnceLock<HashMap<String, Facts>> = OnceLock::new();
    FACES.get_or_init(|| {
        FONT_FILES
            .iter()
            .flat_map(|&(file, data)| {
                (0..)
                    .map_while(move |index| FontRef::from_index(data, index).ok())
                    .filter_map(move |font| facts(file, &font))
            })
            .collect()
    })
}

fn facts(file: &str, font: &FontRef<'_>) -> Option<(String, Facts)> {
    let name = font
        .localized_strings(StringId::POSTSCRIPT_NAME)
        .english_or_first()?
        .to_string();
    let metrics = font.metrics(Size::unscaled(), LocationRef::default());
    let units = f32::from(metrics.units_per_em);
    let thousandths = |value: f32| value / units * 1000.0;
    let (ascent, descent) = font
        .os2()
        .map_or((metrics.ascent, metrics.descent), |table| {
            (
                f32::from(table.s_typo_ascender()),
                f32::from(table.s_typo_descender()),
            )
        });
    // Symbolic and small capitals, which the writing library sets for all.
    let mut flags = 1 << 2 | 1 << 17;
    flags |= u32::from(metrics.is_monospace);
    flags |= u32::from(name.contains("Serif")) << 1;
    flags |= u32::from(metrics.italic_angle != 0.0) << 6;
    let emoji = file.starts_with("NotoEmoji");
    let facts = Facts {
        cff: font.table_data(Tag::new(b"CFF ")).is_some(),
        emoji,
        kept: emoji || file.starts_with("NotoSansCJK"),
        flags,
        italic_angle: metrics.italic_angle,
        ascent: thousandths(ascent),
        descent: thousandths(descent),
        cap_height: thousandths(metrics.cap_height.unwrap_or(ascent)),
        stem_width: 10.0 + 0.244 * (font.attributes().weight.value() - 50.0),
    };
    Some((name, facts))
}

/// Whether a face of the set draws the character without a width of its own.
pub(crate) fn has_no_width_in_the_set(character: char) -> bool {
    static NONE: OnceLock<HashSet<char>> = OnceLock::new();
    NONE.get_or_init(|| {
        let mut none = HashSet::new();
        for &(_, data) in FONT_FILES {
            for font in (0..).map_while(|face| FontRef::from_index(data, face).ok()) {
                let widths = font.glyph_metrics(Size::unscaled(), LocationRef::default());
                for (character, glyph) in font.charmap().mappings() {
                    if widths.advance_width(glyph) == Some(0.0) {
                        none.extend(char::from_u32(character));
                    }
                }
            }
        }
        none
    })
    .contains(&character)
}

/// Whether the emoji file holds the character.
pub(crate) fn emoji_holds(character: char) -> bool {
    static EMOJI: OnceLock<Option<FontRef<'static>>> = OnceLock::new();
    EMOJI
        .get_or_init(|| {
            let (_, data) = FONT_FILES
                .iter()
                .find(|(file, _)| file.starts_with("NotoEmoji"))?;
            FontRef::from_index(data, 0).ok()
        })
        .as_ref()
        .is_some_and(|font| font.charmap().map(character).is_some())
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
