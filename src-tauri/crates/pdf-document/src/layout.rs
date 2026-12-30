//! Each line of the input as a paragraph: its lines on the page, and in each the
//! pieces which are drawn and tagged one at a time.

use std::borrow::Cow;
use std::ops::Range;

use parley::fontique::Blob;
use parley::{
    Alignment, AlignmentOptions, BaseDirection, FontContext, FontFamily, FontFamilyName,
    FontWeight, Language, LayoutContext, LineHeight, OverflowWrap, StyleProperty,
};
use skrifa::{FontRef, MetadataProvider};

use crate::characters::note;
use crate::fonts::{Face, FontSet};
use crate::{
    Answer, Direction, Document, DrawingOrder, Limit, Line, MOST_CHARACTERS_IN_A_CLUSTER, Style,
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

/// A glyph, measured in points.
#[derive(Clone, Copy)]
pub(crate) struct PageGlyph {
    pub id: u32,
    pub advance: f32,
    pub x_offset: f32,
    /// Downwards.
    pub y_offset: f32,
}

/// The glyphs which stand for one stretch of the text.
#[derive(Clone)]
struct Atom {
    range: Range<usize>,
    right_to_left: bool,
    font: usize,
    glyphs: Vec<PageGlyph>,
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
    /// Where the piece stands in reading order, as a byte of the text.
    pub start: usize,
    /// Each glyph with the stretch of the text it stands for.
    pub glyphs: Vec<(PageGlyph, Range<usize>)>,
}

pub(crate) struct VisualLine {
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
) -> Result<Vec<Paragraph>, Answer> {
    let mut font_context = FontContext {
        collection: fonts.collection.clone(),
        source_cache: Default::default(),
    };
    let mut layout_context = LayoutContext::<()>::new();
    let names: Vec<FontFamilyName<'_>> = chain
        .iter()
        .map(|face| FontFamilyName::Named(Cow::Borrowed(face.name.as_str())))
        .collect();
    let line_height = if chain.first().is_some_and(Face::is_nastaliq) {
        NASTALIQ_LINE_HEIGHT
    } else {
        LINE_HEIGHT
    };

    let mut missing = Vec::new();
    let mut too_long = false;
    let paragraphs = document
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
                let (atoms, left) = atoms(&shaped, &mut paragraph.fonts);
                for atom in &atoms {
                    // The libraries count the glyphs of a cluster in one byte.
                    too_long |= line.text[atom.range.clone()].chars().count()
                        > MOST_CHARACTERS_IN_A_CLUSTER;
                    if atom.glyphs.iter().any(|glyph| glyph.id == 0) {
                        note(&mut missing, number, line.text[atom.range.clone()].into());
                    }
                }
                let pieces = pieces(
                    atoms,
                    &line.text,
                    &paragraph.fonts,
                    left,
                    document.drawing_order,
                );
                paragraph.lines.push(VisualLine {
                    baseline: metrics.baseline - metrics.block_min_coord,
                    pieces,
                });
            }
            paragraph
        })
        .collect();
    if too_long {
        Err(Answer::TooLarge(Limit::CharactersInACluster))
    } else if !missing.is_empty() {
        Err(Answer::MissingCharacters(missing))
    } else {
        Ok(paragraphs)
    }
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

/// Cut a line into its pieces. A line with right-to-left text is cut into words,
/// each with the space before it, so that the tags can list them as read.
fn pieces(
    mut atoms: Vec<Atom>,
    text: &str,
    fonts: &[FontUse],
    left: f32,
    order: DrawingOrder,
) -> Vec<Piece> {
    let mut logical: Vec<usize> = (0..atoms.len()).collect();
    logical.sort_by_key(|&index| atoms[index].range.start);
    let is_space = |atom: &Atom| &text[atom.range.clone()] == " ";
    let by_words = atoms.iter().any(|atom| atom.right_to_left);

    // A space is drawn with the font of the word which follows it, so that one
    // call can hold both. It keeps its width.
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

    let mut words = vec![0; atoms.len()];
    if by_words {
        let (mut word, mut letters, mut waiting) = (0, false, Vec::new());
        for &index in &logical {
            if is_space(&atoms[index]) {
                waiting.push(index);
            } else {
                if letters && !waiting.is_empty() {
                    word += 1;
                }
                letters = true;
                words[index] = word;
                for space in waiting.drain(..) {
                    words[space] = word;
                }
            }
        }
        for space in waiting {
            words[space] = word;
        }
    }

    let mut pieces: Vec<Piece> = Vec::new();
    let mut previous = None;
    let mut x = left;
    for (index, atom) in atoms.iter().enumerate() {
        let group = (atom.font, words[index]);
        if previous != Some(group) {
            pieces.push(Piece {
                x,
                font: atom.font,
                start: atom.range.start,
                glyphs: Vec::new(),
            });
            previous = Some(group);
        }
        if let Some(piece) = pieces.last_mut() {
            piece.start = piece.start.min(atom.range.start);
            piece
                .glyphs
                .extend(atom.glyphs.iter().map(|glyph| (*glyph, atom.range.clone())));
        }
        x += atom.advance();
    }
    if order == DrawingOrder::Reading {
        pieces.sort_by_key(|piece| piece.start);
    }
    pieces
}
