//! Each line of the input as a paragraph: its lines on the page, and in each the
//! pieces which are drawn one at a time.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use icu_properties::CodePointMapData;
use icu_properties::props::Script;
use parley::fontique::Blob;
use parley::{
    Alignment, AlignmentOptions, BaseDirection, FontContext, FontFamily, FontFamilyName,
    FontWeight, Language, LayoutContext, LineHeight, OverflowWrap, StyleProperty, TextWrapMode,
};
use skrifa::{FontRef, MetadataProvider};

use crate::characters::{is_invisible_sign, note};
use crate::fonts::{Face, FontSet};
use crate::glyph_text::{
    PageGlyph, Room, belongs_to_the_letter_before, new_glyphs, script_of, share,
};
use crate::private_font::{PrivateFont, TooManyGlyphs};
use crate::{
    Answer, Direction, Document, Limit, Line, MOST_CHARACTERS_IN_A_CLUSTER, RegionalForm, Style,
    WriteError,
};

/// A4 in points, with margins of 25.4 mm.
pub(crate) const PAGE_WIDTH: f32 = 595.276;
pub(crate) const PAGE_HEIGHT: f32 = 841.89;
pub(crate) const MARGIN: f32 = 72.0;
pub(crate) const LINE_HEIGHT: f32 = 1.3;
// Stacked and hanging letters need more, or the lines run into each other.
const NASTALIQ_LINE_HEIGHT: f32 = 2.0;
const TIBETAN_LINE_HEIGHT: f32 = 1.7;
const BURMESE_LINE_HEIGHT: f32 = 1.6;

/// The line height of a paragraph. Nastaliq is a style of the whole document.
fn line_height_of(text: &str, nastaliq: bool) -> f32 {
    let scripts = CodePointMapData::<Script>::new();
    let has = |script| {
        text.chars()
            .any(|character| scripts.get(character) == script)
    };
    if nastaliq {
        NASTALIQ_LINE_HEIGHT
    } else if has(Script::Tibetan) {
        TIBETAN_LINE_HEIGHT
    } else if has(Script::Myanmar) {
        BURMESE_LINE_HEIGHT
    } else {
        LINE_HEIGHT
    }
}

pub(crate) fn size(style: Style) -> f32 {
    match style {
        Style::Title => 20.0,
        Style::Heading => 13.0,
        Style::Body => 10.5,
    }
}

/// One font as it is used: its file, its place in it and its variation.
#[derive(Clone)]
pub(crate) struct FontUse {
    pub data: Blob<u8>,
    pub index: u32,
    pub variations: Vec<([u8; 4], f32)>,
    /// Bold is asked for and the family has no bold file.
    pub outline: bool,
}

impl FontUse {
    pub fn key(&self) -> (u64, u32, bool, Vec<([u8; 4], u32)>) {
        (
            self.data.id(),
            self.index,
            self.outline,
            self.variations
                .iter()
                .map(|(tag, value)| (*tag, value.to_bits()))
                .collect(),
        )
    }

    fn space(&self) -> Option<u32> {
        let font = FontRef::from_index(self.data.data(), self.index).ok()?;
        font.charmap().map(' ').map(|glyph| glyph.to_u32())
    }
}

/// The glyphs which stand for one stretch of the text.
#[derive(Clone)]
struct Atom {
    range: Range<usize>,
    right_to_left: bool,
    font: usize,
    /// Drawn with a thin outline: bold is asked for and the family of these
    /// glyphs has no bold file. It stays with them in the copy of another font.
    outline: bool,
    glyphs: Vec<PageGlyph>,
    /// The text of each glyph, in the order of `glyphs`. Without it every glyph
    /// stands for the whole stretch.
    texts: Option<Vec<String>>,
}

impl Atom {
    fn advance(&self) -> f32 {
        self.glyphs.iter().map(|glyph| glyph.advance).sum()
    }
}

/// Glyphs drawn by one call and tagged as one piece.
pub(crate) struct Piece {
    /// From the left edge of the text.
    pub x: f32,
    pub font: usize,
    pub outline: bool,
    /// What the glyphs stand for, in the order in which they are drawn.
    pub text: String,
    /// Each glyph with the stretch of `text` it stands for.
    pub glyphs: Vec<(PageGlyph, Range<usize>)>,
}

pub(crate) struct VisualLine {
    /// The text of a line with right-to-left text, which its glyphs on the page
    /// do not give in the order of reading.
    pub reading: Option<String>,
    /// From the top of the line.
    pub baseline: f32,
    pub pieces: Vec<Piece>,
}

pub(crate) struct Paragraph {
    pub style: Style,
    pub text: String,
    pub lines: Vec<VisualLine>,
    pub fonts: Vec<FontUse>,
    /// From one line to the next, as a part of the size.
    line_height: f32,
}

impl Paragraph {
    pub fn pitch(&self) -> f32 {
        size(self.style) * self.line_height
    }

    pub fn is_blank(&self) -> bool {
        self.text.trim().is_empty()
    }
}

/// Every line of the document, or why the shaped text cannot be written.
pub(crate) fn lay_out(
    fonts: &FontSet,
    chain: &[Face],
    document: &Document,
) -> Result<Result<Vec<Paragraph>, Answer>, WriteError> {
    let mut copies = Copies::default();
    let mut full = false;
    let mut font_context = FontContext {
        collection: fonts.collection.clone(),
        source_cache: Default::default(),
    };
    let mut layout_context = LayoutContext::<()>::new();
    let names: Vec<FontFamilyName<'_>> = chain
        .iter()
        .map(|face| FontFamilyName::Named(Cow::Borrowed(face.name.as_str())))
        .collect();
    // In an East Asian document the East Asian font comes first, and some text
    // takes the order of other documents: see `accented_stretches` and
    // `shares_an_east_asian_glyph`.
    let other_names: Option<Vec<FontFamilyName<'_>>> =
        RegionalForm::from_language(&document.language)
            .filter(|_| names.len() > 1)
            .map(|_| {
                let mut names = names.clone();
                names.rotate_left(1);
                names
            });
    let nastaliq = chain.iter().any(Face::is_nastaliq);
    let in_the_document: HashSet<char> = document
        .lines
        .iter()
        .flat_map(|line| line.text.chars())
        .collect();
    let chinese = matches!(
        RegionalForm::from_language(&document.language),
        Some(RegionalForm::Simplified | RegionalForm::Taiwan | RegionalForm::HongKong)
    );
    let elsewhere = |character| shares_an_east_asian_glyph(character, &in_the_document, chinese);

    // Of a document which starts with the East Asian font.
    let east_asian = chain
        .first()
        .and_then(Face::font)
        .map(|font| font.charmap());
    let has_glyph = |character: char| {
        east_asian
            .as_ref()
            .is_some_and(|charmap| charmap.map(character).is_some())
    };

    let mut missing = Vec::new();
    let mut too_long = false;
    let mut paragraphs: Vec<Paragraph> = document
        .lines
        .iter()
        .enumerate()
        .map(|(number, line)| {
            let line_height = line_height_of(&line.text, nastaliq);
            let mut paragraph = Paragraph {
                style: line.style,
                text: line.text.clone(),
                lines: Vec::new(),
                fonts: Vec::new(),
                line_height,
            };
            if paragraph.is_blank() {
                paragraph.lines.push(VisualLine {
                    reading: None,
                    baseline: 0.0,
                    pieces: Vec::new(),
                });
                return paragraph;
            }
            let layout = shape(
                &mut font_context,
                &mut layout_context,
                &names,
                other_names.as_deref().map(|names| Others {
                    names,
                    has_glyph: &has_glyph,
                    elsewhere: &elsewhere,
                }),
                &document.language,
                line,
                line_height,
            );
            for shaped in layout.lines() {
                let metrics = *shaped.metrics();
                let (mut atoms, left) = atoms(&shaped, &mut paragraph.fonts);
                for atom in &atoms {
                    if atom.glyphs.iter().any(|glyph| glyph.id == 0) {
                        note(&mut missing, number, line.text[atom.range.clone()].into());
                    }
                }
                let right_to_left = atoms.iter().any(|atom| atom.right_to_left);
                full |= assign_text(
                    &mut atoms,
                    &line.text,
                    &paragraph.fonts,
                    size(line.style),
                    &mut copies,
                )
                .is_err();
                // The libraries count the glyphs of a cluster in one byte.
                too_long |= atoms.iter().any(|atom| {
                    line.text[atom.range.clone()].chars().count() > MOST_CHARACTERS_IN_A_CLUSTER
                });
                let pieces = pieces(atoms, &line.text, left);
                paragraph.lines.push(VisualLine {
                    reading: right_to_left.then(|| line.text[shaped.text_range()].to_string()),
                    baseline: metrics.baseline - metrics.block_min_coord,
                    pieces,
                });
            }
            paragraph
        })
        .collect();
    if too_long {
        return Ok(Err(Answer::TooLarge(Limit::CharactersInACluster)));
    } else if !missing.is_empty() {
        return Ok(Err(Answer::MissingCharacters(missing)));
    } else if full {
        return Ok(Err(Answer::TooLarge(Limit::Glyphs)));
    }

    let mut made: HashMap<(u64, u32), Blob<u8>> = HashMap::new();
    for (key, copy) in &copies.fonts {
        let (Some(copy), Some(source)) = (copy, copies.sources.get(key)) else {
            continue;
        };
        if let Some(built) = copy.build(source.data(), key.1) {
            let built = built.map_err(|message| WriteError::Library(message.into()))?;
            made.insert(*key, Blob::new(Arc::new(built)));
        }
    }
    for used in paragraphs
        .iter_mut()
        .flat_map(|paragraph| &mut paragraph.fonts)
    {
        if let Some(copy) = made.get(&(used.data.id(), used.index)) {
            (used.data, used.index) = (copy.clone(), 0);
        }
    }
    Ok(Ok(paragraphs))
}

/// The font files of a document and the copies which get further glyphs, by
/// file and place in it.
#[derive(Default)]
struct Copies {
    fonts: HashMap<(u64, u32), Option<PrivateFont>>,
    sources: HashMap<(u64, u32), Blob<u8>>,
}

impl Copies {
    fn of(&mut self, used: &FontUse) -> Option<&mut PrivateFont> {
        let key = (used.data.id(), used.index);
        self.fonts
            .entry(key)
            .or_insert_with(|| {
                self.sources.insert(key, used.data.clone());
                PrivateFont::new(used.data.data(), used.index)
            })
            .as_mut()
    }
}

/// Draw a whole line written from right to left with one font: the glyphs of
/// other fonts are taken into its copy. Firefox reads each stretch of one font
/// by itself, and would put the stretches of such a line in the wrong order.
fn take_into_one_font(
    atoms: &mut [Atom],
    text: &str,
    fonts: &[FontUse],
    copies: &mut Copies,
) -> Result<(), TooManyGlyphs> {
    // The font of the first letter read from right to left.
    let Some(host) = atoms
        .iter()
        .filter(|atom| atom.right_to_left && script_of(&text[atom.range.clone()]).is_some())
        .min_by_key(|atom| atom.range.start)
        .map(|atom| atom.font)
    else {
        return Ok(());
    };
    for atom in atoms.iter_mut() {
        let (from, into) = (&fonts[atom.font], &fonts[host]);
        if atom.font == host {
            continue;
        }
        let Some(copy) = copies.of(into) else {
            return Ok(());
        };
        let mut glyphs = atom.glyphs.clone();
        let mut all = true;
        for glyph in &mut glyphs {
            match copy.borrow(from.data.id(), from.data.data(), from.index, glyph.id)? {
                Some(here) => glyph.id = here,
                None => all = false,
            }
        }
        if all {
            (atom.glyphs, atom.font) = (glyphs, host);
        }
    }
    Ok(())
}

/// A space is drawn with the font of the word which follows it, so that one call
/// holds both. It keeps its width. This comes before any glyph gets its text: a
/// glyph chosen later could be one which carries another character.
fn give_spaces_the_font_of_their_word(atoms: &mut [Atom], text: &str, fonts: &[FontUse]) {
    let mut logical: Vec<usize> = (0..atoms.len()).collect();
    logical.sort_by_key(|&index| atoms[index].range.start);
    let is_space = |atom: &Atom| &text[atom.range.clone()] == " ";

    for (place, &index) in logical.iter().enumerate() {
        // A space with a mark is a letter, which stays in the font of the mark.
        let marked = logical.get(place + 1).is_some_and(|&next| {
            text[atoms[next].range.clone()]
                .chars()
                .next()
                .is_some_and(belongs_to_the_letter_before)
        });
        if !is_space(&atoms[index]) || atoms[index].glyphs.len() != 1 || marked {
            continue;
        }
        let neighbour = logical[place + 1..]
            .iter()
            .chain(logical[..place].iter().rev())
            .find(|&&other| !is_space(&atoms[other]))
            .map(|&other| (atoms[other].font, atoms[other].outline));
        let Some((font, outline)) = neighbour else {
            continue;
        };
        // In its own font the space keeps the glyph it was shaped with: the
        // Korean space is not the glyph which invisible characters are drawn with.
        if atoms[index].font != font {
            let Some(space) = fonts[font].space() else {
                continue;
            };
            atoms[index].glyphs[0].id = space;
            atoms[index].font = font;
        }
        atoms[index].outline = outline;
    }
}

/// The room of each letter, from left to right. A font counts widths in whole
/// units; what rounding adds up over a line is taken back, so that no letter
/// stands further than two units from its place. A width cannot be less than
/// nothing, as the Nastaliq style asks of some letters: what follows such a
/// letter is moved back inside its own glyph.
fn rooms(
    atoms: &[Atom],
    text: &str,
    fonts: &[FontUse],
    size: f32,
    copies: &mut Copies,
) -> Vec<Option<Room>> {
    let (mut shaped, mut written) = (0.0_f32, 0.0_f32);
    atoms
        .iter()
        .map(|atom| {
            let advance = atom.advance();
            let behind = shaped - written;
            shaped += advance;
            let Some(copy) = copies.of(&fonts[atom.font]) else {
                written += advance;
                return None;
            };
            let scale = copy.units_per_em() / size;
            let own = (advance * scale).round();
            let due = ((shaped - written) * scale).round();
            let width = if (due - own).abs() >= 2.0 { due } else { own };
            let widths = share(
                &text[atom.range.clone()],
                width.clamp(0.0, f32::from(u16::MAX)) as u16,
            );
            written += widths.iter().map(|&width| f32::from(width)).sum::<f32>() / scale;
            let moved_by = if (behind * scale).abs() >= 2.0 {
                behind
            } else {
                0.0
            };
            Some(Room { widths, moved_by })
        })
        .collect()
}

/// Say which characters the glyphs of each letter carry. A font whose glyphs
/// cannot be parts of others, such as the East Asian one, stays as the library
/// writes it.
fn assign_text(
    atoms: &mut Vec<Atom>,
    text: &str,
    fonts: &[FontUse],
    size: f32,
    copies: &mut Copies,
) -> Result<(), TooManyGlyphs> {
    let right_to_left = atoms.iter().any(|atom| atom.right_to_left);
    // No line breaks at a soft hyphen, so it shows nothing. Drawn at the start of
    // a line read from right to left, readers take it for a word divided at the
    // line's end. The tags of such a line hold it.
    if right_to_left {
        atoms.retain(|atom| &text[atom.range.clone()] != "\u{ad}");
    }
    give_spaces_the_font_of_their_word(atoms, text, fonts);
    if right_to_left {
        take_into_one_font(atoms, text, fonts, copies)?;
    }

    // A letter is one with its marks and joiners.
    let mut logical: Vec<usize> = (0..atoms.len()).collect();
    logical.sort_by_key(|&index| atoms[index].range.start);
    let mut joined: Vec<bool> = vec![false; atoms.len()];
    let mut before: Option<usize> = None;
    for index in logical {
        let goes_on = text[atoms[index].range.clone()]
            .chars()
            .next()
            .is_some_and(belongs_to_the_letter_before);
        if let Some(letter) = before
            && goes_on
            && atoms[letter].font == atoms[index].font
            && atoms[letter].right_to_left == atoms[index].right_to_left
            && atoms[letter].range.end == atoms[index].range.start
        {
            let mut glyphs = std::mem::take(&mut atoms[index].glyphs);
            let end = atoms[index].range.end;
            if atoms[letter].right_to_left {
                glyphs.append(&mut atoms[letter].glyphs);
                atoms[letter].glyphs = glyphs;
            } else {
                atoms[letter].glyphs.append(&mut glyphs);
            }
            atoms[letter].range.end = end;
            joined[index] = true;
        } else {
            before = Some(index);
        }
    }
    let mut joined = joined.into_iter();
    atoms.retain(|_| !joined.next().unwrap_or(false));

    let rooms = rooms(atoms, text, fonts, size, copies);

    // Reading order, so that a new glyph gets the same number in every run.
    let mut logical: Vec<usize> = (0..atoms.len()).collect();
    logical.sort_by_key(|&index| atoms[index].range.start);
    for index in logical {
        let atom = &mut atoms[index];
        let (Some(room), Some(copy)) = (&rooms[index], copies.of(&fonts[atom.font])) else {
            drop_empty_glyphs(atom, &fonts[atom.font]);
            text_of_each_glyph(atom, text, &fonts[atom.font]);
            continue;
        };
        let made = new_glyphs(
            &text[atom.range.clone()],
            &atom.glyphs,
            room,
            atom.right_to_left,
            size,
            copy,
        )?;
        let (glyphs, texts) = made.into_iter().unzip();
        (atom.glyphs, atom.texts) = (glyphs, Some(texts));
    }
    Ok(())
}

/// A font which stays as the library writes it gives every glyph of a letter
/// the text of the whole letter. The East Asian font draws an emoji selector or
/// a joiner as a further glyph, that of a space without any width: the letter
/// would then be the text of every space. Such a glyph draws nothing and goes.
fn drop_empty_glyphs(atom: &mut Atom, used: &FontUse) {
    let Some(space) = used.space() else {
        return;
    };
    let empty = |glyph: &PageGlyph| glyph.id == space && glyph.advance == 0.0;
    if atom.glyphs.iter().any(|glyph| !empty(glyph)) {
        atom.glyphs.retain(|glyph| !empty(glyph));
    }
}

/// A letter read from left to right which is as many glyphs as characters, each
/// the font's own glyph for its character, such as a half-width kana and its
/// voiced mark: each glyph can carry its own character. With the whole letter on
/// each, the first kana and the first mark would give both for all their likes.
fn text_of_each_glyph(atom: &mut Atom, text: &str, used: &FontUse) {
    let letter = &text[atom.range.clone()];
    if atom.right_to_left || atom.glyphs.len() < 2 || atom.glyphs.len() != letter.chars().count() {
        return;
    }
    let Ok(font) = FontRef::from_index(used.data.data(), used.index) else {
        return;
    };
    let charmap = font.charmap();
    let own = letter
        .chars()
        .zip(&atom.glyphs)
        .all(|(character, glyph)| charmap.map(character).map(|own| own.to_u32()) == Some(glyph.id));
    if own {
        atom.texts = Some(letter.chars().map(String::from).collect());
    }
}

/// Signs which the East Asian font draws with the glyph of another character,
/// such as the double dash of U+2015 with that of U+2014. Readers would give one
/// of the two for both, so an East Asian document takes the sign from the fonts
/// of other documents when the other one is in it too, and keeps the East Asian
/// shape otherwise. Invisible signs, the no-break space and the non-breaking
/// hyphen look the same elsewhere and are always taken. Only in Chinese is the
/// bullet the middle dot.
fn shares_an_east_asian_glyph(
    character: char,
    in_the_document: &HashSet<char>,
    chinese: bool,
) -> bool {
    if is_invisible_sign(character) || matches!(character, '\u{a0}' | '\u{2011}') {
        return true;
    }
    // The circled digits of one series stand for those of another.
    let at_the_same_place =
        |first: u32, partner: u32| char::from_u32(u32::from(character) - first + partner);
    let partners: [Option<char>; 3] = match character {
        '\u{2bb}' => [Some('\u{2018}'), None, None],
        '\u{2003}' => [Some('\u{3000}'), None, None],
        '\u{2012}' => [Some('\u{2013}'), None, None],
        '\u{2015}' => [Some('\u{2014}'), None, None],
        '\u{2022}' if chinese => [Some('\u{b7}'), Some('\u{2027}'), Some('\u{30fb}')],
        '\u{2027}' if chinese => [Some('\u{b7}'), Some('\u{2022}'), Some('\u{30fb}')],
        '\u{2027}' => [Some('\u{30fb}'), None, None],
        '\u{2035}' => [Some('\u{ff40}'), None, None],
        '\u{2215}' => [Some('\u{ff0f}'), None, None],
        '\u{22ef}' => [Some('\u{2026}'), None, None],
        '\u{2329}' => [Some('\u{3008}'), None, None],
        '\u{232a}' => [Some('\u{3009}'), None, None],
        '\u{2780}'..='\u{2789}' => [at_the_same_place(0x2780, 0x2460), None, None],
        '\u{278a}'..='\u{2793}' => [at_the_same_place(0x278a, 0x2776), None, None],
        '\u{2b95}' => [Some('\u{27a1}'), None, None],
        '\u{1f10b}' => [Some('\u{24ea}'), None, None],
        '\u{1f10c}' => [Some('\u{24ff}'), None, None],
        _ => return false,
    };
    partners
        .iter()
        .flatten()
        .any(|partner| in_the_document.contains(partner))
}

/// What an East Asian document takes some of its text from.
struct Others<'a> {
    /// The families in the order of other documents.
    names: &'a [FontFamilyName<'a>],
    /// Whether the East Asian font has a glyph of its own for a character.
    has_glyph: &'a dyn Fn(char) -> bool,
    /// Whether a sign is taken from the other families.
    elsewhere: &'a dyn Fn(char) -> bool,
}

fn shape(
    font_context: &mut FontContext,
    layout_context: &mut LayoutContext<()>,
    names: &[FontFamilyName<'_>],
    others: Option<Others<'_>>,
    language: &str,
    line: &Line,
    line_height: f32,
) -> parley::Layout<()> {
    let mut builder = layout_context.ranged_builder(font_context, &line.text, 1.0, false);
    builder.set_base_direction(match line.direction {
        Direction::LeftToRight => BaseDirection::Ltr,
        Direction::RightToLeft => BaseDirection::Rtl,
    });
    builder.push_default(StyleProperty::FontFamily(FontFamily::List(Cow::Borrowed(
        names,
    ))));
    builder.push_default(StyleProperty::FontSize(size(line.style)));
    builder.push_default(StyleProperty::FontWeight(match line.style {
        Style::Body => FontWeight::NORMAL,
        Style::Title | Style::Heading => FontWeight::BOLD,
    }));
    builder.push_default(StyleProperty::LineHeight(LineHeight::FontSizeRelative(
        line_height,
    )));
    builder.push_default(StyleProperty::OverflowWrap(OverflowWrap::Anywhere));
    builder.push_default(StyleProperty::Locale(Language::parse(language).ok()));
    // A soft hyphen is no place to break: no hyphen would be drawn there, and
    // the word would be cut in two without a sign.
    for (at, soft_hyphen) in line.text.match_indices('\u{ad}') {
        builder.push(
            StyleProperty::TextWrapMode(TextWrapMode::NoWrap),
            at..at + soft_hyphen.len(),
        );
    }
    if let Some(others) = others {
        let signs = line
            .text
            .char_indices()
            .filter(|&(_, character)| (others.elsewhere)(character))
            .map(|(at, character)| at..at + character.len_utf8());
        for range in accented_stretches(&line.text, others.has_glyph)
            .into_iter()
            .chain(signs)
        {
            let names = Cow::Borrowed(others.names);
            builder.push(StyleProperty::FontFamily(FontFamily::List(names)), range);
        }
    }
    let mut layout = builder.build(&line.text);
    layout.set_alignment(Alignment::Start, AlignmentOptions::default());
    layout.break_all_lines(Some(PAGE_WIDTH - 2.0 * MARGIN));
    layout
}

/// The stretches of words in Latin, Greek or Cyrillic letters which the East
/// Asian font does not give back whole: a Latin letter beyond ASCII, a mark, or a
/// Greek or Cyrillic letter it has no glyph for. The words of a stretch stand side
/// by side, as the parts of a name do, so that a name is not written in two
/// typefaces.
///
/// An East Asian document takes these from the fonts of other documents. The
/// East Asian font stays as the library writes it, and builds some such letters
/// from two glyphs which readers then give back doubled.
fn accented_stretches(text: &str, has_glyph: &dyn Fn(char) -> bool) -> Vec<Range<usize>> {
    let scripts = CodePointMapData::<Script>::new();
    let mut stretches = Vec::new();
    // Where the stretch starts, where its last letter ends, its script and
    // whether one of its letters asks for another font.
    let mut stretch: Option<(usize, usize, Script, bool)> = None;
    for (at, character) in text.char_indices().chain([(text.len(), '\n')]) {
        let script = scripts.get(character);
        let letter = matches!(script, Script::Latin | Script::Greek | Script::Cyrillic);
        let mark = stretch.is_some() && script == Script::Inherited;
        if !letter && !mark {
            if !matches!(character, ' ' | '\u{a0}' | '-' | '.' | '\'' | '\u{2019}')
                && let Some((start, end, _, true)) = stretch.take()
            {
                stretches.push(start..end);
            }
            continue;
        }
        if letter
            && stretch.is_some_and(|(_, _, of, _)| of != script)
            && let Some((start, end, _, true)) = stretch.take()
        {
            stretches.push(start..end);
        }
        let (start, _, of, accented) = stretch
            .filter(|&(_, _, of, _)| mark || of == script)
            .unwrap_or((at, at, script, false));
        let asks = if mark {
            true
        } else if script == Script::Latin {
            !character.is_ascii()
        } else {
            !has_glyph(character)
        };
        stretch = Some((start, at + character.len_utf8(), of, accented || asks));
    }
    stretches
}

/// The atoms of a line from left to right, and where the first one starts.
fn atoms(line: &parley::Line<'_, ()>, fonts: &mut Vec<FontUse>) -> (Vec<Atom>, f32) {
    let mut atoms = Vec::new();
    for run in line.runs() {
        let synthesis = run.synthesis();
        let used = FontUse {
            data: run.font().data.clone(),
            index: run.font().index,
            variations: synthesis
                .variation_settings()
                .map(|(tag, value)| (tag.to_bytes(), value))
                .collect(),
            outline: synthesis.embolden(),
        };
        let outline = used.outline;
        let key = used.key();
        let font = fonts
            .iter()
            .position(|font| font.key() == key)
            .unwrap_or_else(|| {
                fonts.push(used);
                fonts.len() - 1
            });

        // A cluster without glyphs of its own belongs to the one before it.
        let mut of_run: Vec<Atom> = Vec::new();
        let mut before_the_first: Option<usize> = None;
        for cluster in run.clusters() {
            let range = cluster.text_range();
            let glyphs: Vec<PageGlyph> = if cluster.is_ligature_continuation() {
                Vec::new()
            } else {
                cluster
                    .glyphs()
                    .map(|glyph| PageGlyph {
                        id: glyph.id,
                        advance: glyph.advance,
                        x_offset: glyph.x,
                        y_offset: glyph.y,
                    })
                    .collect()
            };
            match of_run.last_mut() {
                Some(atom) if glyphs.is_empty() => atom.range.end = range.end,
                _ if glyphs.is_empty() => {
                    before_the_first.get_or_insert(range.start);
                }
                _ => of_run.push(Atom {
                    range: before_the_first.take().unwrap_or(range.start)..range.end,
                    right_to_left: run.is_rtl(),
                    font,
                    outline,
                    glyphs,
                    texts: None,
                }),
            }
        }
        if run.is_rtl() {
            of_run.reverse();
        }
        atoms.append(&mut of_run);
    }
    let metrics = line.metrics();
    (atoms, metrics.offset + metrics.inline_min_coord)
}

/// Give a piece the glyphs of its letters, which stand from left to right, and
/// the text they stand for in the same order. The library then takes no piece
/// for reversed: Firefox would cut a line into words at each such mark.
fn fill(piece: &mut Piece, atoms: &[Atom], members: Vec<usize>, text: &str) {
    for index in members {
        let atom = &atoms[index];
        let mut add = |part: &str| {
            let start = piece.text.len();
            piece.text.push_str(part);
            start..piece.text.len()
        };
        let of_glyphs = match &atom.texts {
            None => vec![add(&text[atom.range.clone()]); atom.glyphs.len()],
            Some(texts) => texts.iter().map(|part| add(part)).collect(),
        };
        piece
            .glyphs
            .extend(atom.glyphs.iter().copied().zip(of_glyphs));
    }
}

/// Cut a line into its pieces, one for each stretch of one font and one way of
/// drawing it.
fn pieces(atoms: Vec<Atom>, text: &str, left: f32) -> Vec<Piece> {
    let mut pieces: Vec<Piece> = Vec::new();
    let mut members: Vec<Vec<usize>> = Vec::new();
    let mut previous = None;
    let mut x = left;
    for (index, atom) in atoms.iter().enumerate() {
        let group = (atom.font, atom.outline);
        if previous != Some(group) {
            pieces.push(Piece {
                x,
                font: atom.font,
                outline: atom.outline,
                text: String::new(),
                glyphs: Vec::new(),
            });
            members.push(Vec::new());
            previous = Some(group);
        }
        if let Some(members) = members.last_mut() {
            members.push(index);
        }
        x += atom.advance();
    }
    for (piece, members) in pieces.iter_mut().zip(members) {
        fill(piece, &atoms, members, text);
    }
    pieces
}

#[cfg(test)]
mod tests {
    //! What the new glyphs draw is what the glyphs of the fonts drew. These read
    //! the font set of the folder `KAREERO_PDF_FONTS`.

    use std::path::Path;

    use skrifa::GlyphId;
    use skrifa::instance::{LocationRef, Size};
    use skrifa::outline::{DrawSettings, OutlinePen};

    use super::*;

    /// Further than rounding moves a point, in points.
    const NEAR: f32 = 0.06;

    #[derive(Default)]
    struct Points {
        at: (f32, f32),
        found: Vec<(f32, f32)>,
    }

    impl Points {
        fn add(&mut self, x: f32, y: f32) {
            self.found.push((self.at.0 + x, self.at.1 + y));
        }
    }

    impl OutlinePen for Points {
        fn move_to(&mut self, x: f32, y: f32) {
            self.add(x, y);
        }
        fn line_to(&mut self, x: f32, y: f32) {
            self.add(x, y);
        }
        fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
            self.add(a, b);
            self.add(x, y);
        }
        fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
            self.add(a, b);
            self.add(c, d);
            self.add(x, y);
        }
        fn close(&mut self) {}
    }

    /// The points of the outlines of glyphs drawn one after another.
    fn ink(points: &mut Points, data: &[u8], index: u32, glyphs: &[PageGlyph], x: f32, size: f32) {
        let font = FontRef::from_index(data, index).expect("a font");
        let mut pen = x;
        for glyph in glyphs {
            points.at = (pen + glyph.x_offset, -glyph.y_offset);
            if let Some(outline) = font.outline_glyphs().get(GlyphId::new(glyph.id)) {
                let settings = DrawSettings::unhinted(Size::new(size), LocationRef::default());
                outline.draw(settings, points).expect("an outline");
            }
            pen += glyph.advance;
        }
    }

    /// Every point of one list has a point of the other beside it, and both have
    /// as many.
    fn same_places(mut before: Vec<(f32, f32)>, mut after: Vec<(f32, f32)>, what: &str) {
        assert_eq!(before.len(), after.len(), "points of {what}");
        before.sort_by(|a, b| a.0.total_cmp(&b.0));
        after.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (from, into) in [(&before, &after), (&after, &before)] {
            for &(x, y) in from {
                let start = into.partition_point(|point| point.0 < x - NEAR);
                let beside = into[start..]
                    .iter()
                    .take_while(|point| point.0 <= x + NEAR)
                    .any(|point| (point.1 - y).abs() <= NEAR);
                assert!(beside, "ink moved in {what} at {x} {y}");
            }
        }
    }

    fn fonts() -> &'static FontSet {
        static FONTS: std::sync::OnceLock<FontSet> = std::sync::OnceLock::new();
        FONTS.get_or_init(|| {
            let folder = std::env::var_os("KAREERO_PDF_FONTS")
                .expect("set KAREERO_PDF_FONTS to the folder with the files of fonts/sources.json");
            FontSet::load(Path::new(&folder)).expect("the font set loads")
        })
    }

    /// Shape every line, give its glyphs their text, and compare each line on the
    /// page with what was shaped. Answer every piece with its line.
    fn drawn(
        language: &str,
        direction: Direction,
        nastaliq: bool,
        lines: &[(Style, String)],
    ) -> Vec<Vec<Piece>> {
        let document = Document {
            title: "Ink".into(),
            language: language.into(),
            regional_form: RegionalForm::from_language(language),
            nastaliq,
            letter: false,
            lines: lines
                .iter()
                .map(|(style, text)| Line {
                    style: *style,
                    direction,
                    text: text.clone(),
                })
                .collect(),
        };
        let chain = fonts().chain(&document);
        let names: Vec<FontFamilyName<'_>> = chain
            .iter()
            .map(|face| FontFamilyName::Named(Cow::Borrowed(face.name.as_str())))
            .collect();
        let mut font_context = FontContext {
            collection: fonts().collection.clone(),
            source_cache: Default::default(),
        };
        let mut layout_context = LayoutContext::<()>::new();
        let mut drawn = Vec::new();
        for line in &document.lines {
            let size = size(line.style);
            let layout = shape(
                &mut font_context,
                &mut layout_context,
                &names,
                None,
                language,
                line,
                LINE_HEIGHT,
            );
            for shaped in layout.lines() {
                let mut used = Vec::new();
                let (mut atoms, left) = atoms(&shaped, &mut used);
                let mut before = Points::default();
                let mut x = left;
                for atom in &atoms {
                    let font = &used[atom.font];
                    let data = font.data.data();
                    ink(&mut before, data, font.index, &atom.glyphs, x, size);
                    x += atom.advance();
                }

                let mut copies = Copies::default();
                assign_text(&mut atoms, &line.text, &used, size, &mut copies).expect("room");
                let pieces = pieces(atoms, &line.text, left);
                let mut after = Points::default();
                for piece in &pieces {
                    let font = &used[piece.font];
                    let key = (font.data.id(), font.index);
                    let copy = copies
                        .fonts
                        .get(&key)
                        .and_then(Option::as_ref)
                        .and_then(|copy| copy.build(font.data.data(), font.index))
                        .map(|built| built.expect("a copy"));
                    let (data, index) = match &copy {
                        Some(copy) => (copy.as_slice(), 0),
                        None => (font.data.data(), font.index),
                    };
                    let glyphs: Vec<PageGlyph> =
                        piece.glyphs.iter().map(|(glyph, _)| *glyph).collect();
                    ink(&mut after, data, index, &glyphs, piece.x, size);
                }
                same_places(before.found, after.found, &line.text);
                drawn.push(pieces);
            }
        }
        drawn
    }

    fn sample(name: &str) -> (String, Direction, Vec<(Style, String)>) {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/samples/{name}.json"));
        let sample: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).expect("a sample")).expect("JSON");
        let direction = match sample["direction"].as_str() {
            Some("rtl") => Direction::RightToLeft,
            _ => Direction::LeftToRight,
        };
        let lines = ["cv", "letter"]
            .iter()
            .flat_map(|kind| sample[kind].as_array().expect("lines"))
            .map(|line| {
                let style = match line["style"].as_str() {
                    Some("title") => Style::Title,
                    Some("heading") => Style::Heading,
                    _ => Style::Body,
                };
                (style, line["text"].as_str().expect("text").into())
            })
            .collect();
        (
            sample["language"].as_str().expect("a language").into(),
            direction,
            lines,
        )
    }

    /// Text of one character which takes no width.
    fn mark(text: &str) -> bool {
        matches!(
            CodePointMapData::<icu_properties::props::GeneralCategory>::new()
                .get(text.chars().next().unwrap_or(' ')),
            icu_properties::props::GeneralCategory::NonspacingMark
        )
    }

    #[test]
    fn new_glyphs_draw_the_shaped_letters_where_they_were() {
        let mut marks = 0;
        // In the Nastaliq style letters stand at different heights.
        for (name, nastaliq) in [
            ("arabic", false),
            ("urdu", false),
            ("urdu", true),
            ("thaana", false),
            ("hebrew", false),
            ("hindi", false),
            ("thai", false),
            ("tibetan", false),
        ] {
            let (language, direction, lines) = sample(name);
            for line in drawn(&language, direction, nastaliq, &lines) {
                if direction == Direction::RightToLeft {
                    // Firefox reads each stretch of one font by itself.
                    assert!(
                        line.windows(2).all(|two| two[0].font == two[1].font),
                        "{name}"
                    );
                }
                for piece in &line {
                    for (glyph, range) in &piece.glyphs {
                        // Without any width Chrome's engine loses the character
                        // when asked by area; with more, pdf.js reads a space.
                        assert!(glyph.advance > 0.0, "{name}");
                        if mark(&piece.text[range.clone()]) {
                            assert!(glyph.advance < 0.05, "{name}: {}", glyph.advance);
                            marks += 1;
                        }
                    }
                }
            }
        }
        assert!(marks > 100, "{marks}");
    }

    /// Read from right to left, the glyph which draws a letter stands after those
    /// which carry its other characters, and its parts have to move back.
    #[test]
    fn a_letter_of_two_characters_read_from_right_to_left_stays_in_place() {
        let folder = std::env::var_os("KAREERO_PDF_FONTS").expect("the folder of the fonts");
        let data = std::fs::read(Path::new(&folder).join("NotoSansHebrew-Regular.ttf"))
            .expect("the Hebrew font");
        let font = FontRef::from_index(&data, 0).expect("a font");
        let id = font.charmap().map('\u{5d0}').expect("a glyph").to_u32();
        let glyph = PageGlyph {
            id,
            advance: 6.3,
            x_offset: 0.0,
            y_offset: 0.0,
        };
        let text = "\u{5d0}\u{5dc}";
        let mut copy = PrivateFont::new(&data, 0).expect("a copy");
        let room = Room {
            widths: share(text, 600),
            moved_by: 0.0,
        };
        let made = new_glyphs(text, &[glyph], &room, true, 10.5, &mut copy).expect("room");
        let built = copy.build(&data, 0).expect("added").expect("a copy");
        let glyphs: Vec<PageGlyph> = made.iter().map(|(glyph, _)| *glyph).collect();
        let (mut before, mut after) = (Points::default(), Points::default());
        ink(&mut before, &data, 0, &[glyph], 0.0, 10.5);
        ink(&mut after, &built, 0, &glyphs, 0.0, 10.5);
        same_places(before.found, after.found, text);
    }

    /// Letters taken into the copy of a font without a bold file keep their own
    /// bold weight.
    #[test]
    fn a_bold_letter_taken_into_another_font_gets_no_outline() {
        let lines = [(Style::Heading, "\u{712}\u{72c}\u{710} Excel".to_string())];
        let drawn = drawn("syr", Direction::RightToLeft, false, &lines);
        // The Syriac letters are thickened; the Latin ones are bold already.
        for piece in &drawn[0] {
            if piece.text.contains('\u{712}') {
                assert!(piece.outline);
            }
            if piece.text.contains('E') {
                assert!(!piece.outline);
            }
        }
        assert!(drawn[0].iter().any(|piece| piece.outline));
        assert!(drawn[0].iter().any(|piece| !piece.outline));
    }

    #[test]
    fn latin_words_with_a_letter_beyond_ascii_are_taken_with_their_neighbours() {
        let text = "Dvořák と Čapek の会社, Zoe, Z\u{307}ak, María Rossi 山田 Jean-Pierre Müller.";
        // As the East Asian font, which has no precomposed accented Greek.
        let has_glyph = |character: char| !"\u{3ac}\u{40c}".contains(character);
        let stretches: Vec<&str> = accented_stretches(text, &has_glyph)
            .into_iter()
            .map(|stretch| &text[stretch])
            .collect();
        assert_eq!(
            stretches,
            [
                "Dvořák",
                "Čapek",
                "Z\u{307}ak",
                "María Rossi",
                "Jean-Pierre Müller"
            ]
        );
        let text = "Αθήνα και \u{398}\u{3ac}\u{3c3}\u{3bf}\u{3c2}、Москва、\u{40c}ирил Ѓорги、Zoé \u{3ac}λφα";
        let stretches: Vec<&str> = accented_stretches(text, &has_glyph)
            .into_iter()
            .map(|stretch| &text[stretch])
            .collect();
        assert_eq!(
            stretches,
            ["Αθήνα και Θάσος", "\u{40c}ирил Ѓорги", "Zoé", "\u{3ac}λφα"]
        );
    }

    #[test]
    fn a_line_does_not_break_at_a_soft_hyphen() {
        let line = Line {
            style: Style::Body,
            direction: Direction::LeftToRight,
            text: "Verwaltungs\u{ad}angestellte und Kun\u{ad}den\u{ad}betreuung ".repeat(20),
        };
        let document = Document {
            title: "Breaks".into(),
            language: "de".into(),
            regional_form: None,
            nastaliq: false,
            letter: false,
            lines: vec![line.clone()],
        };
        let chain = fonts().chain(&document);
        let names: Vec<FontFamilyName<'_>> = chain
            .iter()
            .map(|face| FontFamilyName::Named(Cow::Borrowed(face.name.as_str())))
            .collect();
        let mut font_context = FontContext {
            collection: fonts().collection.clone(),
            source_cache: Default::default(),
        };
        let layout = shape(
            &mut font_context,
            &mut LayoutContext::new(),
            &names,
            None,
            "de",
            &line,
            LINE_HEIGHT,
        );
        assert!(layout.lines().count() > 5);
        for shaped in layout.lines() {
            let text = &line.text[shaped.text_range()];
            assert!(text.ends_with(' '), "{text:?}");
        }
    }

    /// Each width rounds down to a whole unit. What that loses is taken back.
    #[test]
    fn rounding_of_widths_does_not_add_up_over_a_line() {
        let folder = std::env::var_os("KAREERO_PDF_FONTS").expect("the folder of the fonts");
        let data = std::fs::read(Path::new(&folder).join("NotoSans-Regular.ttf")).expect("a font");
        let used = [FontUse {
            data: Blob::new(Arc::new(data)),
            index: 0,
            variations: Vec::new(),
            outline: false,
        }];
        // 600.4 units of a font of 1,000 units, at 10 points.
        let atoms: Vec<Atom> = (0..100)
            .map(|at| Atom {
                range: at..at + 1,
                right_to_left: false,
                font: 0,
                outline: false,
                glyphs: vec![PageGlyph {
                    id: 1,
                    advance: 6.004,
                    x_offset: 0.0,
                    y_offset: 0.0,
                }],
                texts: None,
            })
            .collect();
        let rooms = rooms(
            &atoms,
            &"a".repeat(100),
            &used,
            10.0,
            &mut Copies::default(),
        );
        let written: u32 = rooms
            .iter()
            .flatten()
            .flat_map(|room| &room.widths)
            .map(|&width| u32::from(width))
            .sum();
        assert!(written.abs_diff(60_040) <= 2, "{written}");
    }

    #[test]
    fn a_sign_moves_only_when_its_partner_is_in_the_document() {
        let moves = |sign: char, text: &str, chinese| {
            shares_an_east_asian_glyph(sign, &text.chars().collect(), chinese)
        };
        assert!(!moves('\u{2015}', "\u{2015}\u{2015}", false));
        assert!(moves('\u{2015}', "\u{2015}\u{2014}", false));
        assert!(!moves('\u{2027}', "a\u{2027}b", true));
        assert!(!moves('\u{2022}', "\u{2022} \u{30fb}", false));
        assert!(moves('\u{2022}', "\u{2022} \u{b7}", true));
        for (sign, partner) in [
            ('\u{2780}', '\u{2460}'),
            ('\u{2789}', '\u{2469}'),
            ('\u{278a}', '\u{2776}'),
            ('\u{2793}', '\u{277f}'),
        ] {
            assert!(moves(sign, &partner.to_string(), false), "{sign}");
            assert!(!moves(sign, "1", false), "{sign}");
        }
        assert!(moves('\u{a0}', "", false));
    }

    #[test]
    fn lines_of_tall_scripts_have_their_own_height() {
        assert_eq!(line_height_of("Maria", false), LINE_HEIGHT);
        assert_eq!(line_height_of("2019 བོད", false), TIBETAN_LINE_HEIGHT);
        assert_eq!(line_height_of("မြန်မာ", false), BURMESE_LINE_HEIGHT);
        assert_eq!(line_height_of("Maria", true), NASTALIQ_LINE_HEIGHT);
    }
}
