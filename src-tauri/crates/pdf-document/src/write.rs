//! The pages, their tags and the data of the file.

use std::collections::HashMap;
use std::num::NonZeroU16;

use krilla::Document as Pdf;
use krilla::SerializeSettings;
use krilla::color::rgb;
use krilla::configure::{Accessibility, ConfigurationBuilder};
use krilla::destination::XyzDestination;
use krilla::geom::Point;
use krilla::metadata::Metadata;
use krilla::num::NormalizedF32;
use krilla::outline::{Outline, OutlineNode};
use krilla::page::PageSettings;
use krilla::paint::{Fill, Stroke};
use krilla::tagging::{ContentTag, Identifier, Tag, TagGroup, TagTree};
use krilla::text::{Font, GlyphId, KrillaGlyph, Tag as AxisTag};

use crate::layout::{self, FontUse, MARGIN, PAGE_HEIGHT, PAGE_WIDTH, Paragraph};
use crate::pages::Placed;
use crate::{Document, Style, WriteError};

/// The thin outline which stands in for a bold file, as a part of the size.
pub(crate) const OUTLINE: f32 = 0.03;
/// The last line of every file. The reader asks for it before it looks further.
pub(crate) const LAST_LINE: &[u8] = b"%pdf-document writer 1\n";

fn library(message: impl Into<String>) -> WriteError {
    WriteError::Library(message.into())
}

fn krilla_font(used: &FontUse) -> Result<Font, WriteError> {
    let (data, _) = used.data.clone().into_raw_parts();
    let variations: Vec<(AxisTag, f32)> = used
        .variations
        .iter()
        .map(|(tag, value)| (AxisTag::new(tag), *value))
        .collect();
    Font::new_variable(data.into(), used.index, &variations)
        .ok_or_else(|| library("a font cannot be read"))
}

pub(crate) fn pdf(
    document: &Document,
    paragraphs: &[Paragraph],
    placed: &Placed,
) -> Result<Vec<u8>, WriteError> {
    let configuration = ConfigurationBuilder::new()
        .with_accessibility_validator(Accessibility::UA1)
        .finish()
        .map_err(|error| library(format!("{error:?}")))?;
    let mut pdf = Pdf::new_with(SerializeSettings {
        configuration,
        ..Default::default()
    });
    let size = PageSettings::from_wh(PAGE_WIDTH, PAGE_HEIGHT)
        .ok_or_else(|| library("the page has no size"))?;
    let paint: krilla::paint::Paint = rgb::Color::new(0x22, 0x22, 0x22).into();

    let mut fonts: HashMap<_, Font> = HashMap::new();
    // For each paragraph what was drawn, line by line.
    let mut drawn: Vec<Vec<(Identifier, Option<&str>)>> =
        paragraphs.iter().map(|_| Vec::new()).collect();
    let mut outline = Outline::new();
    let mut entries = 0;

    for number in 0..placed.pages {
        let mut page = pdf.start_page_with(size.clone());
        let mut surface = page.surface();
        surface.set_fill(Some(Fill {
            paint: paint.clone(),
            ..Default::default()
        }));
        for place in placed.places.iter().filter(|place| place.page == number) {
            let paragraph = &paragraphs[place.paragraph];
            let line = &paragraph.lines[place.line];
            let size = layout::size(paragraph.style);
            let top = MARGIN + place.top;
            if paragraph.style != Style::Body && place.line == 0 && !paragraph.is_blank() {
                outline.push_child(OutlineNode::new(
                    paragraph.text.clone(),
                    XyzDestination::new(number, Point::from_xy(MARGIN, top)),
                ));
                entries += 1;
            }
            // A line with right-to-left text is one tagged piece: its text in
            // the order of reading stands beside it in the tags.
            let whole = line
                .reading
                .as_deref()
                .map(|reading| (surface.start_tagged(ContentTag::Other), reading));
            for piece in &line.pieces {
                let used = &paragraph.fonts[piece.font];
                let font = match fonts.entry(used.key()) {
                    std::collections::hash_map::Entry::Occupied(entry) => entry.get().clone(),
                    std::collections::hash_map::Entry::Vacant(entry) => {
                        entry.insert(krilla_font(used)?).clone()
                    }
                };
                let glyphs: Vec<KrillaGlyph> = piece
                    .glyphs
                    .iter()
                    .map(|(glyph, range)| {
                        KrillaGlyph::new(
                            GlyphId::new(glyph.id),
                            glyph.advance / size,
                            glyph.x_offset / size,
                            -glyph.y_offset / size,
                            0.0,
                            range.clone(),
                            None,
                        )
                    })
                    .collect();
                surface.set_stroke(piece.outline.then(|| Stroke {
                    paint: paint.clone(),
                    width: size * OUTLINE,
                    opacity: NormalizedF32::ONE,
                    ..Default::default()
                }));
                let identifier = whole
                    .is_none()
                    .then(|| surface.start_tagged(ContentTag::Other));
                surface.draw_glyphs(
                    Point::from_xy(MARGIN + piece.x, top + line.baseline),
                    &glyphs,
                    font,
                    &piece.text,
                    size,
                    false,
                );
                if let Some(identifier) = identifier {
                    surface.end_tagged();
                    drawn[place.paragraph].push((identifier, None));
                }
            }
            if let Some((identifier, reading)) = whole {
                surface.end_tagged();
                drawn[place.paragraph].push((identifier, Some(reading)));
            }
        }
        surface.finish();
        page.finish();
    }

    // PDF/UA asks for an outline, also of a document without any heading.
    if entries == 0 {
        outline.push_child(OutlineNode::new(
            document.title.clone(),
            XyzDestination::new(0, Point::from_xy(MARGIN, MARGIN)),
        ));
    }

    let mut tags = TagTree::new().with_lang(Some(document.language.clone()));
    // PDF/UA asks that no heading level be passed over, so a heading with no
    // title before it is of the first level.
    let mut titled = false;
    for (paragraph, pieces) in paragraphs.iter().zip(drawn) {
        // A line without text is an element of its own, so that the file holds
        // every line.
        if pieces.is_empty() {
            let tag: krilla::tagging::TagKind = match paragraph.style {
                Style::Title => Tag::Div.into(),
                Style::Heading => Tag::Section.into(),
                Style::Body => Tag::P.into(),
            };
            tags.push(TagGroup::new(tag));
            continue;
        }
        let tag = match paragraph.style {
            Style::Title => {
                titled = true;
                Tag::Hn(NonZeroU16::MIN, Some(paragraph.text.clone())).into()
            }
            Style::Heading => Tag::Hn(
                NonZeroU16::MIN.saturating_add(u16::from(titled)),
                Some(paragraph.text.clone()),
            )
            .into(),
            Style::Body => krilla::tagging::TagKind::from(Tag::P),
        };
        let mut group = TagGroup::new(tag);
        for (identifier, reading) in pieces {
            match reading {
                Some(reading) => {
                    let span = Tag::Span.with_actual_text(Some(reading.to_string()));
                    let mut span = TagGroup::new(span);
                    span.push(identifier);
                    group.push(span);
                }
                None => group.push(identifier),
            }
        }
        tags.push(group);
    }

    pdf.set_tag_tree(tags);
    pdf.set_outline(outline);
    pdf.set_metadata(
        Metadata::new()
            .title(document.title.clone())
            .language(document.language.clone()),
    );
    let mut bytes = pdf
        .finish()
        .map_err(|error| library(format!("{error:?}")))?;
    bytes.push(b'\n');
    bytes.extend_from_slice(LAST_LINE);
    Ok(bytes)
}
