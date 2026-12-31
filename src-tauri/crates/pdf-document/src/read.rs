//! What a file of this writer says: every line with its style, the language and
//! the number of pages. Anything in the file which the writer does not write is
//! a refusal. See `specs/share-documents-as-pdf/contracts/read-a-prepared-pdf.md`.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::OnceLock;

use icu_normalizer::DecomposingNormalizer;
use icu_properties::props::DefaultIgnorableCodePoint;
use icu_properties::props::{
    BidiClass, BidiMirroringGlyph, GeneralCategory, GeneralCategoryGroup, Script,
};
use icu_properties::{CodePointMapData, CodePointSetData};
use parley_engine::{Analysis, AnalysisDataSources, AnalysisOptions, Analyzer, BaseDirection};
use skrifa::outline::OutlinePen;
use skrifa::raw::ps::cff::CffFontRef;
use skrifa::{FontRef, GlyphId, MetadataProvider, Tag};

use crate::fonts::{Facts, emoji_holds, faces, has_no_width_in_the_set, kept_as_they_are};
use crate::layout::{self, MARGIN, PAGE_HEIGHT, PAGE_WIDTH};
use crate::pdf_syntax::{self, Dict, Object, Parser, Value, Wrong, bytes_of_hex};
use crate::write::{LAST_LINE, OUTLINE};
use crate::{
    MOST_BYTES, MOST_CHARACTERS, MOST_CHARACTERS_IN_A_CLUSTER, MOST_CHARACTERS_IN_A_LINE,
    MOST_PAGES, Style,
};

/// The first bytes of every file of the writer.
const FIRST_BYTES: &[u8] = b"%PDF-1.7\n%\x80\x80\x80\x80\n\n";
const END: &[u8] = b"%%EOF\n";
/// A stream, and all of them together, decompressed.
const MOST_IN_A_STREAM: usize = 4 << 20;
const MOST_IN_ALL: usize = 16 << 20;
const MOST_GLYPHS: usize = 200_000;
/// The fonts of one file. The writer copies at most each file of its set.
const MOST_FONTS: usize = 256;
/// How far a visible glyph may reach outside the margins, as a part of its size:
/// a glyph which is kerned is drawn closer than its width says.
const BEYOND: f32 = 0.25;
// Where the glyphs of one printed line stand, all as parts of the size. What
// the writer does was measured over every pair of the signs of its fonts.
/// How far a glyph may start before the end of the one it follows: what a font
/// moves together when it kerns two letters.
const CLOSER: f32 = 0.25;
/// The same for the Armenian signs which hang over the letter before them.
const HANGING: f32 = 0.5;
/// The same for the Ethiopic letters which their font kerns far under the one
/// before them.
const KERNED_UNDER: f32 = 0.345;
/// How much of the width of a letter stays free before the next one.
const NARROWEST: f32 = 0.42;
/// How much room a space keeps at least. The narrowest of the set is 0.2.
const LEAST_ROOM: f32 = 0.19;
/// The widest gap a font leaves between two glyphs by kerning.
const WIDEST_GAP: f32 = 0.136;
/// The same after a letter which its mark makes wider than it stands.
const WIDEST_GAP_AFTER_A_MARK: f32 = 0.2;
/// How far the next line stands lower at least. Lines of the writer are at
/// least 1.3 of the size apart.
const NEXT_LINE: f32 = 1.0;
/// How far a glyph with a mark may stand above or below its line.
const OFF_THE_LINE: f32 = 0.65;
/// How far a line may stand from the margin it starts at, in points.
const AT_THE_MARGIN: f32 = 1.5;
/// How far a sum of widths and steps can miss a place, or a gap of the very
/// size which a rule allows, in points.
const ROUNDING: f32 = 0.001;
/// The widths which all fonts of a file state together.
const MOST_WIDTHS: usize = 200_000;
/// The largest step between glyphs, in thousandths of the size, and the largest
/// position of a text, in points, far beyond what the writer needs.
const LARGEST_PLACE: f64 = 10_000.0;

#[derive(Debug, PartialEq, Eq)]
pub struct Reading {
    pub title: String,
    pub language: String,
    pub pages: usize,
    /// In reading order. A line of white space only comes back empty.
    pub lines: Vec<ReadLine>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadLine {
    pub style: Style,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The file lacks the first bytes or the last line of this writer, or is
    /// larger than any file it writes. Nothing else of it was looked at.
    NotByThisWriter,
    /// Something in the file is not what the writer writes.
    Refused(&'static str),
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotByThisWriter => f.write_str("not made by this writer"),
            Self::Refused(reason) => write!(f, "the PDF is refused: {reason}"),
        }
    }
}

impl std::error::Error for Refusal {}

/// Read a finished file of the writer.
pub fn read(bytes: &[u8]) -> Result<Reading, Refusal> {
    if bytes.len() > MOST_BYTES
        || !bytes.starts_with(FIRST_BYTES)
        || !bytes.ends_with(&[END, LAST_LINE].concat())
    {
        return Err(Refusal::NotByThisWriter);
    }
    // Nothing here is meant to stop the thread; a library still could.
    catch_unwind(AssertUnwindSafe(|| reading(bytes)))
        .unwrap_or(Err("it cannot be read"))
        .map_err(Refusal::Refused)
}

/// The objects of the file, with what of them was used.
struct File<'a> {
    objects: Vec<Object<'a>>,
    used: Vec<bool>,
    decompressed: usize,
    /// The widths of all fonts read so far.
    widths: usize,
}

impl<'a> File<'a> {
    fn object(&mut self, reference: &Value) -> Result<&Object<'a>, Wrong> {
        let Value::Reference(number) = reference else {
            return Err("a reference is expected");
        };
        let at = number.checked_sub(1).ok_or("a reference leads nowhere")?;
        *self.used.get_mut(at).ok_or("a reference leads nowhere")? = true;
        self.objects.get(at).ok_or("a reference leads nowhere")
    }

    /// The dictionary `reference` leads to, without a stream.
    fn dict(&mut self, reference: &Value) -> Result<Dict, Wrong> {
        match self.object(reference)? {
            Object {
                value: Value::Dict(dict),
                stream: None,
            } => Ok(dict.clone()),
            _ => Err("a dictionary is expected"),
        }
    }

    fn array(&mut self, reference: &Value) -> Result<Vec<Value>, Wrong> {
        match self.object(reference)? {
            Object {
                value: Value::Array(array),
                stream: None,
            } => Ok(array.clone()),
            _ => Err("an array is expected"),
        }
    }

    /// The decompressed bytes of a stream, whose dictionary is the one the
    /// writer gives a stream of this kind.
    fn stream(&mut self, reference: &Value, kind: Kind) -> Result<Vec<u8>, Wrong> {
        let object = self.object(reference)?;
        let (Value::Dict(dict), Some(bytes)) = (&object.value, object.stream) else {
            return Err("a stream is expected");
        };
        let name = |name: &str| Value::Name(name.as_bytes().to_vec());
        let entries = match kind {
            Kind::Metadata => vec![("Type", name("Metadata")), ("Subtype", name("XML"))],
            Kind::Compressed => Vec::new(),
            Kind::Map => vec![("Type", name("CMap")), ("WMode", Value::Number(0.0))],
            Kind::Cff => vec![("Subtype", name("CIDFontType0C"))],
        };
        let compressed = !matches!(kind, Kind::Metadata);
        match dict.get(b"Filter".as_slice()) {
            None if !compressed => {}
            Some(filter) if compressed && is_name(filter, "FlateDecode") => {}
            _ => return Err("a stream has another filter"),
        }
        let same = dict.len() == entries.len() + 1 + usize::from(compressed)
            && entries
                .iter()
                .all(|(key, value)| dict.get(key.as_bytes()) == Some(value));
        if !same {
            return Err("a stream is described otherwise");
        }
        let data = if compressed {
            inflated(bytes)?
        } else {
            bytes.to_vec()
        };
        self.decompressed += data.len();
        if self.decompressed > MOST_IN_ALL {
            return Err("the streams are too large");
        }
        Ok(data)
    }
}

/// The kinds of streams of the writer, which differ in their dictionaries.
#[derive(Clone, Copy)]
enum Kind {
    /// The one stream which is not compressed.
    Metadata,
    /// A page, a set of glyphs or a program with TrueType outlines.
    Compressed,
    Map,
    Cff,
}

/// The bytes of a compressed stream, which ends where its compressed data ends.
/// They are decompressed into one buffer, so that a copy from before their start
/// is a fault, as it is to zlib and the programs which use it.
fn inflated(bytes: &[u8]) -> Result<Vec<u8>, Wrong> {
    use miniz_oxide::inflate::TINFLStatus;
    use miniz_oxide::inflate::core::{DecompressorOxide, decompress, inflate_flags};
    const WRONG: Wrong = "a stream cannot be decompressed";
    let flags = inflate_flags::TINFL_FLAG_PARSE_ZLIB_HEADER
        | inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF;
    let mut state = Box::<DecompressorOxide>::default();
    let mut data = vec![0_u8; (4 * bytes.len()).clamp(1 << 10, MOST_IN_A_STREAM)];
    let (mut rest, mut length) = (bytes, 0);
    loop {
        let (status, taken, written) = decompress(&mut state, rest, &mut data, length, flags);
        rest = rest.get(taken..).ok_or(WRONG)?;
        length += written;
        match status {
            TINFLStatus::Done if rest.is_empty() => {
                data.truncate(length);
                return Ok(data);
            }
            TINFLStatus::HasMoreOutput if data.len() < MOST_IN_A_STREAM => {
                data.resize((2 * data.len()).min(MOST_IN_A_STREAM), 0);
            }
            TINFLStatus::HasMoreOutput => return Err("a stream is too large"),
            _ => return Err(WRONG),
        }
    }
}

/// No entry but the named ones.
fn only(dict: &Dict, keys: &[&str]) -> Result<(), Wrong> {
    if dict
        .keys()
        .all(|key| keys.iter().any(|allowed| allowed.as_bytes() == key))
    {
        Ok(())
    } else {
        Err("an entry stands which the writer does not write")
    }
}

fn entry<'d>(dict: &'d Dict, key: &str) -> Result<&'d Value, Wrong> {
    dict.get(key.as_bytes()).ok_or("an entry is missing")
}

fn is_name(value: &Value, name: &str) -> bool {
    matches!(value, Value::Name(found) if found == name.as_bytes())
}

fn named(dict: &Dict, key: &str, name: &str) -> Result<(), Wrong> {
    if is_name(entry(dict, key)?, name) {
        Ok(())
    } else {
        Err("an entry is not what the writer writes")
    }
}

fn number(value: &Value) -> Result<f32, Wrong> {
    match value {
        Value::Number(number) | Value::Decimal(number) => Ok(*number as f32),
        _ => Err("a number is expected"),
    }
}

fn whole(value: &Value) -> Result<usize, Wrong> {
    match value {
        Value::Number(number) if *number >= 0.0 && *number < 1e9 => Ok(*number as usize),
        _ => Err("a whole number is expected"),
    }
}

fn items(value: &Value) -> Result<&[Value], Wrong> {
    match value {
        Value::Array(items) => Ok(items),
        _ => Err("an array is expected"),
    }
}

fn utf16(bytes: &[u8]) -> Result<String, Wrong> {
    if !bytes.len().is_multiple_of(2) {
        return Err("a text is cut");
    }
    let units = bytes.chunks_exact(2).map(|pair| {
        u16::from_be_bytes([
            pair.first().copied().unwrap_or(0),
            pair.get(1).copied().unwrap_or(0),
        ])
    });
    char::decode_utf16(units)
        .collect::<Result<String, _>>()
        .map_err(|_| "a text is not UTF-16")
}

/// A text string: UTF-16 after its mark, plain ASCII without one.
fn text(value: &Value) -> Result<String, Wrong> {
    let Value::Text(bytes) = value else {
        return Err("a text is expected");
    };
    if let Some(bytes) = bytes.strip_prefix(&[0xfe, 0xff]) {
        utf16(bytes)
    } else if bytes.is_ascii() {
        Ok(String::from_utf8_lossy(bytes).into_owned())
    } else {
        Err("a text has no known encoding")
    }
}

fn reading(bytes: &[u8]) -> Result<Reading, Wrong> {
    let tail = [END, LAST_LINE].concat();
    let (objects, trailer) = pdf_syntax::file(bytes, FIRST_BYTES, &tail)?;
    let mut file = File {
        used: vec![false; objects.len()],
        objects,
        decompressed: 0,
        widths: 0,
    };
    only(&trailer, &["Size", "Root", "Info", "ID"])?;
    if whole(entry(&trailer, "Size")?)? != file.objects.len() + 1 {
        return Err("the trailer states a wrong size");
    }
    let id = match items(entry(&trailer, "ID")?)? {
        [Value::Text(first), Value::Text(second)] if first == second && is_identifier(first) => {
            String::from_utf8_lossy(first).into_owned()
        }
        _ => return Err("the identifiers are not those of the writer"),
    };
    let information = file.dict(entry(&trailer, "Info")?)?;
    only(&information, &["Title"])?;
    let title = text(entry(&information, "Title")?)?;

    let catalog = file.dict(entry(&trailer, "Root")?)?;
    only(
        &catalog,
        &[
            "Type",
            "Pages",
            "Metadata",
            "Lang",
            "StructTreeRoot",
            "MarkInfo",
            "ViewerPreferences",
            "Outlines",
        ],
    )?;
    named(&catalog, "Type", "Catalog")?;
    let language = text(entry(&catalog, "Lang")?)?;
    let metadata_at = entry(&catalog, "Metadata")?;
    for (key, inside) in [
        ("MarkInfo", &[("Marked", true), ("Suspects", false)][..]),
        ("ViewerPreferences", &[("DisplayDocTitle", true)][..]),
    ] {
        let Value::Dict(dict) = entry(&catalog, key)? else {
            return Err("a dictionary is expected");
        };
        let same = dict.len() == inside.len()
            && inside
                .iter()
                .all(|&(name, value)| dict.get(name.as_bytes()) == Some(&Value::Bool(value)));
        if !same {
            return Err("a setting of the file is not that of the writer");
        }
    }
    let pages = pages(&mut file, entry(&catalog, "Pages")?)?;
    metadata(&mut file, metadata_at, &title, &language, pages.len(), &id)?;
    let elements = tags(
        &mut file,
        entry(&catalog, "StructTreeRoot")?,
        &pages,
        &language,
    )?;
    let lines = lines(&pages, &elements)?;
    outlines(
        &mut file,
        entry(&catalog, "Outlines")?,
        &pages,
        &lines,
        &title,
    )?;
    if file.used.contains(&false) {
        return Err("the file holds an object which nothing uses");
    }
    Ok(Reading {
        title,
        language,
        pages: pages.len(),
        lines,
    })
}

/// Sixteen bytes in base64.
fn is_identifier(id: &[u8]) -> bool {
    id.len() == 24
        && id.ends_with(b"==")
        && id
            .iter()
            .take(22)
            .all(|byte| byte.is_ascii_alphanumeric() || b"+/".contains(byte))
}

/// The metadata is that of the writer to the letter. Only the title, the
/// language, the number of pages and the identifier differ from file to file.
fn metadata(
    file: &mut File<'_>,
    at: &Value,
    title: &str,
    language: &str,
    pages: usize,
    id: &str,
) -> Result<(), Wrong> {
    const WRONG: Wrong = "the metadata says something else";
    let data = file.stream(at, Kind::Metadata)?;
    let data = std::str::from_utf8(&data).map_err(|_| "the metadata is not text")?;
    let rest = data.strip_prefix(BEFORE_THE_TITLE).ok_or(WRONG)?;
    let (found_title, rest) = rest.split_once('<').ok_or(WRONG)?;
    let rest = rest.strip_prefix(&BEFORE_THE_LANGUAGE[1..]).ok_or(WRONG)?;
    let (found_language, rest) = rest.split_once('<').ok_or(WRONG)?;
    let expected = format!(
        "/rdf:li></rdf:Bag></dc:language><pdfuaid:part>1</pdfuaid:part>\
         <xmpTPg:NPages>{pages}</xmpTPg:NPages><dc:format>application/pdf</dc:format>\
         <xmpMM:InstanceID>{id}</xmpMM:InstanceID><xmpMM:DocumentID>{id}</xmpMM:DocumentID>\
         <xmpMM:RenditionClass>proof</xmpMM:RenditionClass><pdf:PDFVersion>1.7</pdf:PDFVersion>\
         </rdf:Description></rdf:RDF></x:xmpmeta><?xpacket end=\"r\"?>"
    );
    if unescaped(found_title).as_deref() != Some(title)
        || unescaped(found_language).as_deref() != Some(language)
        || rest != expected
    {
        return Err(WRONG);
    }
    Ok(())
}

const BEFORE_THE_TITLE: &str = "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\
    <x:xmpmeta xmlns:x=\"adobe:ns:meta/\" x:xmptk=\"xmp-writer\">\
    <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\
    <rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\"  \
    xmlns:xmpMM=\"http://ns.adobe.com/xap/1.0/mm/\"  \
    xmlns:xmpTPg=\"http://ns.adobe.com/xap/1.0/t/pg/\"  \
    xmlns:pdf=\"http://ns.adobe.com/pdf/1.3/\"  \
    xmlns:pdfuaid=\"http://www.aiim.org/pdfua/ns/id/\" >\
    <dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">";
/// What follows the title, from its closing tag on.
const BEFORE_THE_LANGUAGE: &str = "</rdf:li></rdf:Alt></dc:title><dc:language><rdf:Bag><rdf:li>";

/// XML text without its character references, if each of them is one. An
/// unknown one could hide text from the comparison.
fn unescaped(text: &str) -> Option<String> {
    let mut parts = text.split('&');
    let mut plain = parts.next().unwrap_or_default().to_string();
    for part in parts {
        let (name, rest) = part.split_once(';')?;
        plain.push(match name {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ => name
                .strip_prefix("#x")
                .and_then(|digits| u32::from_str_radix(digits, 16).ok())
                .or_else(|| name.strip_prefix('#')?.parse().ok())
                .and_then(char::from_u32)?,
        });
        plain.push_str(rest);
    }
    Some(plain)
}

/// A font as a page uses it: the text and the width of each code.
struct PageFont {
    /// The number of its object.
    number: usize,
    texts: HashMap<u16, Rc<str>>,
    widths: HashMap<u16, f32>,
    /// The codes whose glyphs have no outline.
    empty: HashSet<u16>,
    /// Whether its program is of the East Asian kind, which draws every letter
    /// it shows.
    every_letter_drawn: bool,
    /// The East Asian or the emoji file, whose letters can be several glyphs.
    kept: bool,
}

fn font(file: &mut File<'_>, at: &Value) -> Result<PageFont, Wrong> {
    let font = file.dict(at)?;
    only(
        &font,
        &[
            "Type",
            "Subtype",
            "BaseFont",
            "Encoding",
            "DescendantFonts",
            "ToUnicode",
        ],
    )?;
    named(&font, "Subtype", "Type0")?;
    named(&font, "Encoding", "Identity-H")?;
    let Value::Name(base_font) = entry(&font, "BaseFont")? else {
        return Err("a font has no name");
    };
    let [descendant] = items(entry(&font, "DescendantFonts")?)? else {
        return Err("a font has not one descendant");
    };
    let descendant = file.dict(descendant)?;
    only(
        &descendant,
        &[
            "Type",
            "Subtype",
            "BaseFont",
            "CIDSystemInfo",
            "FontDescriptor",
            "DW",
            "W",
            "CIDToGIDMap",
        ],
    )?;
    let with_outlines_of_truetype = is_name(entry(&descendant, "Subtype")?, "CIDFontType2");
    if with_outlines_of_truetype {
        named(&descendant, "CIDToGIDMap", "Identity")?;
    } else {
        named(&descendant, "Subtype", "CIDFontType0")?;
    }
    if number(entry(&descendant, "DW")?)? != 0.0 {
        return Err("a font has another default width");
    }
    let widths = widths(items(entry(&descendant, "W")?)?)?;
    file.widths += widths.len();
    if file.widths > MOST_WIDTHS {
        return Err("the fonts state too many widths");
    }

    let descriptor = file.dict(entry(&descendant, "FontDescriptor")?)?;
    only(
        &descriptor,
        &[
            "Type",
            "FontName",
            "Flags",
            "FontBBox",
            "ItalicAngle",
            "Ascent",
            "Descent",
            "CapHeight",
            "StemV",
            "CIDSet",
            "FontFile2",
            "FontFile3",
        ],
    )?;
    let face = face(
        base_font,
        &descendant,
        &descriptor,
        with_outlines_of_truetype,
    )?;
    descriptor_values(&descriptor, face)?;
    named(&descriptor, "Type", "FontDescriptor")?;
    named(&descendant, "Type", "Font")?;
    named(&font, "Type", "Font")?;
    let Value::Dict(system) = entry(&descendant, "CIDSystemInfo")? else {
        return Err("a dictionary is expected");
    };
    only(system, &["Registry", "Ordering", "Supplement"])?;
    if text(entry(system, "Registry")?)? != "Adobe"
        || text(entry(system, "Ordering")?)? != "Identity"
        || whole(entry(system, "Supplement")?)? != 0
    {
        return Err("a font has another character set");
    }
    let set = file.stream(entry(&descriptor, "CIDSet")?, Kind::Compressed)?;
    let map = file.stream(entry(&font, "ToUnicode")?, Kind::Map)?;
    let texts = character_map(&map)?;
    let held = |c: char| draws_nothing(c) || emoji_holds(c);
    if face.emoji && !texts.values().all(|text| text.chars().all(held)) {
        return Err("a font holds another character than its file");
    }
    let program = if with_outlines_of_truetype {
        "FontFile2"
    } else {
        "FontFile3"
    };
    let kind = if with_outlines_of_truetype {
        Kind::Compressed
    } else {
        Kind::Cff
    };
    let program = file.stream(entry(&descriptor, program)?, kind)?;
    let (empty, glyphs) = if with_outlines_of_truetype {
        widths_of_truetype(&program, &texts, &widths)?
    } else {
        widths_of_cff(&program, &texts, &widths)?
    };
    // The set of glyphs names every glyph of the program and no other.
    let mut all = vec![0xff_u8; glyphs / 8];
    if !glyphs.is_multiple_of(8) {
        all.push(!(0xff >> (glyphs % 8)));
    }
    if set != all {
        return Err("a font names other glyphs than it has");
    }
    let Value::Reference(number) = at else {
        return Err("a reference is expected");
    };

    Ok(PageFont {
        number: *number,
        texts,
        widths,
        empty,
        every_letter_drawn: !with_outlines_of_truetype,
        kept: face.kept,
    })
}

/// The face of the set which a font is a part of. Its name is the same in the
/// font, its descendant and its description: six capitals, a plus sign and the
/// PostScript name of the face.
fn face(
    base_font: &[u8],
    descendant: &Dict,
    descriptor: &Dict,
    truetype: bool,
) -> Result<&'static Facts, Wrong> {
    const WRONG: Wrong = "a font is described otherwise";
    let Value::Name(name) = entry(descriptor, "FontName")? else {
        return Err(WRONG);
    };
    let outer: &[u8] = if truetype { b"" } else { b"-Identity-H" };
    let same = matches!(entry(descendant, "BaseFont")?, Value::Name(inner) if inner == name)
        && base_font.strip_prefix(name.as_slice()) == Some(outer);
    let face = name
        .split_at_checked(7)
        .filter(|(tag, _)| {
            tag.strip_suffix(b"+")
                .is_some_and(|tag| tag.iter().all(u8::is_ascii_uppercase))
        })
        .and_then(|(_, rest)| faces().get(std::str::from_utf8(rest).ok()?))
        .filter(|face| face.cff != truetype);
    face.filter(|_| same).ok_or(WRONG)
}

/// The description of a font holds what the writing library takes from the face.
/// Its box, which depends on the glyphs, only holds numbers a font can have.
fn descriptor_values(descriptor: &Dict, face: &Facts) -> Result<(), Wrong> {
    const WRONG: Wrong = "a font is described otherwise";
    let bounds = items(entry(descriptor, "FontBBox")?)?;
    if bounds.len() != 4 || whole(entry(descriptor, "Flags")?)? != face.flags as usize {
        return Err(WRONG);
    }
    for (key, value) in [
        ("ItalicAngle", face.italic_angle),
        ("Ascent", face.ascent),
        ("Descent", face.descent),
        ("CapHeight", face.cap_height),
        ("StemV", face.stem_width),
    ] {
        if number(entry(descriptor, key)?)? != value {
            return Err(WRONG);
        }
    }
    for value in bounds {
        // A font counts in 16 bits, and some letters of the set are very wide.
        if number(value)?.abs() > 32_768.0 {
            return Err(WRONG);
        }
    }
    Ok(())
}

const UNREADABLE: Wrong = "a font program cannot be read";
const MOVED: Wrong = "text does not stand where it is read";

/// The width a font states for a code is the one its program gives the glyph.
fn same_width(widths: &HashMap<u16, f32>, code: u16, own: f32) -> Result<(), Wrong> {
    let stated = widths.get(&code).copied().unwrap_or(0.0);
    if (own - stated).abs() > 0.01 {
        return Err("a width differs from its font");
    }
    Ok(())
}

/// Check the widths of a font with TrueType outlines, and answer the codes
/// whose glyphs have no outline and the number of glyphs of the program.
fn widths_of_truetype(
    program: &[u8],
    texts: &HashMap<u16, Rc<str>>,
    widths: &HashMap<u16, f32>,
) -> Result<(HashSet<u16>, usize), Wrong> {
    let font = FontRef::new(program).map_err(|_| UNREADABLE)?;
    let table = |tag: &[u8; 4]| Some(font.table_data(Tag::new(tag))?.as_bytes());
    let number = |tag: &[u8; 4], at: usize| {
        let bytes = table(tag)?.get(at..at + 2)?;
        Some(u16::from_be_bytes(bytes.try_into().ok()?))
    };
    let glyphs = number(b"maxp", 4).ok_or(UNREADABLE)?;
    let units = number(b"head", 18).filter(|&units| units > 0);
    let units = f32::from(units.ok_or(UNREADABLE)?);
    let last = number(b"hhea", 34)
        .and_then(|metrics| metrics.checked_sub(1))
        .ok_or(UNREADABLE)?;
    if texts
        .keys()
        .chain(widths.keys())
        .any(|&code| code >= glyphs)
    {
        return Err("a glyph is missing from its font");
    }
    // Where each outline starts, in two bytes or in four.
    let long = number(b"head", 50).ok_or(UNREADABLE)? != 0;
    let places = table(b"loca").ok_or(UNREADABLE)?;
    let place = |glyph: usize| {
        let size = if long { 4 } else { 2 };
        places.get(glyph * size..(glyph + 1) * size)
    };
    let mut empty = HashSet::new();
    for &code in texts.keys() {
        let own = number(b"hmtx", usize::from(code.min(last)) * 4).ok_or(UNREADABLE)?;
        same_width(widths, code, f32::from(own) * 1000.0 / units)?;
        let from = place(usize::from(code)).ok_or(UNREADABLE)?;
        if from == place(usize::from(code) + 1).ok_or(UNREADABLE)? {
            empty.insert(code);
        }
    }
    Ok((empty, usize::from(glyphs)))
}

/// Whether an outline has any point.
#[derive(Default)]
struct Drawn(bool);

impl OutlinePen for Drawn {
    fn move_to(&mut self, _: f32, _: f32) {}
    fn line_to(&mut self, _: f32, _: f32) {
        self.0 = true;
    }
    fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {
        self.0 = true;
    }
    fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {
        self.0 = true;
    }
    fn close(&mut self) {}
}

/// Check the widths of a CFF program, whose glyphs count in thousandths, and
/// answer the codes whose glyphs draw nothing and the number of glyphs. The writing library takes the
/// subroutines of a program apart, so a program with any is not its own: with
/// them a few bytes can take without end to draw.
fn widths_of_cff(
    program: &[u8],
    texts: &HashMap<u16, Rc<str>>,
    widths: &HashMap<u16, f32>,
) -> Result<(HashSet<u16>, usize), Wrong> {
    let font = CffFontRef::new_cff(program, 0, None).map_err(|_| UNREADABLE)?;
    let subfonts = (0..font.num_subfonts())
        .map(|index| font.subfont(index, &[]).map_err(|_| UNREADABLE))
        .collect::<Result<Vec<_>, _>>()?;
    if !font.is_cid() {
        return Err("a font program is not keyed by character numbers");
    }
    if font.global_subrs().count() != 0
        || subfonts.iter().any(|subfont| subfont.subrs_offset() != 0)
    {
        return Err("a font program has subroutines");
    }
    // A viewer looks a code up among the character numbers of the program, and
    // here the code is taken for the number of the glyph.
    let numbers = font.charset().ok_or(UNREADABLE)?;
    for glyph in 0..font.charstrings().count() {
        let number = numbers
            .string_id(GlyphId::new(glyph))
            .map_err(|_| UNREADABLE)?;
        if u32::from(number.to_u16()) != glyph {
            return Err("a font program numbers its glyphs otherwise");
        }
    }
    let mut empty = HashSet::new();
    // No glyph is longer than the program, so neither are all of them.
    let mut read = 0;
    for &code in texts.keys() {
        let glyph = GlyphId::new(u32::from(code));
        read += font
            .charstrings()
            .get(usize::from(code))
            .map_err(|_| UNREADABLE)?
            .len();
        if read > program.len() {
            return Err(UNREADABLE);
        }
        let subfont = font
            .subfont_index(glyph)
            .and_then(|index| subfonts.get(usize::from(index)))
            .ok_or(UNREADABLE)?;
        let mut pen = Drawn::default();
        let width = font
            .draw(subfont, glyph, &[], None, &mut pen)
            .map_err(|_| UNREADABLE)?;
        same_width(widths, code, width.ok_or(UNREADABLE)?)?;
        if !pen.0 {
            empty.insert(code);
        }
    }
    Ok((empty, font.charstrings().count() as usize))
}

/// The widths of `W`: a first and a last code with one width, or a first code
/// with a list of widths.
fn widths(entries: &[Value]) -> Result<HashMap<u16, f32>, Wrong> {
    let code = |value: &Value| u16::try_from(whole(value)?).map_err(|_| "a code is too large");
    let mut widths = HashMap::new();
    let mut entries = entries.iter();
    // Codes rise from entry to entry, so no code is written out twice.
    let mut next = 0_u32;
    while let Some(first) = entries.next() {
        let first = code(first)?;
        if u32::from(first) < next {
            return Err("the widths are wrong");
        }
        match entries.next() {
            Some(Value::Array(list)) => {
                for (offset, width) in list.iter().enumerate() {
                    let code = u16::try_from(offset)
                        .ok()
                        .and_then(|offset| first.checked_add(offset))
                        .ok_or("a code is too large")?;
                    widths.insert(code, number(width)?);
                }
                next = u32::from(first) + list.len() as u32;
            }
            Some(last) => {
                let last = code(last)?;
                let width = number(entries.next().ok_or("a width is missing")?)?;
                if last < first {
                    return Err("the widths are wrong");
                }
                for code in first..=last {
                    widths.insert(code, width);
                }
                next = u32::from(last) + 1;
            }
            None => return Err("a width is missing"),
        }
    }
    Ok(widths)
}

/// What stands before the first table of a map and after its last one. Other
/// readers read the whole stream, so both are those of the writing library to the
/// letter: a further table there would give them other text.
const BEFORE_THE_TABLES: &str = "%!PS-Adobe-3.0 Resource-CMap\n\
%%DocumentNeededResources: procset CIDInit\n\
%%IncludeResource: procset CIDInit\n\
%%BeginResource: CMap Custom\n\
%%Title: (Custom Adobe Identity 0)\n\
%%Version: 1\n\
%%EndComments\n\
/CIDInit /ProcSet findresource begin\n\
12 dict begin\n\
begincmap\n\
/CIDSystemInfo 3 dict dup begin\n\
\x20   /Registry (Adobe) def\n\
\x20   /Ordering (Identity) def\n\
\x20   /Supplement 0 def\n\
end def\n\
/CMapName /Custom def\n\
/CMapVersion 1 def\n\
/CMapType 0 def\n\
/WMode 0 def\n\
1 begincodespacerange\n\
<0000> <FFFF>\n\
endcodespacerange\n";
const AFTER_THE_TABLES: &str = "endcmap\n\
CMapName currentdict /CMap defineresource pop\n\
end\n\
end\n\
%%EndResource\n\
%%EOF";

/// The map from codes to text, as the writing library lays it out.
fn character_map(data: &[u8]) -> Result<HashMap<u16, Rc<str>>, Wrong> {
    const WRONG: Wrong = "a map to text cannot be read";
    let data = std::str::from_utf8(data).map_err(|_| WRONG)?;
    let body = data
        .strip_prefix(BEFORE_THE_TABLES)
        .and_then(|rest| rest.strip_suffix(AFTER_THE_TABLES))
        .ok_or(WRONG)?;
    let mut texts = HashMap::new();
    let mut lines = body.lines();
    while let Some(line) = lines.next() {
        let count: usize = line
            .strip_suffix(" beginbfchar")
            .and_then(|count| count.parse().ok())
            .ok_or(WRONG)?;
        for _ in 0..count {
            let (code, text) = lines
                .next()
                .and_then(|line| line.strip_prefix('<')?.strip_suffix('>')?.split_once("> <"))
                .ok_or(WRONG)?;
            let code = bytes_of_hex(code.as_bytes())
                .and_then(|code| Some(u16::from_be_bytes(code.try_into().ok()?)))
                .ok_or(WRONG)?;
            let text = utf16(&bytes_of_hex(text.as_bytes()).ok_or(WRONG)?)?;
            if text.chars().count() > MOST_CHARACTERS_IN_A_CLUSTER {
                return Err("a glyph stands for too long a text");
            }
            if text.is_empty() || texts.insert(code, text.into()).is_some() {
                return Err(WRONG);
            }
        }
        if lines.next() != Some("endbfchar") {
            return Err(WRONG);
        }
    }
    Ok(texts)
}

struct Glyph {
    x: f32,
    y: f32,
    size: f32,
    /// What the file says it takes. A glyph without a width, as a stacked
    /// mark, does not move the place of the next one.
    width: f32,
    /// Shared with the map of its font, and never copied for each glyph.
    text: Rc<str>,
    kept: bool,
    /// The number of the object of its font, and its code there.
    font: usize,
    code: u16,
    /// Its glyph has no outline.
    empty: bool,
    every_letter_drawn: bool,
    /// Read as a sign which draws nothing though it is the glyph of a space,
    /// so it may take next to no room.
    in_place_of_a_space: bool,
    /// Read as the mirrored form of what it carries, which only a character
    /// read from right to left can be.
    turned: Option<char>,
}

struct Page {
    /// The number of its object.
    number: usize,
    /// The glyphs of each marked sequence, by its number.
    marked: Vec<Vec<Glyph>>,
    /// Its key in the parent tree.
    key: usize,
}

fn pages(file: &mut File<'_>, at: &Value) -> Result<Vec<Page>, Wrong> {
    let tree = file.dict(at)?;
    only(&tree, &["Type", "Count", "Kids"])?;
    named(&tree, "Type", "Pages")?;
    let kids = items(entry(&tree, "Kids")?)?;
    if kids.is_empty() || kids.len() > MOST_PAGES || whole(entry(&tree, "Count")?)? != kids.len() {
        return Err("the pages are wrong");
    }
    let mut pages = Vec::new();
    let mut fonts: HashMap<usize, Rc<PageFont>> = HashMap::new();
    let mut count = Count::default();
    for kid in kids {
        let page = file.dict(kid)?;
        only(
            &page,
            &[
                "Type",
                "Resources",
                "MediaBox",
                "StructParents",
                "Tabs",
                "Parent",
                "Contents",
            ],
        )?;
        named(&page, "Type", "Page")?;
        named(&page, "Tabs", "S")?;
        // A dictionary of its own could give the page another box or turn it.
        if entry(&page, "Parent")? != at {
            return Err("a page has another parent");
        }
        let size = items(entry(&page, "MediaBox")?)?
            .iter()
            .map(number)
            .collect::<Result<Vec<_>, _>>()?;
        if size != [0.0, 0.0, PAGE_WIDTH, PAGE_HEIGHT] {
            return Err("a page has another size");
        }
        let resources = file.dict(entry(&page, "Resources")?)?;
        only(&resources, &["ProcSet", "Font"])?;
        let procedures = ["PDF", "Text", "ImageC", "ImageB"];
        let set = items(entry(&resources, "ProcSet")?)?;
        if set.len() != procedures.len()
            || !set
                .iter()
                .zip(procedures)
                .all(|(found, name)| is_name(found, name))
        {
            return Err("an entry is not what the writer writes");
        }
        let mut used = HashMap::new();
        if let Some(Value::Dict(names)) = resources.get(b"Font".as_slice()) {
            for (name, at) in names {
                // The writing library names fonts so. Other programs cut a long
                // name at another length, and then draw with another font.
                if !matches!(name.split_first(), Some((b'f', number))
                    if (1..=3).contains(&number.len()) && number.iter().all(u8::is_ascii_digit))
                {
                    return Err("a font has another name on its page");
                }
                let Value::Reference(number) = at else {
                    return Err("a reference is expected");
                };
                let read = match fonts.get(number) {
                    Some(read) => read.clone(),
                    None => {
                        if fonts.len() >= MOST_FONTS {
                            return Err("too many fonts");
                        }
                        let read = Rc::new(font(file, at)?);
                        fonts.insert(*number, read.clone());
                        read
                    }
                };
                used.insert(name.clone(), read);
            }
        }
        let content = file.stream(entry(&page, "Contents")?, Kind::Compressed)?;
        let marked = content_of(&content, &used, &mut count)?;
        let Value::Reference(number) = kid else {
            return Err("a reference is expected");
        };
        pages.push(Page {
            number: *number,
            marked,
            key: whole(entry(&page, "StructParents")?)?,
        });
    }
    Ok(pages)
}

/// What the pages hold so far.
#[derive(Default)]
struct Count {
    glyphs: usize,
    /// The characters of replacement texts, each of which is compared with the
    /// glyphs it stands for.
    replaced: usize,
    /// The characters of the glyphs under them.
    under_replacements: usize,
}

/// The state of the drawing of one marked sequence.
#[derive(Default)]
struct Drawing<'f> {
    /// Whether the page is turned so that places count from its top, at each
    /// level of saved state.
    turned: Vec<bool>,
    in_text: bool,
    font: Option<(&'f PageFont, f32)>,
    /// From the left, with the digits other programs add up too, and from the
    /// top.
    place: Option<(f64, f32)>,
    /// A replacement text and the first glyph it stands for.
    replaced: Option<(String, usize)>,
    /// Whether the width of an outline is set, at no level of saved state or at
    /// one of them.
    outlined: bool,
}

fn content_of(
    content: &[u8],
    fonts: &HashMap<Vec<u8>, Rc<PageFont>>,
    count: &mut Count,
) -> Result<Vec<Vec<Glyph>>, Wrong> {
    let mut parser = Parser::new(content);
    let mut operands: Vec<Value> = Vec::new();
    let mut marked: Vec<Option<Vec<Glyph>>> = Vec::new();
    let mut open: Option<(usize, Vec<Glyph>, Drawing<'_>)> = None;
    while let Some(next) = parser.operand_or_operator()? {
        let operator = match next {
            Ok(value) => {
                if operands.len() >= 8 {
                    return Err("an operator has too many operands");
                }
                operands.push(value);
                continue;
            }
            Err(operator) => operator,
        };
        let taken = std::mem::take(&mut operands);
        let Some((id, glyphs, state)) = &mut open else {
            let ("BDC", [Value::Name(name), Value::Dict(dict)]) = (
                std::str::from_utf8(operator).unwrap_or_default(),
                &taken[..],
            ) else {
                return Err("something is drawn outside marked content");
            };
            if name != b"P" {
                return Err("marked content has another name");
            }
            only(dict, &["MCID"])?;
            let id = whole(entry(dict, "MCID")?)?;
            if id >= MOST_GLYPHS || marked.get(id).is_some_and(Option::is_some) {
                return Err("a marked sequence has a wrong number");
            }
            open = Some((id, Vec::new(), Drawing::default()));
            continue;
        };
        let numbers = || taken.iter().map(number).collect::<Result<Vec<_>, _>>();
        match (operator, &taken[..]) {
            (b"q", []) if !state.in_text && state.turned.len() < 8 => {
                state.turned.push(state.turned.last() == Some(&true));
            }
            (b"Q", []) if !state.in_text => {
                state.turned.pop().ok_or("a state is restored too often")?;
                state.outlined = false;
            }
            (b"cm", [_, _, _, _, _, _]) if !state.in_text => {
                let turned = state.turned.last_mut().ok_or("a page is moved")?;
                if *turned || numbers()? != [1.0, 0.0, 0.0, -1.0, 0.0, PAGE_HEIGHT] {
                    return Err("a page is moved");
                }
                *turned = true;
            }
            (b"rg" | b"RG", [_, _, _]) => {
                if numbers()?
                    .iter()
                    .any(|&part| (part - 34.0 / 255.0).abs() > 1e-4)
                {
                    return Err("another colour");
                }
            }
            (b"w", [width]) => {
                let widest = layout::size(Style::Title) * OUTLINE;
                if !(0.0..=widest + 1e-4).contains(&number(width)?) {
                    return Err("an outline is too thick");
                }
                state.outlined = true;
            }
            (b"BT", []) if !state.in_text && state.turned.last() == Some(&true) => {
                state.in_text = true;
                (state.font, state.place) = (None, None);
            }
            (b"ET", []) if state.in_text && state.replaced.is_none() => state.in_text = false,
            (b"Tr", [mode]) if state.in_text => {
                let mode = number(mode)?;
                if ![0.0, 2.0].contains(&mode) {
                    return Err("text is drawn in a way which can hide it");
                }
                // Without a width of its own an outline is a point thick.
                if mode == 2.0 && !state.outlined {
                    return Err("an outline has no width");
                }
            }
            (b"Tf", [Value::Name(name), size]) if state.in_text => {
                let size = number(size)?;
                if ![Style::Title, Style::Heading, Style::Body]
                    .iter()
                    .any(|&style| layout::size(style) == size)
                {
                    return Err("text has a size of no style");
                }
                let font = fonts.get(name).ok_or("a font is missing")?;
                state.font = Some((font, size));
            }
            (b"Tm", [_, _, _, _, _, _]) if state.in_text => {
                let [a, b, c, d, x, y] = numbers()?[..] else {
                    return Err("text is turned");
                };
                if [a, b, c, d] != [1.0, 0.0, 0.0, -1.0] {
                    return Err("text is turned or scaled");
                }
                if [x, y]
                    .iter()
                    .any(|place| f64::from(place.abs()) > LARGEST_PLACE)
                {
                    return Err("a place is far from the page");
                }
                state.place = Some((f64::from(x), y));
            }
            (b"Tj", [shown @ Value::Text(_)]) if state.in_text => {
                show(std::slice::from_ref(shown), state, glyphs, count)?;
            }
            (b"TJ", [Value::Array(shown)]) if state.in_text => show(shown, state, glyphs, count)?,
            (b"BDC", [Value::Name(name), Value::Dict(dict)])
                if state.in_text && state.replaced.is_none() && name == b"Span" =>
            {
                only(dict, &["ActualText"])?;
                let replacement = text(entry(dict, "ActualText")?)?;
                count.replaced += replacement.chars().count();
                if count.replaced > MOST_CHARACTERS {
                    return Err("too many characters");
                }
                state.replaced = Some((replacement, glyphs.len()));
            }
            (b"EMC", []) => {
                if let Some((replacement, from)) = state.replaced.take() {
                    // What is compared with the replacement is bounded too.
                    let under = glyphs.get(from..).unwrap_or_default();
                    count.under_replacements += under
                        .iter()
                        .map(|glyph| glyph.text.chars().count())
                        .sum::<usize>();
                    if count.under_replacements > MOST_CHARACTERS {
                        return Err("too many characters");
                    }
                    replace(glyphs, from, replacement)?;
                } else if !state.in_text && state.turned.is_empty() {
                    for glyph in glyphs.iter() {
                        has_an_outline(glyph)?;
                    }
                    let (id, glyphs) = (*id, std::mem::take(glyphs));
                    if marked.len() <= id {
                        marked.resize_with(id + 1, || None);
                    }
                    if let Some(slot) = marked.get_mut(id) {
                        *slot = Some(glyphs);
                    }
                    open = None;
                } else {
                    return Err("marked content ends inside text");
                }
            }
            _ => return Err("an operator stands which the writer does not write"),
        }
    }
    if open.is_some() || !operands.is_empty() {
        return Err("a page is cut");
    }
    marked
        .into_iter()
        .collect::<Option<Vec<_>>>()
        .ok_or("a marked sequence is missing")
}

fn show(
    shown: &[Value],
    state: &mut Drawing<'_>,
    glyphs: &mut Vec<Glyph>,
    count: &mut Count,
) -> Result<(), Wrong> {
    let (font, size) = state.font.ok_or("text has no font")?;
    let (mut x, y) = state.place.ok_or("text has no place")?;
    let mut stepped = false;
    for item in shown {
        let codes = match item {
            Value::Number(step) | Value::Decimal(step) => {
                // The writer puts at most one step between two glyphs. Other
                // programs add many up with less precision.
                if std::mem::replace(&mut stepped, true) {
                    return Err("two steps stand in a row");
                }
                if step.abs() > LARGEST_PLACE {
                    return Err("a step is larger than any of the writer");
                }
                x -= step / 1000.0 * f64::from(size);
                continue;
            }
            Value::Text(codes) if !codes.is_empty() && codes.len().is_multiple_of(2) => codes,
            _ => return Err("text cannot be read"),
        };
        stepped = false;
        for pair in codes.chunks_exact(2) {
            let code = u16::from_be_bytes(pair.try_into().map_err(|_| "text cannot be read")?);
            if code == 0 {
                return Err("a glyph is missing");
            }
            let text = font.texts.get(&code).ok_or("a glyph stands for no text")?;
            // A width left out is the default, which is nothing.
            let width = font.widths.get(&code).copied().unwrap_or(0.0) / 1000.0 * size;
            count.glyphs += 1;
            if count.glyphs > MOST_GLYPHS {
                return Err("too many glyphs");
            }
            let visible = text
                .chars()
                .any(|c| !c.is_whitespace() && !draws_nothing(c));
            // Without a width a glyph is held to no place, so only one has none
            // of a letter with a mark, which stacks, or with a character which a
            // font of the set draws so. The Warang Citi font also has forms of
            // its letters without a width, which no character names.
            let scripts = CodePointMapData::<Script>::new();
            let stacks = |c| {
                is_mark(c) || has_no_width_in_the_set(c) || scripts.get(c) == Script::WarangCiti
            };
            if visible && width == 0.0 && !text.chars().any(stacks) && !font.empty.contains(&code) {
                return Err("a letter has no width");
            }
            // A mark at the start of a line hangs beside the margin.
            let mark = width == 0.0 || text.chars().all(|c| is_mark(c) || c.is_whitespace());
            let left = x as f32;
            let beyond = if mark { size } else { BEYOND * size };
            let inside = left >= MARGIN - beyond
                && left + width <= PAGE_WIDTH - MARGIN + beyond
                && (MARGIN..=PAGE_HEIGHT - MARGIN).contains(&y);
            if visible && !inside {
                return Err("text stands outside the margins");
            }
            glyphs.push(Glyph {
                x: left,
                y,
                size,
                width,
                text: text.clone(),
                kept: font.kept,
                font: font.number,
                code,
                empty: font.empty.contains(&code),
                every_letter_drawn: font.every_letter_drawn,
                in_place_of_a_space: false,
                turned: None,
            });
            x += f64::from(width);
        }
    }
    state.place = Some((x, y));
    Ok(())
}

/// Signs which take effect without being drawn.
fn draws_nothing(character: char) -> bool {
    matches!(
        character,
        '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{2069}'
            | '\u{fe00}'..='\u{fe0f}' | '\u{e0000}'..='\u{e0fff}'
    )
}

/// A text as it is compared: without what draws nothing, as written or
/// decomposed.
fn compared(text: &str, decomposed: bool) -> Vec<char> {
    let text = if decomposed {
        DecomposingNormalizer::new_nfkd().normalize(text)
    } else {
        Cow::Borrowed(text)
    };
    text.chars()
        // The black and white emoji file draws no skin tone.
        .filter(|&c| !draws_nothing(c) && !matches!(c, '\u{1f3fb}'..='\u{1f3ff}'))
        // The East Asian file draws dashes side by side as one long dash.
        .flat_map(|character| match character {
            '\u{2e3a}' => std::iter::repeat_n('\u{2014}', 2),
            '\u{2e3b}' => std::iter::repeat_n('\u{2014}', 3),
            other => std::iter::repeat_n(other, 1),
        })
        .collect()
}

/// For each character which shares a glyph of the East Asian or emoji file
/// with another one, where it does so: the face and the glyph. Made once, so
/// that comparing two characters opens no font.
fn shared_glyphs() -> &'static HashMap<char, Vec<(usize, u32)>> {
    static SHARED: OnceLock<HashMap<char, Vec<(usize, u32)>>> = OnceLock::new();
    SHARED.get_or_init(|| {
        let mut shared: HashMap<char, Vec<(usize, u32)>> = HashMap::new();
        let faces = kept_as_they_are()
            .flat_map(|data| (0..).map_while(|face| FontRef::from_index(data, face).ok()));
        for (face, font) in faces.enumerate() {
            let mut drawn: HashMap<u32, Vec<char>> = HashMap::new();
            for (character, glyph) in font.charmap().mappings() {
                if let Some(character) = char::from_u32(character) {
                    drawn.entry(glyph.to_u32()).or_default().push(character);
                }
            }
            for (glyph, characters) in drawn {
                if characters.len() > 1 {
                    for character in characters {
                        shared.entry(character).or_default().push((face, glyph));
                    }
                }
            }
        }
        shared
    })
}

/// Whether one glyph can stand for both characters.
fn alike(one: char, other: char) -> bool {
    one == other || {
        let shared = shared_glyphs();
        shared.get(&one).is_some_and(|one| {
            shared
                .get(&other)
                .is_some_and(|other| one.iter().any(|place| other.contains(place)))
        })
    }
}

/// The character of a text of one.
fn only_character(text: &str) -> Option<char> {
    let mut characters = text.chars();
    characters.next().filter(|_| characters.next().is_none())
}

/// A sign with a mirrored form and the glyph which shows it.
#[derive(Clone, Copy)]
struct Sign {
    character: char,
    /// The number of the object of its font, and its code there.
    glyph: (usize, u16),
    /// The glyph carries the mirrored form, and the sign is a replacement.
    replaced: bool,
}

/// The character whose shape shows this one from right to left.
fn mirrored(character: char) -> Option<char> {
    CodePointMapData::<BidiMirroringGlyph>::new()
        .get(character)
        .mirroring_glyph
}

/// Whether two texts hold the same characters, in any order.
fn same_characters(one: &str, other: &str) -> bool {
    [false, true]
        .into_iter()
        .any(|decomposed| same_in_any_order(compared(one, decomposed), compared(other, decomposed)))
}

fn same_in_any_order(mut one: Vec<char>, mut other: Vec<char>) -> bool {
    if one.len() != other.len() {
        return false;
    }
    one.sort_unstable();
    other.sort_unstable();
    // What both hold is set aside; the rest is matched by glyph.
    let (mut left, mut unmatched) = (Vec::new(), Vec::new());
    let mut others = other.into_iter().peekable();
    for character in one {
        while others.peek().is_some_and(|&found| found < character) {
            unmatched.extend(others.next());
        }
        if others.next_if_eq(&character).is_none() {
            left.push(character);
        }
    }
    unmatched.extend(others);
    // More than a few differences are not look-alikes.
    left.len() <= MOST_CHARACTERS_IN_A_CLUSTER
        && left.into_iter().all(|character| {
            let found = unmatched.iter().position(|&found| alike(character, found));
            found.map(|found| unmatched.swap_remove(found)).is_some()
        })
}

/// The writer draws an invisible sign with the glyph of a space and moves next
/// to nothing on, as a part of the size.
const NEXT_TO_NO_WIDTH: f32 = 0.05;

/// Put a replacement text in the place of the glyphs it stands for, when they
/// support it. Several glyphs become one.
fn replace(glyphs: &mut Vec<Glyph>, from: usize, replacement: String) -> Result<(), Wrong> {
    const WRONG: Wrong = "replacement text differs from its glyphs";
    if replacement.is_empty() || replacement.chars().count() > MOST_CHARACTERS_IN_A_CLUSTER {
        return Err(WRONG);
    }
    let mut in_place_of_a_space = false;
    let mut turned = None;
    let supported = match glyphs.get(from..).unwrap_or_default() {
        [] => false,
        [glyph] => {
            let (held, wanted) = (compared(&glyph.text, false), compared(&replacement, false));
            // A sign which draws nothing, drawn with the glyph of a space.
            in_place_of_a_space = wanted.is_empty() && held == [' '];
            in_place_of_a_space
                || [false, true]
                    .into_iter()
                    .any(|decomposed| same_in_order(&glyph.text, &replacement, decomposed))
                || [false, true]
                    .into_iter()
                    .any(|decomposed| with_marks_more(&glyph.text, &replacement, decomposed))
                // The other way round: a space with the glyph of such a sign.
                || held.is_empty() && wanted == [' ']
                // One glyph of the East Asian file shows a sign from left to
                // right and its mirrored form from right to left.
                || glyph.kept && {
                    turned = only_character(&replacement).filter(|&c| {
                        mirrored(c).is_some_and(|other| *glyph.text == *other.to_string())
                    });
                    turned.is_some()
                }
        }
        several => one_letter(several, &replacement),
    };
    if !supported {
        return Err(WRONG);
    }
    let mut glyphs_of_it = glyphs.drain(from..);
    let Some(mut whole) = glyphs_of_it.next() else {
        return Err(WRONG);
    };
    for glyph in glyphs_of_it {
        let x = whole.x.min(glyph.x);
        let end = (whole.x + whole.width).max(glyph.x + glyph.width);
        // The letter shows something when one of its glyphs does.
        whole.empty &= glyph.empty;
        (whole.x, whole.width) = (x, end - x);
    }
    whole.text = replacement.into();
    whole.in_place_of_a_space = in_place_of_a_space;
    whole.turned = turned;
    glyphs.push(whole);
    Ok(())
}

/// The East Asian font draws every letter it shows.
fn has_an_outline(glyph: &Glyph) -> Result<(), Wrong> {
    let visible = glyph
        .text
        .chars()
        .any(|c| !c.is_whitespace() && !draws_nothing(c) && !is_blank_sign(c));
    if glyph.every_letter_drawn && glyph.empty && visible {
        return Err("a glyph has no outline");
    }
    Ok(())
}

/// Signs which show an empty place.
fn is_blank_sign(character: char) -> bool {
    matches!(
        character,
        '\u{115f}' | '\u{1160}' | '\u{2800}' | '\u{3164}' | '\u{ffa0}'
    )
}

/// Whether two texts hold the same characters in the same order.
fn same_in_order(one: &str, other: &str, decomposed: bool) -> bool {
    let (one, other) = (compared(one, decomposed), compared(other, decomposed));
    one.len() == other.len() && one.into_iter().zip(other).all(|(a, b)| alike(a, b))
}

/// Whether a glyph of several characters holds the text, in order, and either
/// nothing further but marks and spaces or the text is only marks. A glyph can be
/// the first part of a longer letter seen earlier, whose text the map gives that
/// glyph.
fn with_marks_more(glyph: &str, replacement: &str, decomposed: bool) -> bool {
    let held = compared(glyph, decomposed);
    let wanted = compared(replacement, decomposed);
    if glyph.chars().nth(1).is_none() || wanted.is_empty() {
        return false;
    }
    let only_marks = wanted.iter().all(|&c| is_mark(c));
    let mut wanted = wanted.into_iter().peekable();
    let mut further = Vec::new();
    for found in held {
        if wanted
            .next_if(|&character| alike(character, found))
            .is_none()
        {
            further.push(found);
        }
    }
    wanted.next().is_none()
        && (only_marks || further.into_iter().all(|c| c.is_whitespace() || is_mark(c)))
}

fn is_mark(character: char) -> bool {
    GeneralCategoryGroup::Mark.contains(CodePointMapData::<GeneralCategory>::new().get(character))
}

/// Which characters of a text start a letter, what direction each has, and
/// which of them go back to the direction of the paragraph at the end of a line.
fn analysed(text: &str, direction: BaseDirection) -> Analysis {
    let mut analysis = Analysis::new();
    let options = AnalysisOptions {
        base_direction: direction,
        ..AnalysisOptions::default()
    };
    Analyzer::new().analyze(
        text,
        &options,
        &mut analysis,
        &AnalysisDataSources::default(),
    );
    analysis
}

/// Whether several glyphs are one letter of the East Asian or emoji file and
/// the text is what they show. The writing library gives each of them the text
/// of a whole letter, so their texts say which characters take part and not how
/// often. Only one letter can be read this way, and no ASCII letter or digit
/// but that of a key cap.
fn one_letter(glyphs: &[Glyph], replacement: &str) -> bool {
    let letters = analysed(replacement, BaseDirection::Ltr);
    if !glyphs.iter().all(|glyph| glyph.kept)
        || glyphs.len() > MOST_CHARACTERS_IN_A_CLUSTER
        // A digit in a key cap is the one ASCII digit of a letter of more
        // glyphs.
        || !replacement.contains('\u{20e3}')
            && replacement.chars().any(|c| c.is_ascii_alphanumeric())
        || letters
            .char_info()
            .iter()
            .skip(1)
            .any(|character| character.is_grapheme_start())
    {
        return false;
    }
    // A text of more characters which several glyphs carry is the text of one
    // letter, so it counts once.
    let mut seen = HashSet::new();
    let counted: Vec<&str> = glyphs
        .iter()
        .map(|glyph| &*glyph.text)
        .filter(|text| text.chars().nth(1).is_none() || seen.insert(*text))
        .collect();
    [false, true].into_iter().any(|decomposed| {
        let whole = compared(replacement, decomposed);
        let parts: Vec<Vec<char>> = glyphs
            .iter()
            .map(|glyph| compared(&glyph.text, decomposed))
            .collect();
        // No more glyphs than characters, every character as often among the
        // texts of the glyphs, and every glyph with one of them.
        let mut held: Vec<char> = counted
            .iter()
            .flat_map(|text| compared(text, decomposed))
            .collect();
        glyphs.len()
            <= replacement
                .chars()
                .count()
                .max(compared(replacement, true).len())
            && whole.iter().all(|&character| {
                let found = held.iter().position(|&found| alike(character, found));
                found.map(|found| held.swap_remove(found)).is_some()
            })
            && parts.iter().all(|part| {
                part.is_empty()
                    || part
                        .iter()
                        .any(|&found| whole.iter().any(|&character| alike(character, found)))
            })
    })
}

/// A tag of one line of the input.
struct Element {
    kind: Vec<u8>,
    title: Option<String>,
    parts: Vec<Part>,
}

struct Part {
    page: usize,
    marked: usize,
    /// The replacement text of a right-to-left line, with the number of the
    /// object which holds it.
    reading: Option<String>,
    /// The number of the object which the parent tree has to name.
    owner: usize,
}

fn tags(
    file: &mut File<'_>,
    at: &Value,
    pages: &[Page],
    language: &str,
) -> Result<Vec<Element>, Wrong> {
    let root = file.dict(at)?;
    only(
        &root,
        &["Type", "RoleMap", "K", "ParentTree", "ParentTreeNextKey"],
    )?;
    named(&root, "Type", "StructTreeRoot")?;
    if whole(entry(&root, "ParentTreeNextKey")?)? != pages.len() {
        return Err("the parent tree differs from the tags");
    }
    {
        let roles = entry(&root, "RoleMap")?;
        let written = [
            ("Datetime", "Span"),
            ("Terms", "Part"),
            ("Title", "P"),
            ("Strong", "Span"),
            ("Em", "Span"),
        ];
        let same = matches!(roles, Value::Dict(roles) if roles.len() == written.len()
        && written.iter().all(|&(role, kind)| {
            roles.get(role.as_bytes()).is_some_and(|found| is_name(found, kind))
        }));
        if !same {
            return Err("the tags have other roles");
        }
    }
    let [document_at] = items(entry(&root, "K")?)? else {
        return Err("the tags have not one document");
    };
    let document = file.dict(document_at)?;
    only(&document, &["Type", "S", "P", "Lang", "K"])?;
    named(&document, "S", "Document")?;
    child_of(&document, at)?;
    if text(entry(&document, "Lang")?)? != language {
        return Err("the tags have another language");
    }

    let page_of: HashMap<usize, usize> = pages
        .iter()
        .enumerate()
        .map(|(index, page)| (page.number, index))
        .collect();
    let page = |value: &Value| match value {
        Value::Reference(number) => page_of
            .get(number)
            .copied()
            .ok_or("a tag names no page of the file"),
        _ => Err("a reference is expected"),
    };

    let mut seen = HashSet::new();
    let mut elements = Vec::new();
    for at in items(entry(&document, "K")?)? {
        let Value::Reference(number) = at else {
            return Err("a reference is expected");
        };
        if !seen.insert(*number) {
            return Err("a tag stands twice");
        }
        let dict = file.dict(at)?;
        only(&dict, &["Type", "S", "P", "T", "K", "Pg"])?;
        child_of(&dict, document_at)?;
        let Value::Name(kind) = entry(&dict, "S")? else {
            return Err("a tag has no kind");
        };
        let mut element = Element {
            kind: kind.clone(),
            title: dict.get(b"T".as_slice()).map(text).transpose()?,
            parts: Vec::new(),
        };
        let own_page = dict.get(b"Pg".as_slice()).map(page).transpose()?;
        let kids = match dict.get(b"K".as_slice()) {
            None => &[][..],
            Some(kids) => items(kids)?,
        };
        for kid in kids {
            let part = match kid {
                Value::Number(_) => Part {
                    page: own_page.ok_or("a tag names no page")?,
                    marked: whole(kid)?,
                    reading: None,
                    owner: *number,
                },
                Value::Dict(reference) => {
                    only(reference, &["Type", "Pg", "MCID"])?;
                    named(reference, "Type", "MCR")?;
                    Part {
                        page: page(entry(reference, "Pg")?)?,
                        marked: whole(entry(reference, "MCID")?)?,
                        reading: None,
                        owner: *number,
                    }
                }
                Value::Reference(span_number) => {
                    if !seen.insert(*span_number) {
                        return Err("a tag stands twice");
                    }
                    let span = file.dict(kid)?;
                    only(&span, &["Type", "S", "P", "ActualText", "K", "Pg"])?;
                    named(&span, "S", "Span")?;
                    child_of(&span, at)?;
                    let [marked] = items(entry(&span, "K")?)? else {
                        return Err("a line has not one marked sequence");
                    };
                    let (on, marked) = match marked {
                        Value::Dict(reference) => {
                            only(reference, &["Type", "Pg", "MCID"])?;
                            (entry(reference, "Pg")?, entry(reference, "MCID")?)
                        }
                        marked => (entry(&span, "Pg")?, marked),
                    };
                    Part {
                        page: page(on)?,
                        marked: whole(marked)?,
                        reading: Some(text(entry(&span, "ActualText")?)?),
                        owner: *span_number,
                    }
                }
                _ => return Err("a tag holds something else"),
            };
            element.parts.push(part);
        }
        elements.push(element);
    }

    // Every marked sequence of every page is held by exactly one tag.
    let mut held = HashMap::new();
    for part in elements.iter().flat_map(|element| &element.parts) {
        let exists = pages
            .get(part.page)
            .is_some_and(|page| part.marked < page.marked.len());
        if !exists || held.insert((part.page, part.marked), part.owner).is_some() {
            return Err("a tag holds a marked sequence which is not its own");
        }
    }
    if held.len() != pages.iter().map(|page| page.marked.len()).sum::<usize>() {
        return Err("a page holds text which no tag holds");
    }
    parent_tree(file, entry(&root, "ParentTree")?, pages, &held)?;
    Ok(elements)
}

/// A tag names the tag which holds it.
fn child_of(tag: &Dict, parent: &Value) -> Result<(), Wrong> {
    named(tag, "Type", "StructElem")?;
    if entry(tag, "P")? == parent {
        Ok(())
    } else {
        Err("a tag names another parent")
    }
}

/// The parent tree names for every marked sequence the tag which holds it.
fn parent_tree(
    file: &mut File<'_>,
    tree: &Value,
    pages: &[Page],
    held: &HashMap<(usize, usize), usize>,
) -> Result<(), Wrong> {
    const WRONG: Wrong = "the parent tree differs from the tags";
    let Value::Dict(tree) = tree else {
        return Err(WRONG);
    };
    only(tree, &["Nums"])?;
    let numbers = items(entry(tree, "Nums")?)?;
    // One list for each page, with the keys counting up from nothing.
    if numbers.len() != 2 * pages.len() {
        return Err(WRONG);
    }
    let mut lists = Vec::new();
    for (index, pair) in numbers.chunks(2).enumerate() {
        let [key, list] = pair else {
            return Err(WRONG);
        };
        if whole(key)? != index {
            return Err(WRONG);
        }
        lists.push(file.array(list)?);
    }
    for (index, page) in pages.iter().enumerate() {
        let list = lists.get(page.key).ok_or(WRONG)?;
        let same = list.len() == page.marked.len()
            && list.iter().enumerate().all(|(marked, owner)| {
                matches!(owner, Value::Reference(number) if held.get(&(index, marked)) == Some(number))
            });
        if !same {
            return Err(WRONG);
        }
    }
    Ok(())
}

/// The printed line which is being read, from left to right.
struct Row {
    page: usize,
    /// Where it stands, known for sure once a glyph without a mark stands there.
    y: f32,
    settled: bool,
    /// Where the printed line above it on the page stands.
    above: f32,
    size: f32,
    /// The left edge of the leftmost glyph, the right edge of the rightmost one
    /// which shows something and that of the rightmost of all.
    left: f32,
    shown_right: f32,
    right: f32,
    /// The last glyph, and whether it is a sign which takes no room.
    before: f32,
    after_a_sign: Option<bool>,
    /// The last glyph which takes room: its place, width, whether it is a space
    /// and how wide a gap its font may leave after it.
    room: Option<(f32, f32, bool, f32)>,
}

impl Row {
    fn new(page: usize, glyph: &Glyph, above: f32) -> Self {
        Self {
            page,
            y: glyph.y,
            settled: false,
            above,
            size: glyph.size,
            left: f32::MAX,
            shown_right: f32::MIN,
            right: f32::MIN,
            before: f32::MIN,
            after_a_sign: None,
            room: None,
        }
    }

    /// A printed line starts at the left margin or ends at the right one.
    fn ends(&self) -> Result<(), Wrong> {
        let edge = PAGE_WIDTH - MARGIN;
        // A mark at the start hangs beside the margin.
        let at_left = (MARGIN - self.size..=MARGIN + AT_THE_MARGIN).contains(&self.left);
        let at_right =
            self.shown_right <= edge + AT_THE_MARGIN && self.right >= edge - AT_THE_MARGIN;
        if at_left || at_right {
            Ok(())
        } else {
            Err(MOVED)
        }
    }

    /// Whether a glyph stands where the writer puts it after those read before.
    fn take(&mut self, glyph: &Glyph) -> Result<(), Wrong> {
        let size = glyph.size;
        let marked = glyph.text.chars().any(is_mark);
        let nothing = glyph.text.chars().all(draws_nothing);
        let space = matches!(&*glyph.text, " " | "\u{a0}");
        if !marked {
            let off = self.settled && (glyph.y - self.y).abs() > 0.02;
            let high = glyph.y - self.above < NEXT_LINE * size;
            if off || high {
                return Err(MOVED);
            }
            (self.y, self.settled) = (glyph.y, true);
        }
        if let Some(in_place_of_a_space) = self.after_a_sign
            && glyph.x > self.before + NEXT_TO_NO_WIDTH * size
        {
            return Err(if in_place_of_a_space {
                "replacement text differs from its glyphs"
            } else {
                MOVED
            });
        }
        // The Armenian exclamation, emphasis and question marks.
        let hanging = matches!(&*glyph.text, "\u{55b}" | "\u{55c}" | "\u{55e}");
        let closer = if hanging {
            HANGING
        } else if glyph
            .text
            .starts_with(|c| ('\u{1200}'..='\u{139f}').contains(&c))
        {
            KERNED_UNDER
        } else {
            CLOSER
        } * size;
        // Steps which lead back to a place can miss it by their rounding.
        if glyph.x < self.before - ROUNDING - if marked || hanging { closer } else { 0.0 } {
            return Err(MOVED);
        }
        if let Some((x, width, after_a_space, widest)) = self.room {
            let gap = glyph.x - (x + width);
            let room = glyph.x - x;
            let narrow = if after_a_space {
                room < LEAST_ROOM * size - ROUNDING
            } else {
                gap < -closer - ROUNDING || !hanging && room < NARROWEST * width - ROUNDING
            };
            // A glyph with a mark can be moved over the one before it.
            if gap > widest * size + ROUNDING
                || narrow && !marked
                || marked && gap < -closer - ROUNDING && !after_a_space
            {
                return Err(MOVED);
            }
        }
        self.left = self.left.min(glyph.x);
        self.right = self.right.max(glyph.x + glyph.width);
        if !glyph
            .text
            .chars()
            .all(|c| c.is_whitespace() || draws_nothing(c))
        {
            self.shown_right = self.shown_right.max(glyph.x + glyph.width);
        }
        self.before = glyph.x;
        self.after_a_sign = nothing.then_some(glyph.in_place_of_a_space);
        // A glyph a font unit wide, as a mark of a shared letter, and a sign
        // which takes no room leave the room of the letter before them.
        if !nothing && glyph.width > 0.01 * size {
            let widest = if DecomposingNormalizer::new_nfkd()
                .normalize(&glyph.text)
                .chars()
                .any(|c| matches!(c, '\u{303}' | '\u{30c}' | '\u{f3c}'))
            {
                WIDEST_GAP_AFTER_A_MARK
            } else {
                WIDEST_GAP
            };
            self.room = Some((glyph.x, glyph.width, space, widest));
        }
        Ok(())
    }
}

/// Put a glyph on the printed line it belongs to: the one read before, or one
/// which stands lower, or on a later page. Every line of the text starts a new
/// printed line.
fn stand(row: &mut Option<Row>, page: usize, glyph: &Glyph, starts: bool) -> Result<(), Wrong> {
    let mut above = f32::MIN;
    let next = match row {
        None => true,
        Some(row) if page != row.page => {
            if page < row.page {
                return Err(MOVED);
            }
            true
        }
        Some(row) => {
            let down = glyph.y - row.y;
            // A mark can lift the first glyph of a line, whose baseline is then
            // held to the line above by the glyphs after it.
            let lifted = down > OFF_THE_LINE * glyph.size && glyph.text.chars().any(is_mark);
            let next = down >= NEXT_LINE * glyph.size || lifted;
            if !next && (starts || down.abs() > OFF_THE_LINE * glyph.size) {
                return Err(MOVED);
            }
            if next {
                above = if row.settled { row.y } else { row.above };
            }
            next
        }
    };
    if next && let Some(row) = row.replace(Row::new(page, glyph, above)) {
        row.ends()?;
    }
    row.as_mut().map_or(Ok(()), |row| row.take(glyph))
}

/// What a first glyph of a letter which is shared out among several glyphs is
/// followed by, for each such glyph of the file.
type Letters = HashMap<(usize, u16), Vec<Rc<str>>>;

/// The writer draws a letter of several characters as a whole with its first
/// glyph and gives each further character an empty glyph. So a first glyph has
/// the same ones beside it wherever it stands. Exchanged for the first glyph of
/// another letter with the same first character, it has not.
fn same_letters(glyphs: &[&Glyph], mixed: bool, letters: &mut Letters) -> Result<(), Wrong> {
    let classes = CodePointMapData::<BidiClass>::new();
    let scripts = CodePointMapData::<Script>::new();
    let never_drawn = CodePointSetData::new::<DefaultIgnorableCodePoint>();
    // A mark of an override turns a line so that the further glyphs stand on the
    // other side.
    if glyphs
        .iter()
        .any(|glyph| glyph.text.contains(['\u{202d}', '\u{202e}']))
    {
        return Ok(());
    }
    let turned = |glyph: &Glyph| {
        glyph
            .text
            .chars()
            .next()
            .and_then(|first| match classes.get(first) {
                BidiClass::LeftToRight => Some(false),
                BidiClass::RightToLeft | BidiClass::ArabicLetter => Some(true),
                _ => None,
            })
    };
    let categories = CodePointMapData::<GeneralCategory>::new();
    for (at, glyph) in glyphs.iter().enumerate() {
        let Some(first) = glyph.text.chars().next() else {
            continue;
        };
        if glyph.empty || glyph.kept {
            continue;
        }
        // In a line without right-to-left text the further glyphs follow their
        // letter. In a line with it, only a letter says on which side they are.
        let right_to_left = if mixed {
            match turned(glyph) {
                Some(side) if GeneralCategoryGroup::Letter.contains(categories.get(first)) => side,
                _ => continue,
            }
        } else {
            false
        };
        let further = |other: &&&Glyph| {
            other.empty
                && other.font == glyph.font
                && other
                    .text
                    .chars()
                    .any(|c| !c.is_whitespace() && !draws_nothing(c) && !never_drawn.contains(c))
                && other.text.chars().all(|c| {
                    let script = scripts.get(c);
                    script == Script::Inherited || script == scripts.get(first)
                })
        };
        // The further glyphs, from the letter outwards, and what follows them.
        let mut outwards: Box<dyn Iterator<Item = &&Glyph>> = if right_to_left {
            Box::new(glyphs.get(..at).unwrap_or_default().iter().rev())
        } else {
            Box::new(glyphs.get(at + 1..).unwrap_or_default().iter())
        };
        let mut beside: Vec<Rc<str>> = Vec::new();
        let beyond = loop {
            match outwards.next() {
                Some(other) if further(&other) => beside.push(other.text.clone()),
                beyond => break beyond,
            }
        };
        // Where a letter of the other direction stands next to them, they can
        // be its own.
        if mixed
            && !beside.is_empty()
            && beyond.is_some_and(|other| {
                !other.text.chars().all(char::is_whitespace) && turned(other) != Some(right_to_left)
            })
        {
            continue;
        }
        // A joiner or a second spelling of a mark can change their order.
        beside.sort_unstable();
        let known = letters
            .entry((glyph.font, glyph.code))
            .or_insert_with(|| beside.clone());
        if *known != beside {
            return Err("a letter is not drawn as elsewhere");
        }
    }
    Ok(())
}

/// Whether a character shows something.
fn shows(character: char) -> bool {
    !character.is_whitespace()
        && !draws_nothing(character)
        && !is_blank_sign(character)
        && !CodePointSetData::new::<DefaultIgnorableCodePoint>().contains(character)
}

/// A glyph without an outline which carries something visible is a further
/// character of a letter. So it stands beside the glyph which draws the letter,
/// after it from left to right and before it from right to left, with only other
/// such glyphs and joiners between. Which way its letter runs, a character
/// without a direction of its own does not say.
fn every_empty_glyph_follows_its_letter(glyphs: &[&Glyph]) -> Result<(), Wrong> {
    const WRONG: Wrong = "a letter without an outline stands on its own";
    let classes = CodePointMapData::<BidiClass>::new();
    // A mark of an override turns a line, and with it the side.
    let overridden = glyphs
        .iter()
        .any(|glyph| glyph.text.contains(['\u{202d}', '\u{202e}']));
    let further = |glyph: &Glyph| glyph.empty && !glyph.kept && glyph.text.chars().any(shows);
    // The run found last around an empty glyph, apart for thin marks and for the
    // others. It holds for each further glyph in it, so that no run is walked
    // again for each of its glyphs.
    let mut runs = [0..0, 0..0];
    for (at, glyph) in glyphs.iter().enumerate() {
        if !further(glyph) {
            continue;
        }
        let side = glyph
            .text
            .chars()
            .find_map(|character| match classes.get(character) {
                BidiClass::LeftToRight => Some(false),
                BidiClass::RightToLeft | BidiClass::ArabicLetter => Some(true),
                _ => None,
            });
        let (before, after) = match side {
            Some(right_to_left) if !overridden => (!right_to_left, right_to_left),
            _ => (true, true),
        };
        // A mark without a width of its own can also stand on what draws
        // nothing: a space, or a joiner which starts a line.
        let thin_mark = glyph.width <= least_width(glyph.size) && glyph.text.chars().all(is_mark);
        // Whether another glyph can stand between a letter and this one.
        let between = |other: &Glyph| {
            other.empty
                && !other.text.chars().all(char::is_whitespace)
                && (further(other) && other.font == glyph.font
                    || !thin_mark && !other.text.chars().any(shows))
        };
        // The glyphs which belong to the same letter as this one.
        let run = &mut runs[usize::from(thin_mark)];
        if !run.contains(&at) {
            let behind = glyphs.get(..at).unwrap_or_default().iter().rev();
            let ahead = glyphs.get(at + 1..).unwrap_or_default().iter();
            *run = at - behind.take_while(|other| between(other)).count()
                ..at + 1 + ahead.take_while(|other| between(other)).count();
        }
        let draws = |beside: usize| {
            glyphs
                .get(beside)
                .is_some_and(|letter| draws_for(letter, glyph, run.len()))
        };
        if !(before && run.start.checked_sub(1).is_some_and(draws) || after && draws(run.end)) {
            return Err(WRONG);
        }
    }
    Ok(())
}

/// The room of a mark or joiner which is shared out of a letter: the least a
/// glyph of the writer takes.
fn least_width(size: f32) -> f32 {
    0.0025 * size
}

/// Whether `letter` can draw the character of the empty glyph `further`: it has
/// an outline, is of the same font, and is as wide when the further character
/// takes a width, as the writer shares the width of a letter equally.
fn draws_for(letter: &Glyph, further: &Glyph, glyphs: usize) -> bool {
    // What does not share out evenly goes to one character.
    let least = least_width(further.size);
    let nearly = (glyphs as f32 + 0.5) * 0.001 * further.size;
    // A letter which starts with a mark or joiner has the least width, and the
    // others share its room.
    let takes_none = letter.text.chars().all(|c| is_mark(c) || draws_nothing(c));
    let on_nothing = further.width <= least
        && further.text.chars().all(is_mark)
        && !letter.text.chars().any(shows);
    (!letter.empty || on_nothing)
        && !letter.kept
        && letter.font == further.font
        && (further.width <= least || takes_none || (letter.width - further.width).abs() <= nearly)
}

/// One tagged piece of a line.
struct Shown<'a> {
    /// What the glyphs say, from left to right.
    drawn: String,
    reading: Option<&'a str>,
    /// The glyphs of the East Asian and emoji files which carry, or are read
    /// as, a sign with a mirrored form.
    mirrored: Vec<Sign>,
    /// The left edge of the leftmost glyph which takes a place.
    left: f32,
    /// The right edge of the rightmost glyph which shows something, and of the
    /// rightmost of all. A space can be drawn with a font whose own space is
    /// wider than the room it takes, so the line ends between the two.
    shown_right: f32,
    right: f32,
}

/// Every line in the order of the tags, checked against where it stands.
fn lines(pages: &[Page], elements: &[Element]) -> Result<Vec<ReadLine>, Wrong> {
    let mut lines = Vec::new();
    let mut row: Option<Row> = None;
    let mut letters = Letters::new();
    // One glyph of the East Asian file shows a sign from left to right and its
    // mirrored form from right to left, and carries whichever came first.
    let mut turned = Vec::new();
    let mut carried_from_the_right = HashSet::new();
    let mut titled = false;
    let mut characters = 0;
    for element in elements {
        let mut shown = Vec::new();
        let mut size = None;
        let mut starts = true;
        let mut all = Vec::new();
        for part in &element.parts {
            let glyphs = pages
                .get(part.page)
                .and_then(|page| page.marked.get(part.marked))
                .ok_or("a marked sequence is missing")?;
            let mut piece = Shown {
                drawn: String::new(),
                reading: part.reading.as_deref(),
                mirrored: Vec::new(),
                left: f32::MAX,
                shown_right: f32::MIN,
                right: f32::MIN,
            };
            for glyph in glyphs {
                if size.is_some_and(|size| size != glyph.size) {
                    return Err("a line has two sizes");
                }
                size = Some(glyph.size);
                // Glyphs stand from left to right, lines from the top down.
                // Stacked marks stand anywhere over their letter.
                if glyph.width != 0.0 {
                    stand(&mut row, part.page, glyph, starts)?;
                    starts = false;
                    piece.left = piece.left.min(glyph.x);
                    piece.right = piece.right.max(glyph.x + glyph.width);
                    if !glyph
                        .text
                        .chars()
                        .all(|c| c.is_whitespace() || draws_nothing(c))
                    {
                        piece.shown_right = piece.shown_right.max(glyph.x + glyph.width);
                    }
                }
                all.push(glyph);
                if let Some(character) = glyph.turned {
                    piece.mirrored.push(Sign {
                        character,
                        glyph: (glyph.font, glyph.code),
                        replaced: true,
                    });
                } else if glyph.kept
                    && let Some(character) = only_character(&glyph.text)
                    && mirrored(character).is_some()
                {
                    piece.mirrored.push(Sign {
                        character,
                        glyph: (glyph.font, glyph.code),
                        replaced: false,
                    });
                }
                piece.drawn.push_str(&glyph.text);
                if piece.drawn.len() > 4 * MOST_CHARACTERS_IN_A_LINE {
                    return Err("a line is too long");
                }
            }
            shown.push(piece);
        }
        let mixed = element.parts.iter().any(|part| part.reading.is_some());
        same_letters(&all, mixed, &mut letters)?;
        every_empty_glyph_follows_its_letter(&all)?;
        for (piece, odd) in shown.iter().zip(reads_as_it_stands(&shown)?) {
            for sign in &piece.mirrored {
                let read_so = odd.contains(&sign.character);
                if sign.replaced && !read_so {
                    turned.push(sign.glyph);
                } else if !sign.replaced && read_so {
                    carried_from_the_right.insert(sign.glyph);
                }
            }
        }
        let line: String = shown
            .iter()
            .map(|piece| piece.reading.unwrap_or(&piece.drawn))
            .collect();
        let length = line.chars().count();
        if length > MOST_CHARACTERS_IN_A_LINE {
            return Err("a line is too long");
        }
        characters += length;
        if characters > MOST_CHARACTERS {
            return Err("too many characters");
        }
        lines.push(read_line(element, line, size, &mut titled)?);
    }
    if let Some(row) = row {
        row.ends()?;
    }
    if turned
        .iter()
        .any(|glyph| !carried_from_the_right.contains(glyph))
    {
        return Err("replacement text differs from its glyphs");
    }
    Ok(lines)
}

/// Whether the glyphs of the right-to-left pieces of a line stand in the order
/// in which their replacement text is shown, by the rules of Unicode for text
/// of two directions. The line runs from right to left when its pieces end at
/// the right margin, and from left to right when they start at the left one.
///
/// Answers, for each piece, the characters which are read from right to left.
fn reads_as_it_stands(pieces: &[Shown<'_>]) -> Result<Vec<HashSet<char>>, Wrong> {
    const WRONG: Wrong = "a line differs from its glyphs";
    let mut from_right_to_left = vec![HashSet::new(); pieces.len()];
    if pieces.iter().all(|piece| piece.reading.is_none()) {
        return Ok(from_right_to_left);
    }
    let mut paragraph = String::new();
    let mut spans = Vec::new();
    for piece in pieces {
        let from = paragraph.chars().count();
        paragraph.push_str(piece.reading.unwrap_or(&piece.drawn));
        spans.push(from..paragraph.chars().count());
    }
    if paragraph.chars().count() > MOST_CHARACTERS_IN_A_LINE {
        return Err("a line is too long");
    }
    let read = || {
        pieces
            .iter()
            .zip(&spans)
            .filter(|(piece, _)| piece.reading.is_some())
    };
    for (piece, _) in read() {
        let reading = piece.reading.unwrap_or_default();
        if !same_characters(&piece.drawn, reading) {
            return Err(WRONG);
        }
    }
    let at_left = read().all(|(piece, _)| (piece.left - MARGIN).abs() <= AT_THE_MARGIN);
    let edge = PAGE_WIDTH - MARGIN;
    let at_right = read().all(|(piece, _)| {
        piece.shown_right <= edge + AT_THE_MARGIN && piece.right >= edge - AT_THE_MARGIN
    });
    let characters: Vec<char> = paragraph.chars().collect();
    let analysis = [
        (at_right, BaseDirection::Rtl),
        (at_left, BaseDirection::Ltr),
    ]
    .into_iter()
    .filter(|&(possible, _)| possible)
    .map(|(_, direction)| analysed(&paragraph, direction))
    .find(|analysis| {
        read()
            .all(|(piece, span)| stands_as_shown(&piece.drawn, &characters, span.clone(), analysis))
    })
    .ok_or("right-to-left text stands in the wrong places")?;
    for ((piece, span), found) in pieces.iter().zip(spans).zip(&mut from_right_to_left) {
        if piece.reading.is_some() {
            for at in span {
                let level = analysis
                    .bidi_levels()
                    .get(at)
                    .map_or(analysis.paragraph_level(), |level| *level);
                if level.to_u8() % 2 == 1 {
                    found.extend(characters.get(at));
                }
            }
        }
    }
    Ok(from_right_to_left)
}

/// Whether the glyphs give the letters of one printed line in the order in which
/// they are shown. The characters of one letter are compared in any order: the
/// writer draws them in either.
fn stands_as_shown(
    drawn: &str,
    paragraph: &[char],
    span: std::ops::Range<usize>,
    analysis: &Analysis,
) -> bool {
    let info = analysis.char_info();
    let base = analysis.paragraph_level();
    let level = |at: usize| {
        analysis
            .bidi_levels()
            .get(at)
            .copied()
            .unwrap_or(base)
            .to_u8()
    };
    // Each letter with its level. The white space which ends a line takes the
    // level of the paragraph.
    let mut trailing = span.end;
    while trailing > span.start
        && info
            .get(trailing - 1)
            .is_some_and(|info| info.is_bidi_reset_at_line_end())
    {
        trailing -= 1;
    }
    let mut letters: Vec<(u8, String)> = Vec::new();
    for at in span.clone() {
        let Some(&character) = paragraph.get(at) else {
            return false;
        };
        let starts = info.get(at).is_some_and(|info| info.is_grapheme_start());
        match letters.last_mut() {
            Some((_, letter)) if !starts && at != trailing => letter.push(character),
            _ => {
                let level = if at >= trailing {
                    base.to_u8()
                } else {
                    level(at)
                };
                letters.push((level, character.to_string()));
            }
        }
    }
    let highest = letters.iter().map(|(level, _)| *level).max().unwrap_or(0);
    for turned in (1..=highest).rev() {
        for run in letters.chunk_by_mut(|one, other| (one.0 >= turned) == (other.0 >= turned)) {
            if run.first().is_some_and(|(level, _)| *level >= turned) {
                run.reverse();
            }
        }
    }
    [false, true].into_iter().any(|decomposed| {
        let page = compared(drawn, decomposed);
        let mut rest = &page[..];
        letters.iter().all(|(_, letter)| {
            let wanted = compared(letter, decomposed);
            let Some((found, after)) = rest.split_at_checked(wanted.len()) else {
                return false;
            };
            rest = after;
            same_in_any_order(found.to_vec(), wanted)
        }) && rest.is_empty()
    })
}

/// The style of a line, from the size of its glyphs, which the kind of its tag
/// has to fit.
fn read_line(
    element: &Element,
    text: String,
    size: Option<f32>,
    titled: &mut bool,
) -> Result<ReadLine, Wrong> {
    const WRONG: Wrong = "a tag does not fit its line";
    let kind = element.kind.as_slice();
    let style = match size {
        None => {
            let style = match kind {
                b"Div" => Style::Title,
                b"Sect" => Style::Heading,
                b"P" => Style::Body,
                _ => return Err(WRONG),
            };
            if !element.parts.is_empty() || element.title.is_some() {
                return Err(WRONG);
            }
            return Ok(ReadLine {
                style,
                text: String::new(),
            });
        }
        Some(size) => [Style::Title, Style::Heading, Style::Body]
            .into_iter()
            .find(|&style| layout::size(style) == size)
            .ok_or(WRONG)?,
    };
    let expected: &[u8] = match style {
        Style::Title => b"H1",
        Style::Heading if *titled => b"H2",
        Style::Heading => b"H1",
        Style::Body => b"P",
    };
    let title = (style != Style::Body).then_some(text.as_str());
    if kind != expected || element.title.as_deref() != title || text.trim().is_empty() {
        return Err(WRONG);
    }
    *titled |= style == Style::Title;
    Ok(ReadLine { style, text })
}

/// The outline holds the titles and headings, or the title of the document when
/// there is none.
fn outlines(
    file: &mut File<'_>,
    at: &Value,
    pages: &[Page],
    lines: &[ReadLine],
    title: &str,
) -> Result<(), Wrong> {
    const WRONG: Wrong = "the outline differs from the headings";
    let outline = file.dict(at)?;
    only(&outline, &["Type", "First", "Last", "Count"])?;
    let mut expected: Vec<&str> = lines
        .iter()
        .filter(|line| line.style != Style::Body && !line.text.is_empty())
        .map(|line| line.text.as_str())
        .collect();
    if expected.is_empty() {
        expected.push(title);
    }
    let mut next = Some(entry(&outline, "First")?.clone());
    let mut seen = HashSet::new();
    let mut before: Option<Value> = None;
    for heading in &expected {
        let item_at = next.ok_or(WRONG)?;
        if !matches!(item_at, Value::Reference(number) if seen.insert(number)) {
            return Err(WRONG);
        }
        let item = file.dict(&item_at)?;
        only(&item, &["Parent", "Next", "Prev", "Title", "Dest"])?;
        if text(entry(&item, "Title")?)? != *heading
            || entry(&item, "Parent")? != at
            || item.get(b"Prev".as_slice()) != before.as_ref()
        {
            return Err(WRONG);
        }
        // The top of a line on a page of the file, at the left margin, and no
        // zoom.
        let place = file.array(entry(&item, "Dest")?)?;
        let [Value::Reference(page), kind, left, top, zoom] = &place[..] else {
            return Err(WRONG);
        };
        if !pages.iter().any(|known| known.number == *page)
            || !is_name(kind, "XYZ")
            || number(left)? != MARGIN
            || !(0.0..=PAGE_HEIGHT).contains(&number(top)?)
            || number(zoom)? != 0.0
        {
            return Err(WRONG);
        }
        before = Some(item_at);
        next = item.get(b"Next".as_slice()).cloned();
    }
    if next.is_some()
        || before.as_ref() != Some(entry(&outline, "Last")?)
        || whole(entry(&outline, "Count")?)? != expected.len()
    {
        return Err(WRONG);
    }
    named(&outline, "Type", "Outlines")
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};
    use std::rc::Rc;

    use super::{
        Count, Drawing, Glyph, MOVED, PageFont, ROUNDING, Value, show, stand, widths_of_cff,
    };

    fn glyph(x: f32, y: f32, text: &str) -> Glyph {
        Glyph {
            x,
            y,
            size: 10.0,
            width: 5.0,
            text: text.into(),
            kept: false,
            font: 0,
            code: 0,
            empty: false,
            every_letter_drawn: false,
            in_place_of_a_space: false,
            turned: None,
        }
    }

    #[test]
    fn a_line_behind_a_lifted_glyph_keeps_the_size_from_the_line_above() {
        let glyphs = |baseline: f32| {
            let mut row = None;
            stand(&mut row, 0, &glyph(72.0, 100.0, "a"), true)?;
            stand(&mut row, 0, &glyph(72.0, 108.0, "x\u{301}"), true)?;
            stand(&mut row, 0, &glyph(77.0, baseline, "b"), false)
        };
        assert_eq!(glyphs(113.0), Ok(()));
        assert_eq!(glyphs(108.0), Err(MOVED));
    }

    #[test]
    fn places_add_up_without_loss_over_many_steps() {
        let font = PageFont {
            number: 0,
            // A sign which draws nothing, has no width and may stand anywhere.
            texts: HashMap::from([(1, Rc::from("\u{200b}")), (2, Rc::from("a"))]),
            widths: HashMap::from([(2, 500.0)]),
            empty: HashSet::from([1]),
            every_letter_drawn: false,
            kept: false,
        };
        // Far out in many steps and back: with 32 bits the place is missed.
        let mut shown = Vec::new();
        for step in [-9999.0, 9999.0] {
            for _ in 0..5_000 {
                shown.extend([Value::Number(step), Value::Text(vec![0, 1])]);
            }
        }
        shown.push(Value::Text(vec![0, 2]));
        let mut state = Drawing {
            font: Some((&font, 11.0)),
            place: Some((100.0, 100.0)),
            ..Drawing::default()
        };
        let mut glyphs = Vec::new();
        show(&shown, &mut state, &mut glyphs, &mut Count::default()).expect("shown");
        let last = glyphs.last().expect("a glyph");
        assert!((last.x - 100.0).abs() < ROUNDING, "{}", last.x);
    }

    /// A CFF program of one glyph which draws nothing, keyed by character
    /// numbers or not, with or without one subroutine.
    fn program(keyed: bool, subroutines: bool) -> Vec<u8> {
        let index = |items: &[&[u8]]| {
            let mut index = u16::try_from(items.len())
                .expect("few")
                .to_be_bytes()
                .to_vec();
            if !items.is_empty() {
                index.push(1);
                let mut offset = 1;
                index.push(offset);
                for item in items {
                    offset += u8::try_from(item.len()).expect("short");
                    index.push(offset);
                }
                index.extend(items.concat());
            }
            index
        };
        let number = |value: usize| {
            let value = u16::try_from(value).expect("near").to_be_bytes();
            [&[28_u8][..], &value].concat()
        };
        let name = index(&[b"A"]);
        let strings = index(&[]);
        let global: &[&[u8]] = if subroutines { &[&[11]] } else { &[] };
        let global = index(global);
        // What follows the global subroutines: the array of the one font, the
        // font of every glyph, the number of the first glyph, the private
        // entries of the font and the glyphs. Where each starts depends on the
        // top dictionary, whose numbers all take three bytes.
        let top = |rest: usize| {
            let mut top = Vec::new();
            if keyed {
                top.extend([number(0), number(0), number(0), vec![12, 30]].concat());
                top.extend([number(rest), vec![12, 36]].concat());
                top.extend([number(rest + 12), vec![12, 37]].concat());
                top.extend([number(rest + 20), vec![15]].concat());
            }
            top.extend([number(rest + 23), vec![17]].concat());
            top
        };
        let before =
            |top: &[u8]| [&[1, 0, 4, 1][..], &name, &index(&[top]), &strings, &global].concat();
        let rest = before(&top(0)).len();
        // The private entries are a default width of nothing.
        let font = [number(2), number(rest + 21), vec![18]].concat();
        [
            before(&top(rest)),
            index(&[&font]),
            vec![3, 0, 1, 0, 0, 0, 0, 1],
            vec![0],
            vec![139, 20],
            index(&[&[14]]),
        ]
        .concat()
    }

    fn check(program: &[u8]) -> Result<HashSet<u16>, &'static str> {
        widths_of_cff(
            program,
            &HashMap::from([(0, Rc::from(" "))]),
            &HashMap::new(),
        )
        .map(|(empty, _)| empty)
    }

    #[test]
    fn a_cff_program_is_keyed_by_character_numbers_and_has_no_subroutines() {
        assert_eq!(check(&program(true, false)), Ok(HashSet::from([0])));
        assert_eq!(
            check(&program(false, false)),
            Err("a font program is not keyed by character numbers")
        );
        assert_eq!(
            check(&program(true, true)),
            Err("a font program has subroutines")
        );
    }
}
