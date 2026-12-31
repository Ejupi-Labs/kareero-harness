//! What a file of this writer says: every line with its style, the language and
//! the number of pages. Anything in the file which the writer does not write is
//! a refusal. See `specs/share-documents-as-pdf/contracts/read-a-prepared-pdf.md`.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};

use icu_normalizer::DecomposingNormalizer;
use icu_properties::CodePointMapData;
use icu_properties::props::{
    BidiClass, BidiMirroringGlyph, BidiPairedBracketType, GeneralCategory, GeneralCategoryGroup,
};
use skrifa::{FontRef, MetadataProvider};

use crate::fonts::kept_as_they_are;
use crate::layout::{self, MARGIN, PAGE_HEIGHT, PAGE_WIDTH};
use crate::pdf_syntax::{self, Dict, Object, Parser, Value, Wrong, bytes_of_hex};
use crate::write::{LAST_LINE, OUTLINE};
use crate::{MOST_BYTES, MOST_PAGES, Style};

/// The first bytes of every file of the writer.
const FIRST_BYTES: &[u8] = b"%PDF-1.7\n%\x80\x80\x80\x80\n\n";
const END: &[u8] = b"%%EOF\n";
/// A stream, and all of them together, decompressed.
const MOST_IN_A_STREAM: usize = 4 << 20;
const MOST_IN_ALL: usize = 16 << 20;
const MOST_GLYPHS: usize = 200_000;
/// How far a visible glyph may reach outside the margins, as a part of its size:
/// a glyph which is kerned is drawn closer than its width says.
const BEYOND: f32 = 0.25;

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
            Some(filter) if is_name(filter, "FlateDecode") => {
                miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(bytes, MOST_IN_A_STREAM)
                    .map_err(|_| "a stream cannot be decompressed or is too large")?
            }
            Some(_) => return Err("a stream has an unknown filter"),
        };
        self.decompressed += data.len();
        if self.decompressed > MOST_IN_ALL {
            return Err("the streams are too large");
        }
        Ok((dict, data))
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
    for (key, inside) in [
        ("MarkInfo", &["Marked", "Suspects"][..]),
        ("ViewerPreferences", &["DisplayDocTitle"][..]),
    ] {
        let Value::Dict(dict) = entry(&catalog, key)? else {
            return Err("a dictionary is expected");
        };
        only(dict, inside)?;
    }
    metadata(&mut file, entry(&catalog, "Metadata")?, &title, &language)?;

    let pages = pages(&mut file, entry(&catalog, "Pages")?)?;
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

/// The title and the language stand a second time in the metadata.
fn metadata(file: &mut File<'_>, at: &Value, title: &str, language: &str) -> Result<(), Wrong> {
    let (dict, data) = file.stream(at)?;
    named(&dict, "Subtype", "XML")?;
    let data = std::str::from_utf8(&data).map_err(|_| "the metadata is not text")?;
    for (before, after, value) in [
        (
            "<dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">",
            "</rdf:li></rdf:Alt></dc:title>",
            title,
        ),
        (
            "<dc:language><rdf:Bag><rdf:li>",
            "</rdf:li></rdf:Bag></dc:language>",
            language,
        ),
    ] {
        let mut parts = data.split(before);
        let found = match (parts.next(), parts.next(), parts.next()) {
            (Some(_), Some(found), None) => found.split_once(after),
            _ => None,
        };
        if found.map(|(found, _)| unescaped(found)).as_deref() != Some(value) {
            return Err("the metadata says something else");
        }
    }
    Ok(())
}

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
    texts: HashMap<u16, String>,
    widths: HashMap<u16, f32>,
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
    if with_outlines_of_truetype {
        let glyphs = FontRef::new(&program)
            .ok()
            .and_then(|font| {
                let maxp = font.table_data(skrifa::Tag::new(b"maxp"))?;
                let count = maxp.as_bytes().get(4..6)?;
                Some(u16::from_be_bytes(count.try_into().ok()?))
            })
            .ok_or("a font program cannot be read")?;
        if texts.keys().any(|&code| code >= glyphs) {
            return Err("a glyph is missing from its font");
        }
    }

    Ok(PageFont { texts, widths })
}

/// The widths of `W`: a first and a last code with one width, or a first code
/// with a list of widths.
fn widths(entries: &[Value]) -> Result<HashMap<u16, f32>, Wrong> {
    let code = |value: &Value| u16::try_from(whole(value)?).map_err(|_| "a code is too large");
    let mut widths = HashMap::new();
    let mut entries = entries.iter();
    while let Some(first) = entries.next() {
        let first = code(first)?;
        match entries.next() {
            Some(Value::Array(list)) => {
                for (offset, width) in list.iter().enumerate() {
                    let code = u16::try_from(offset)
                        .ok()
                        .and_then(|offset| first.checked_add(offset))
                        .ok_or("a code is too large")?;
                    widths.insert(code, number(width)?);
                }
            }
            Some(last) => {
                let last = code(last)?;
                let width = number(entries.next().ok_or("a width is missing")?)?;
                if last < first || widths.len() > usize::from(u16::MAX) {
                    return Err("the widths are wrong");
                }
                for code in first..=last {
                    widths.insert(code, width);
                }
            }
            None => return Err("a width is missing"),
        }
    }
    Ok(widths)
}

/// The map from codes to text, as the writing library lays it out.
fn character_map(data: &[u8]) -> Result<HashMap<u16, String>, Wrong> {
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
            if text.is_empty() || texts.insert(code, text).is_some() {
                return Err(WRONG);
            }
        }
        if lines.next() != Some("endbfchar") {
            return Err(WRONG);
        }
    }
    Ok(texts)
}

#[derive(Clone)]
struct Glyph {
    x: f32,
    y: f32,
    size: f32,
    /// Whether it moves the place of the next glyph.
    advances: bool,
    text: String,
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
    let mut fonts: HashMap<usize, std::rc::Rc<PageFont>> = HashMap::new();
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
                        let read = std::rc::Rc::new(font(file, at)?);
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
    fonts: &HashMap<Vec<u8>, std::rc::Rc<PageFont>>,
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
                    replace(glyphs.get_mut(from..).unwrap_or_default(), replacement)?;
                } else if !state.in_text && state.turned.is_empty() {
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
            glyphs.push(Glyph {
                x,
                y,
                size,
                advances: width != 0.0,
                text: text.clone(),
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
    let mut left = Vec::new();
    let (mut at, mut there) = (0, 0);
    while let Some(&character) = one.get(at) {
        match other.get(there) {
            Some(&found) if found < character => {
                there += 1;
                continue;
            }
            Some(&found) if found == character => {
                other.remove(there);
            }
            _ => left.push(character),
        }
        at += 1;
    }
    // More than a few differences are not look-alikes.
    left.len() <= 64
        && left.into_iter().all(|character| {
            let found = other.iter().position(|&found| alike(character, found));
            found.map(|found| other.remove(found)).is_some()
        })
}

/// Put a replacement text in the place of the glyphs it stands for, when they
/// support it.
fn replace(glyphs: &mut [Glyph], replacement: String) -> Result<(), Wrong> {
    let supported = match &*glyphs {
        [] => false,
        [glyph] => {
            same_characters(&glyph.text, &replacement)
                || [false, true]
                    .into_iter()
                    .any(|decomposed| with_marks_more(&glyph.text, &replacement, decomposed))
                // A sign which draws nothing, drawn with the glyph of a space or
                // of the letter it belongs to.
                || compared(&replacement, false).is_empty()
                    && (compared(&glyph.text, false) == [' ']
                        || glyph.text.contains(&replacement))
                // The other way round: a space with the glyph of such a sign.
                || compared(&glyph.text, false).is_empty()
                    && compared(&replacement, false) == [' ']
        }
        several => [false, true]
            .into_iter()
            .any(|decomposed| held_together(several, &replacement, decomposed)),
    };
    if !supported {
        return Err("replacement text differs from its glyphs");
    }
    let mut glyphs = glyphs.iter_mut();
    if let Some(first) = glyphs.next() {
        first.text = replacement;
    }
    glyphs.for_each(|glyph| glyph.text.clear());
    Ok(())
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

/// Whether every character of the text is held by one of the glyphs, and every
/// glyph holds one of them.
fn held_together(glyphs: &[Glyph], replacement: &str, decomposed: bool) -> bool {
    let whole = compared(replacement, decomposed);
    let parts: Vec<Vec<char>> = glyphs
        .iter()
        .map(|glyph| compared(&glyph.text, decomposed))
        .collect();
    // A letter of more is not one the writer draws.
    whole.len() <= 1_000
        && parts.iter().map(Vec::len).sum::<usize>() <= 4_000
        && whole
            .iter()
            .all(|&character| parts.iter().flatten().any(|&found| alike(character, found)))
        && parts.iter().all(|part| {
            part.is_empty()
                || part
                    .iter()
                    .any(|&found| whole.iter().any(|&character| alike(character, found)))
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

/// Every line in the order of the tags, checked against where it stands.
fn lines(pages: &[Page], elements: &[Element]) -> Result<Vec<ReadLine>, Wrong> {
    let mut lines = Vec::new();
    // The page and the place of the glyph before.
    let mut before: Option<(usize, f32, f32)> = None;
    let mut titled = false;
    for element in elements {
        let mut line = String::new();
        let mut size = None;
        for part in &element.parts {
            let glyphs = pages
                .get(part.page)
                .and_then(|page| page.marked.get(part.marked))
                .ok_or("a marked sequence is missing")?;
            let mut drawn = String::new();
            for glyph in glyphs {
                if size.is_some_and(|size| size != glyph.size) {
                    return Err("a line has two sizes");
                }
                size = Some(glyph.size);
                // Glyphs stand from left to right, lines from the top down.
                // Stacked marks stand anywhere over their letter.
                if let Some((page, x, y)) = before.filter(|_| glyph.advances) {
                    let near = 0.65 * glyph.size;
                    let back = part.page < page
                        || part.page == page
                            && (glyph.y < y - near
                                || glyph.y <= y + near && glyph.x < x - 0.5 * glyph.size);
                    if back {
                        return Err("text does not stand where it is read");
                    }
                }
                if glyph.advances {
                    before = Some((part.page, glyph.x, glyph.y));
                }
                drawn.push_str(&glyph.text);
            }
            match &part.reading {
                None => line.push_str(&drawn),
                Some(reading) => {
                    if !same_characters(&drawn, reading) {
                        return Err("a line differs from its glyphs");
                    }
                    if !words_in_place(&drawn, reading) {
                        return Err("right-to-left words stand in the wrong places");
                    }
                    line.push_str(reading);
                }
            }
        }
        lines.push(read_line(element, line, size, &mut titled)?);
    }
    Ok(lines)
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

/// Whether the words written from right to left stand on the page from right to
/// left: each backwards among the glyphs, and each before the one read earlier.
/// A line with an explicit embedding, override or isolate mark is not held to
/// this.
fn words_in_place(drawn: &str, reading: &str) -> bool {
    if reading
        .chars()
        .any(|c| matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
    {
        return true;
    }
    let classes = CodePointMapData::<BidiClass>::new();
    let right_to_left = |c: char| {
        matches!(
            classes.get(c),
            BidiClass::RightToLeft | BidiClass::ArabicLetter
        )
    };
    let page: Vec<char> = drawn.chars().filter(|&c| !draws_nothing(c)).collect();
    // Where the word read before this one starts, unless a letter read from
    // left to right stands between them.
    let mut end = page.len();
    let mut word = Vec::new();
    for character in reading.chars().chain([' ']) {
        if draws_nothing(character) && classes.get(character) != BidiClass::LeftToRight {
            continue;
        }
        let goes_on = right_to_left(character)
            || !word.is_empty() && classes.get(character) == BidiClass::NonspacingMark;
        if goes_on {
            word.push(character);
            continue;
        }
        if !word.is_empty() {
            word.reverse();
            let found = page
                .get(..end)
                .and_then(|page| page.windows(word.len()).rposition(|window| window == word));
            let Some(found) = found else {
                return false;
            };
            end = found;
            word.clear();
        }
        // A pair of brackets can stand as a letter read from left to right.
        let bracket = CodePointMapData::<BidiMirroringGlyph>::new()
            .get(character)
            .paired_bracket_type
            != BidiPairedBracketType::None;
        if bracket || classes.get(character) == BidiClass::LeftToRight {
            end = page.len();
        }
    }
    true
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
    for heading in expected {
        let item = file.dict(&next.ok_or(WRONG)?)?;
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
