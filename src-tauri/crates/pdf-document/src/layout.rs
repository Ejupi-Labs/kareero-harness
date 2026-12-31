//! Each line of the input as a paragraph: its lines on the page, and in each the
//! pieces which are drawn one at a time.

use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use parley::fontique::Blob;
use parley::{
    Alignment, AlignmentOptions, BaseDirection, FontContext, FontFamily, FontFamilyName,
    FontWeight, Language, LayoutContext, LineHeight, OverflowWrap, StyleProperty,
};
use skrifa::{FontRef, MetadataProvider};

use crate::characters::note;
use crate::fonts::{Face, FontSet};
use crate::glyph_text::{PageGlyph, belongs_to_the_letter_before, new_glyphs, script_of};
use crate::private_font::{PrivateFont, TooManyGlyphs};
use crate::{
    Answer, Direction, Document, Limit, Line, MOST_CHARACTERS_IN_A_CLUSTER, Style, WriteError,
};

/// A4 in points, with margins of 25.4 mm.
pub(crate) const PAGE_WIDTH: f32 = 595.276;
pub(crate) const PAGE_HEIGHT: f32 = 841.89;
pub(crate) const MARGIN: f32 = 72.0;
pub(crate) const LINE_HEIGHT: f32 = 1.3;
/// Nastaliq letters hang far below one another: at 1.3 its lines run into each other.
const NASTALIQ_LINE_HEIGHT: f32 = 2.0;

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
    let line_height = if chain.iter().any(Face::is_nastaliq) {
        NASTALIQ_LINE_HEIGHT
    } else {
        LINE_HEIGHT
    };

    let mut missing = Vec::new();
    let mut too_long = false;
    let mut paragraphs: Vec<Paragraph> = document
        .lines
        .iter()
        .enumerate()
        .map(|(number, line)| {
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
                let right_to_left = atoms.iter().any(|atom| atom.right_to_left);
                let pieces = pieces(atoms, &line.text, &paragraph.fonts, left);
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
    if atoms.iter().any(|atom| atom.right_to_left) {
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

    // Reading order, so that a new glyph gets the same number in every run.
    let mut logical: Vec<usize> = (0..atoms.len()).collect();
    logical.sort_by_key(|&index| atoms[index].range.start);
    for index in logical {
        let atom = &mut atoms[index];
        let Some(copy) = copies.of(&fonts[atom.font]) else {
            continue;
        };
        let made = new_glyphs(
            &text[atom.range.clone()],
            &atom.glyphs,
            atom.right_to_left,
            size,
            copy,
        )?;
        let (glyphs, texts) = made.into_iter().unzip();
        (atom.glyphs, atom.texts) = (glyphs, Some(texts));
    }
    Ok(())
}

fn shape(
    font_context: &mut FontContext,
    layout_context: &mut LayoutContext<()>,
    names: &[FontFamilyName<'_>],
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
    let mut layout = builder.build(&line.text);
    layout.set_alignment(Alignment::Start, AlignmentOptions::default());
    layout.break_all_lines(Some(PAGE_WIDTH - 2.0 * MARGIN));
    layout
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

/// Cut a line into its pieces, one for each stretch of one font.
fn pieces(mut atoms: Vec<Atom>, text: &str, fonts: &[FontUse], left: f32) -> Vec<Piece> {
    let mut logical: Vec<usize> = (0..atoms.len()).collect();
    logical.sort_by_key(|&index| atoms[index].range.start);
    let is_space = |atom: &Atom| &text[atom.range.clone()] == " ";

    // A space is drawn with the font of the word which follows it, so that one
    // call holds both. It keeps its width.
    for (place, &index) in logical.iter().enumerate() {
        if !is_space(&atoms[index]) || atoms[index].glyphs.len() != 1 {
            continue;
        }
        let neighbour = logical[place + 1..]
            .iter()
            .chain(logical[..place].iter().rev())
            .find(|&&other| !is_space(&atoms[other]))
            .map(|&other| atoms[other].font);
        if let Some(font) = neighbour
            && let Some(space) = fonts[font].space()
        {
            atoms[index].font = font;
            atoms[index].glyphs[0].id = space;
        }
    }

    let mut pieces: Vec<Piece> = Vec::new();
    let mut members: Vec<Vec<usize>> = Vec::new();
    let mut previous = None;
    let mut x = left;
    for (index, atom) in atoms.iter().enumerate() {
        let group = atom.font;
        if previous != Some(group) {
            pieces.push(Piece {
                x,
                font: atom.font,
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
