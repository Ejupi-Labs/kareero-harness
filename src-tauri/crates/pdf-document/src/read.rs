//! What a file of this writer says: every line with its style, the language and
//! the number of pages. Anything in the file which the writer does not write is
//! a refusal. See `specs/share-documents-as-pdf/contracts/read-a-prepared-pdf.md`.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

use icu_normalizer::DecomposingNormalizer;
use icu_properties::CodePointMapData;
use icu_properties::props::{BidiMirroringGlyph, GeneralCategory, GeneralCategoryGroup};
use parley_engine::{Analysis, AnalysisDataSources, AnalysisOptions, Analyzer, BaseDirection};
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, GlyphId, MetadataProvider, Tag};
use write_fonts::FontBuilder;

use crate::fonts::kept_as_they_are;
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
/// How far a glyph may start before the end of the one it follows, as a part of
/// its size: what a font moves together when it kerns two letters.
const CLOSER: f32 = 0.25;
/// How far the outline of a glyph of the East Asian font may reach beyond its
/// width, in thousandths of the size.
const OVER_ITS_WIDTH: f32 = 100.0;
/// How far a line may stand from the margin it starts at, in points.
const AT_THE_MARGIN: f32 = 1.5;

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

    /// The dictionary and the decompressed bytes of a stream.
    fn stream(&mut self, reference: &Value) -> Result<(Dict, Vec<u8>), Wrong> {
        let object = self.object(reference)?;
        let (Value::Dict(dict), Some(bytes)) = (&object.value, object.stream) else {
            return Err("a stream is expected");
        };
        let dict = dict.clone();
        only(
            &dict,
            &["Length", "Length1", "Filter", "Type", "Subtype", "WMode"],
        )?;
        let data = match dict.get(b"Filter".as_slice()) {
            None => bytes.to_vec(),
            Some(filter) if is_name(filter, "FlateDecode") => inflated(bytes)?,
            Some(_) => return Err("a stream has an unknown filter"),
        };
        self.decompressed += data.len();
        if self.decompressed > MOST_IN_ALL {
            return Err("the streams are too large");
        }
        Ok((dict, data))
    }
}

/// The bytes of a compressed stream, which ends where its compressed data ends.
fn inflated(bytes: &[u8]) -> Result<Vec<u8>, Wrong> {
    use miniz_oxide::inflate::stream::{InflateState, inflate};
    use miniz_oxide::{DataFormat, MZFlush, MZStatus};
    const WRONG: Wrong = "a stream cannot be decompressed";
    let mut state = InflateState::new_boxed(DataFormat::Zlib);
    let mut block = vec![0_u8; 32 << 10];
    let (mut data, mut rest) = (Vec::new(), bytes);
    loop {
        let step = inflate(&mut state, rest, &mut block, MZFlush::None);
        rest = rest.get(step.bytes_consumed..).ok_or(WRONG)?;
        data.extend_from_slice(block.get(..step.bytes_written).ok_or(WRONG)?);
        if data.len() > MOST_IN_A_STREAM {
            return Err("a stream is too large");
        }
        match step.status {
            Ok(MZStatus::StreamEnd) if rest.is_empty() => return Ok(data),
            Ok(MZStatus::Ok) if step.bytes_consumed > 0 || step.bytes_written > 0 => {}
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
        Value::Number(number) => Ok(*number as f32),
        _ => Err("a number is expected"),
    }
}

fn whole(value: &Value) -> Result<usize, Wrong> {
    match value {
        Value::Number(number) if *number >= 0.0 && number.fract() == 0.0 && *number < 1e9 => {
            Ok(*number as usize)
        }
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
    let (dict, data) = file.stream(at)?;
    named(&dict, "Subtype", "XML")?;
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
    if unescaped(found_title) != title || unescaped(found_language) != language || rest != expected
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

/// XML text without its character references.
fn unescaped(text: &str) -> String {
    let mut parts = text.split('&');
    let mut plain = parts.next().unwrap_or_default().to_string();
    for part in parts {
        let Some((name, rest)) = part.split_once(';') else {
            plain.push('&');
            plain.push_str(part);
            continue;
        };
        let character = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => name
                .strip_prefix("#x")
                .and_then(|digits| u32::from_str_radix(digits, 16).ok())
                .or_else(|| {
                    name.strip_prefix('#')
                        .and_then(|digits| digits.parse().ok())
                })
                .and_then(char::from_u32),
        };
        plain.extend(character);
        plain.push_str(rest);
    }
    plain
}

/// A font as a page uses it: the text and the width of each code.
struct PageFont {
    texts: HashMap<u16, Rc<str>>,
    widths: HashMap<u16, f32>,
    /// For the East Asian font, how far right the outline of each code reaches,
    /// in thousandths of the size. A code without an outline is left out.
    outlines: Option<HashMap<u16, f32>>,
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
    let kept = [&b"+NotoSansCJK"[..], b"+NotoEmoji"]
        .iter()
        .any(|family| base_font.windows(family.len()).any(|part| part == *family));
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
    if let Some(set) = descriptor.get(b"CIDSet".as_slice()) {
        file.stream(set)?;
    }
    let (_, map) = file.stream(entry(&font, "ToUnicode")?)?;
    let texts = character_map(&map)?;
    let program = if with_outlines_of_truetype {
        "FontFile2"
    } else {
        "FontFile3"
    };
    let (_, program) = file.stream(entry(&descriptor, program)?)?;
    let outlines = if with_outlines_of_truetype {
        widths_of_the_program(&program, &texts, &widths)?;
        None
    } else {
        Some(outlines_of_cff(&program, &texts)?)
    };

    Ok(PageFont {
        texts,
        widths,
        outlines,
        kept,
    })
}

/// Every width of a font with TrueType outlines is the one its program states.
fn widths_of_the_program(
    program: &[u8],
    texts: &HashMap<u16, Rc<str>>,
    widths: &HashMap<u16, f32>,
) -> Result<(), Wrong> {
    const WRONG: Wrong = "a font program cannot be read";
    let font = FontRef::new(program).map_err(|_| WRONG)?;
    let table = |tag: &[u8; 4]| Some(font.table_data(Tag::new(tag))?.as_bytes());
    let number = |tag: &[u8; 4], at: usize| {
        let bytes = table(tag)?.get(at..at + 2)?;
        Some(u16::from_be_bytes(bytes.try_into().ok()?))
    };
    let glyphs = number(b"maxp", 4).ok_or(WRONG)?;
    let units = f32::from(
        number(b"head", 18)
            .filter(|&units| units > 0)
            .ok_or(WRONG)?,
    );
    let last = number(b"hhea", 34)
        .and_then(|metrics| metrics.checked_sub(1))
        .ok_or(WRONG)?;
    if texts
        .keys()
        .chain(widths.keys())
        .any(|&code| code >= glyphs)
    {
        return Err("a glyph is missing from its font");
    }
    for &code in texts.keys() {
        let own = number(b"hmtx", usize::from(code.min(last)) * 4).ok_or(WRONG)?;
        let stated = widths.get(&code).copied().unwrap_or(0.0);
        if (f32::from(own) * 1000.0 / units - stated).abs() > 0.01 {
            return Err("a width differs from its font");
        }
    }
    Ok(())
}

/// The furthest point to the right which an outline reaches.
struct Rightmost(f32);

impl OutlinePen for Rightmost {
    fn move_to(&mut self, x: f32, _: f32) {
        self.0 = self.0.max(x);
    }
    fn line_to(&mut self, x: f32, _: f32) {
        self.0 = self.0.max(x);
    }
    fn quad_to(&mut self, a: f32, _: f32, x: f32, _: f32) {
        self.0 = self.0.max(a).max(x);
    }
    fn curve_to(&mut self, a: f32, _: f32, b: f32, _: f32, x: f32, _: f32) {
        self.0 = self.0.max(a).max(b).max(x);
    }
    fn close(&mut self) {}
}

/// Draw each code of a CFF program, whose glyphs count in thousandths. The
/// outline library takes a whole font, so the program is put into one.
fn outlines_of_cff(
    program: &[u8],
    texts: &HashMap<u16, Rc<str>>,
) -> Result<HashMap<u16, f32>, Wrong> {
    let mut head = [0_u8; 54];
    head[1] = 1;
    head[18..20].copy_from_slice(&1000_u16.to_be_bytes());
    let mut builder = FontBuilder::new();
    builder.add_raw(write_fonts::types::Tag::new(b"CFF "), program);
    builder.add_raw(write_fonts::types::Tag::new(b"head"), head.to_vec());
    // Version 0.5 with as many glyphs as a number can name.
    builder.add_raw(
        write_fonts::types::Tag::new(b"maxp"),
        vec![0, 0, 0x50, 0, 0xff, 0xff],
    );
    // The library also asks for the widths of a whole font; they are not used.
    let mut hhea = [0_u8; 36];
    hhea[1] = 1;
    hhea[35] = 1;
    builder.add_raw(write_fonts::types::Tag::new(b"hhea"), hhea.to_vec());
    builder.add_raw(write_fonts::types::Tag::new(b"hmtx"), vec![0; 4]);
    let data = builder.build();
    let font = FontRef::new(&data).map_err(|_| "a font program cannot be read")?;
    let glyphs = font.outline_glyphs();
    let mut outlines = HashMap::new();
    for &code in texts.keys() {
        let glyph = glyphs
            .get(GlyphId::new(u32::from(code)))
            .ok_or("a font program cannot be read")?;
        let mut pen = Rightmost(f32::MIN);
        glyph
            .draw(
                DrawSettings::unhinted(Size::unscaled(), LocationRef::default()),
                &mut pen,
            )
            .map_err(|_| "a font program cannot be read")?;
        if pen.0 > f32::MIN {
            outlines.insert(code, pen.0);
        }
    }
    Ok(outlines)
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

/// The map from codes to text, as the writing library lays it out.
fn character_map(data: &[u8]) -> Result<HashMap<u16, Rc<str>>, Wrong> {
    const WRONG: Wrong = "a map to text cannot be read";
    let data = std::str::from_utf8(data).map_err(|_| WRONG)?;
    let (preamble, rest) = data
        .split_once("1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n")
        .ok_or(WRONG)?;
    let (body, _) = rest.split_once("endcmap").ok_or(WRONG)?;
    if preamble.contains("usecmap") || preamble.contains("beginbf") {
        return Err(WRONG);
    }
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
    /// Of the East Asian font: how far right the outline reaches from `x`, or
    /// `None` for a glyph without an outline.
    reaches: Option<f32>,
    east_asian: bool,
    /// Read as a sign which draws nothing though it is the glyph of a space,
    /// so it may take next to no room.
    in_place_of_a_space: bool,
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
    let kids = items(entry(&tree, "Kids")?)?;
    if kids.is_empty() || kids.len() > MOST_PAGES || whole(entry(&tree, "Count")?)? != kids.len() {
        return Err("the pages are wrong");
    }
    let mut pages = Vec::new();
    let mut fonts: HashMap<usize, Rc<PageFont>> = HashMap::new();
    let mut glyphs = 0;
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
        let size = items(entry(&page, "MediaBox")?)?
            .iter()
            .map(number)
            .collect::<Result<Vec<_>, _>>()?;
        if size != [0.0, 0.0, PAGE_WIDTH, PAGE_HEIGHT] {
            return Err("a page has another size");
        }
        let resources = file.dict(entry(&page, "Resources")?)?;
        only(&resources, &["ProcSet", "Font"])?;
        let mut used = HashMap::new();
        if let Some(Value::Dict(names)) = resources.get(b"Font".as_slice()) {
            for (name, at) in names {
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
        let (_, content) = file.stream(entry(&page, "Contents")?)?;
        let marked = content_of(&content, &used, &mut glyphs)?;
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

/// The state of the drawing of one marked sequence.
#[derive(Default)]
struct Drawing<'f> {
    /// Whether the page is turned so that places count from its top, at each
    /// level of saved state.
    turned: Vec<bool>,
    in_text: bool,
    font: Option<(&'f PageFont, f32)>,
    place: Option<(f32, f32)>,
    /// A replacement text and the first glyph it stands for.
    replaced: Option<(String, usize)>,
}

fn content_of(
    content: &[u8],
    fonts: &HashMap<Vec<u8>, Rc<PageFont>>,
    count: &mut usize,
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
            let ("BDC", [Value::Name(_), Value::Dict(dict)]) = (
                std::str::from_utf8(operator).unwrap_or_default(),
                &taken[..],
            ) else {
                return Err("something is drawn outside marked content");
            };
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
            }
            (b"BT", []) if !state.in_text && state.turned.last() == Some(&true) => {
                state.in_text = true;
                (state.font, state.place) = (None, None);
            }
            (b"ET", []) if state.in_text && state.replaced.is_none() => state.in_text = false,
            (b"Tr", [mode]) if state.in_text => {
                if ![0.0, 2.0].contains(&number(mode)?) {
                    return Err("text is drawn in a way which can hide it");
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
                state.place = Some((x, y));
            }
            (b"Tj", [shown @ Value::Text(_)]) if state.in_text => {
                show(std::slice::from_ref(shown), state, glyphs, count)?;
            }
            (b"TJ", [Value::Array(shown)]) if state.in_text => show(shown, state, glyphs, count)?,
            (b"BDC", [Value::Name(name), Value::Dict(dict)])
                if state.in_text && state.replaced.is_none() && name == b"Span" =>
            {
                only(dict, &["ActualText"])?;
                state.replaced = Some((text(entry(dict, "ActualText")?)?, glyphs.len()));
            }
            (b"EMC", []) => {
                if let Some((replacement, from)) = state.replaced.take() {
                    replace(glyphs, from, replacement)?;
                } else if !state.in_text && state.turned.is_empty() {
                    for glyph in glyphs.iter() {
                        fits_its_outline(glyph)?;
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
    count: &mut usize,
) -> Result<(), Wrong> {
    let (font, size) = state.font.ok_or("text has no font")?;
    let (mut x, y) = state.place.ok_or("text has no place")?;
    for item in shown {
        let codes = match item {
            Value::Number(step) => {
                x -= *step as f32 / 1000.0 * size;
                continue;
            }
            Value::Text(codes) if codes.len().is_multiple_of(2) => codes,
            _ => return Err("text cannot be read"),
        };
        for pair in codes.chunks_exact(2) {
            let code = u16::from_be_bytes(pair.try_into().map_err(|_| "text cannot be read")?);
            if code == 0 {
                return Err("a glyph is missing");
            }
            let text = font.texts.get(&code).ok_or("a glyph stands for no text")?;
            // A width left out is the default, which is nothing.
            let width = font.widths.get(&code).copied().unwrap_or(0.0) / 1000.0 * size;
            *count += 1;
            if *count > MOST_GLYPHS {
                return Err("too many glyphs");
            }
            let visible = text
                .chars()
                .any(|c| !c.is_whitespace() && !draws_nothing(c));
            // A mark at the start of a line hangs beside the margin.
            let mark = width == 0.0 || text.chars().all(|c| is_mark(c) || c.is_whitespace());
            let beyond = if mark { size } else { BEYOND * size };
            let inside = x >= MARGIN - beyond
                && x + width <= PAGE_WIDTH - MARGIN + beyond
                && (MARGIN..=PAGE_HEIGHT - MARGIN).contains(&y);
            if visible && !inside {
                return Err("text stands outside the margins");
            }
            let reaches = font
                .outlines
                .as_ref()
                .and_then(|outlines| outlines.get(&code))
                .map(|right| right / 1000.0 * size);
            glyphs.push(Glyph {
                x,
                y,
                size,
                width,
                text: text.clone(),
                kept: font.kept,
                reaches,
                east_asian: font.outlines.is_some(),
                in_place_of_a_space: false,
            });
            x += width;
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

/// Whether one glyph can stand for both characters.
fn alike(one: char, other: char) -> bool {
    one == other
        || CodePointMapData::<BidiMirroringGlyph>::new()
            .get(one)
            .mirroring_glyph
            == Some(other)
        || kept_as_they_are().any(|data| {
            (0..)
                .map_while(|face| FontRef::from_index(data, face).ok())
                .any(|font| {
                    let charmap = font.charmap();
                    charmap
                        .map(one)
                        .is_some_and(|glyph| charmap.map(other) == Some(glyph))
                })
        })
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
    let supported = match glyphs.get(from..).unwrap_or_default() {
        [] => false,
        [glyph] => {
            let (held, wanted) = (compared(&glyph.text, false), compared(&replacement, false));
            // A sign which draws nothing, drawn with the glyph of a space.
            in_place_of_a_space = wanted.is_empty() && held == [' '];
            in_place_of_a_space
                || same_characters(&glyph.text, &replacement)
                || [false, true]
                    .into_iter()
                    .any(|decomposed| with_marks_more(&glyph.text, &replacement, decomposed))
                // The other way round: a space with the glyph of such a sign.
                || held.is_empty() && wanted == [' ']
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
        let reaches = [(whole.x, whole.reaches), (glyph.x, glyph.reaches)]
            .into_iter()
            .filter_map(|(at, reaches)| Some(at + reaches?))
            .reduce(f32::max);
        whole.reaches = reaches.map(|right| right - x);
        (whole.x, whole.width) = (x, end - x);
    }
    whole.text = replacement.into();
    whole.in_place_of_a_space = in_place_of_a_space;
    glyphs.push(whole);
    Ok(())
}

/// The East Asian font shows the whole of a letter it draws: it has an outline,
/// and a width which the outline fits.
fn fits_its_outline(glyph: &Glyph) -> Result<(), Wrong> {
    let visible = glyph
        .text
        .chars()
        .any(|c| !c.is_whitespace() && !draws_nothing(c) && !is_blank_sign(c));
    if !glyph.east_asian || !visible {
        return Ok(());
    }
    let Some(reaches) = glyph.reaches else {
        return Err("a glyph has no outline");
    };
    let over = OVER_ITS_WIDTH / 1000.0 * glyph.size;
    let narrow = glyph.width == 0.0 || reaches > glyph.width + over;
    if narrow && !glyph.text.chars().all(takes_no_room) {
        return Err("a width does not fit its glyph");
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

/// Marks, and the vowels and final consonants of a Korean syllable.
fn takes_no_room(character: char) -> bool {
    is_mark(character)
        || character.is_whitespace()
        || draws_nothing(character)
        || matches!(character, '\u{1160}'..='\u{11ff}' | '\u{d7b0}'..='\u{d7ff}')
}

/// Whether a glyph holds the text, and either nothing further but marks and
/// spaces or the text is only marks. A glyph can be the first part of a longer
/// letter seen earlier, whose text the map gives that glyph.
fn with_marks_more(glyph: &str, replacement: &str, decomposed: bool) -> bool {
    let mut held = compared(glyph, decomposed);
    let wanted = compared(replacement, decomposed);
    let only_marks = wanted.iter().all(|&c| is_mark(c));
    !wanted.is_empty()
        && held.len() <= 1_000
        && wanted.into_iter().all(|character| {
            let found = held.iter().position(|&found| alike(character, found));
            found.map(|found| held.remove(found)).is_some()
        })
        && (only_marks || held.into_iter().all(|c| c.is_whitespace() || is_mark(c)))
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
    if let Some(Value::Dict(roles)) = root.get(b"RoleMap".as_slice()) {
        only(roles, &["Datetime", "Terms", "Title", "Strong", "Em"])?;
    }
    let [document_at] = items(entry(&root, "K")?)? else {
        return Err("the tags have not one document");
    };
    let document = file.dict(document_at)?;
    only(&document, &["Type", "S", "P", "Lang", "K"])?;
    named(&document, "S", "Document")?;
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
                        reading: Some(line_of(text(entry(&span, "ActualText")?)?)?),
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

/// No longer than a line of the writer.
fn line_of(text: String) -> Result<String, Wrong> {
    if text.chars().count() > MOST_CHARACTERS_IN_A_LINE {
        return Err("a line is too long");
    }
    Ok(text)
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
    // One list for each page: a list named many times would be copied as often.
    if numbers.len() > 2 * pages.len() {
        return Err(WRONG);
    }
    let mut lists = HashMap::new();
    for pair in numbers.chunks(2) {
        let [key, list] = pair else {
            return Err(WRONG);
        };
        lists.insert(whole(key)?, file.array(list)?);
    }
    for (index, page) in pages.iter().enumerate() {
        if page.marked.is_empty() {
            continue;
        }
        let list = lists.get(&page.key).ok_or(WRONG)?;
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

/// Where the glyph before stands.
#[derive(Clone, Copy)]
struct Before {
    page: usize,
    x: f32,
    y: f32,
    /// Where the next letter can start, when this one is not a mark.
    end: Option<f32>,
    /// Where the next glyph has to start, at the latest, after a sign which
    /// stands for no space.
    no_further: Option<f32>,
}

/// One tagged piece of a line.
struct Shown<'a> {
    /// What the glyphs say, from left to right.
    drawn: String,
    reading: Option<&'a str>,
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
    let mut before: Option<Before> = None;
    let mut titled = false;
    let mut characters = 0;
    for element in elements {
        let mut shown = Vec::new();
        let mut size = None;
        for part in &element.parts {
            let glyphs = pages
                .get(part.page)
                .and_then(|page| page.marked.get(part.marked))
                .ok_or("a marked sequence is missing")?;
            let mut piece = Shown {
                drawn: String::new(),
                reading: part.reading.as_deref(),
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
                    before = Some(follows(before, part.page, glyph)?);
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
                piece.drawn.push_str(&glyph.text);
                if piece.drawn.len() > 4 * MOST_CHARACTERS_IN_A_LINE {
                    return Err("a line is too long");
                }
            }
            shown.push(piece);
        }
        reads_as_it_stands(&shown)?;
        let line: String = shown
            .iter()
            .map(|piece| piece.reading.unwrap_or(&piece.drawn))
            .collect();
        characters += line.chars().count();
        if characters > MOST_CHARACTERS {
            return Err("too many characters");
        }
        lines.push(read_line(element, line, size, &mut titled)?);
    }
    Ok(lines)
}

/// Whether a glyph which takes a place stands after the one before: not on a
/// line above it, and on its line not back over it.
fn follows(before: Option<Before>, page: usize, glyph: &Glyph) -> Result<Before, Wrong> {
    const WRONG: Wrong = "text does not stand where it is read";
    // A space can be drawn with a font whose own space is wider than the room
    // it takes, and a mark stands over its letter.
    let letter = !glyph
        .text
        .chars()
        .all(|c| is_mark(c) || c.is_whitespace() || draws_nothing(c));
    let mut end = letter.then_some(glyph.x + glyph.width);
    if let Some(before) = before {
        if page < before.page {
            return Err(WRONG);
        }
        let near = 0.65 * glyph.size;
        if page == before.page {
            if glyph.y < before.y - near {
                return Err(WRONG);
            }
            if glyph.y <= before.y + near {
                if before.no_further.is_some_and(|x| glyph.x > x) {
                    return Err("replacement text differs from its glyphs");
                }
                let closer = CLOSER * glyph.size;
                if glyph.x < before.x
                    || letter && before.end.is_some_and(|end| glyph.x < end - closer)
                {
                    return Err(WRONG);
                }
                end = end.or(before.end);
            }
        }
    }
    Ok(Before {
        page,
        x: glyph.x,
        y: glyph.y,
        end,
        no_further: glyph
            .in_place_of_a_space
            .then_some(glyph.x + NEXT_TO_NO_WIDTH * glyph.size),
    })
}

/// Whether the glyphs of the right-to-left pieces of a line stand in the order
/// in which their replacement text is shown, by the rules of Unicode for text
/// of two directions. The line runs from right to left when its pieces end at
/// the right margin, and from left to right when they start at the left one.
fn reads_as_it_stands(pieces: &[Shown<'_>]) -> Result<(), Wrong> {
    const WRONG: Wrong = "a line differs from its glyphs";
    if pieces.iter().all(|piece| piece.reading.is_none()) {
        return Ok(());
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
    let stands = [
        (at_right, BaseDirection::Rtl),
        (at_left, BaseDirection::Ltr),
    ]
    .into_iter()
    .filter(|&(possible, _)| possible)
    .any(|(_, direction)| {
        let analysis = analysed(&paragraph, direction);
        read().all(|(piece, span)| {
            stands_as_shown(&piece.drawn, &characters, span.clone(), &analysis)
        })
    });
    if !stands {
        return Err("right-to-left text stands in the wrong places");
    }
    Ok(())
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
    for heading in expected {
        let at = next.ok_or(WRONG)?;
        if !matches!(at, Value::Reference(number) if seen.insert(number)) {
            return Err(WRONG);
        }
        let item = file.dict(&at)?;
        only(&item, &["Parent", "Next", "Prev", "Title", "Dest"])?;
        if text(entry(&item, "Title")?)? != heading {
            return Err(WRONG);
        }
        let place = file.array(entry(&item, "Dest")?)?;
        let known = matches!(place.first(), Some(Value::Reference(number))
            if pages.iter().any(|page| page.number == *number));
        if !known || !place.get(1).is_some_and(|kind| is_name(kind, "XYZ")) {
            return Err(WRONG);
        }
        next = item.get(b"Next".as_slice()).cloned();
    }
    if next.is_some() {
        return Err(WRONG);
    }
    Ok(())
}
