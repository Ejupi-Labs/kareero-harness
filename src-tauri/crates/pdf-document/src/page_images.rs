//! Each page of a file of the writer as one SVG image which needs nothing from
//! outside itself. See the section on page images of
//! `specs/share-documents-as-pdf/contracts/read-a-prepared-pdf.md`.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use hayro_svg::hayro_interpret::InterpreterSettings;
use hayro_svg::hayro_syntax::Pdf;
use hayro_svg::hayro_syntax::object::dict::keys::FONT_FILE2;
use hayro_svg::hayro_syntax::object::{Object, Stream};
use hayro_svg::{RenderCache, SvgRenderSettings, convert};
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::raw::TableProvider;
use skrifa::{FontRef, GlyphId, MetadataProvider};

use crate::{Refusal, read};

/// The image of one page, in bytes.
pub const MOST_BYTES_IN_A_PAGE_IMAGE: usize = 8 << 20;
/// The images of all pages of a file together.
pub const MOST_BYTES_IN_ALL_PAGE_IMAGES: usize = 32 << 20;

/// Why the pages of a file cannot be shown. The file itself is not touched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoPageImages {
    /// The reader does not accept the file.
    Refused(Refusal),
    /// A page or one of its fonts cannot be drawn.
    CannotBeDrawn,
    /// The images would be larger than the limits above.
    TooLarge,
}

impl std::fmt::Display for NoPageImages {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused(refusal) => refusal.fmt(f),
            Self::CannotBeDrawn => f.write_str("a page of the PDF cannot be drawn"),
            Self::TooLarge => f.write_str("the images of the pages would be too large"),
        }
    }
}

impl std::error::Error for NoPageImages {}

/// The pages of a file which [`read`] accepts, each as an SVG document of its
/// own, in order. The images hold shapes and no text, and are to be shown as
/// images: two of them put into one page of markup would share their names.
pub fn page_images(bytes: &[u8]) -> Result<Vec<String>, NoPageImages> {
    let reading = read(bytes).map_err(NoPageImages::Refused)?;
    // Nothing here is meant to stop the thread; a library still could.
    catch_unwind(AssertUnwindSafe(|| drawn(bytes, reading.pages)))
        .unwrap_or(Err(NoPageImages::CannotBeDrawn))
}

fn drawn(bytes: &[u8], pages: usize) -> Result<Vec<String>, NoPageImages> {
    const CANNOT: NoPageImages = NoPageImages::CannotBeDrawn;
    let pdf = Pdf::new(bytes.to_vec()).map_err(|_| CANNOT)?;
    if pdf.pages().len() != pages || !every_outline_can_be_drawn(&pdf) {
        return Err(CANNOT);
    }
    // The drawing library leaves out what it cannot load and only says so.
    let left_out = Arc::new(AtomicBool::new(false));
    let said = left_out.clone();
    let settings = InterpreterSettings {
        // No font but those in the file.
        font_resolver: Arc::new(|_| None),
        cmap_resolver: Arc::new(|_| None),
        warning_sink: Arc::new(move |_| said.store(true, Relaxed)),
        ..Default::default()
    };
    let cache = RenderCache::new();
    let mut images = Vec::with_capacity(pages);
    let mut all = 0;
    for page in pdf.pages().iter() {
        let mut image = convert(page, &cache, &settings, &SvgRenderSettings::default());
        if left_out.load(Relaxed) {
            return Err(CANNOT);
        }
        // White paper, so that the page is the same on a dark screen.
        let inside = image.find('>').ok_or(CANNOT)? + 1;
        image.insert_str(
            inside,
            "\n    <rect width=\"100%\" height=\"100%\" fill=\"#ffffff\"/>",
        );
        all += image.len();
        if image.len() > MOST_BYTES_IN_A_PAGE_IMAGE || all > MOST_BYTES_IN_ALL_PAGE_IMAGES {
            return Err(NoPageImages::TooLarge);
        }
        images.push(image);
    }
    Ok(images)
}

/// Notes whether an outline has any point.
#[derive(Default)]
struct Started(bool);

impl OutlinePen for Started {
    fn move_to(&mut self, _: f32, _: f32) {
        self.0 = true;
    }
    fn line_to(&mut self, _: f32, _: f32) {}
    fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {}
    fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {}
    fn close(&mut self) {}
}

/// Whether every glyph of every TrueType program in the file which has an
/// outline can be drawn. The drawing library shows a damaged one as nothing, and
/// a letter would vanish from the page without a word. No glyph of the font set
/// has data for an outline and draws nothing. The reader has drawn the programs
/// of the other kind already.
fn every_outline_can_be_drawn(pdf: &Pdf) -> bool {
    pdf.objects().into_iter().all(|object| {
        let Object::Dict(dict) = object else {
            return true;
        };
        dict.get::<Stream<'_>>(FONT_FILE2).is_none_or(|program| {
            program
                .decoded()
                .is_ok_and(|program| outlines_can_be_drawn(&program).is_some())
        })
    })
}

fn outlines_can_be_drawn(program: &[u8]) -> Option<()> {
    let font = FontRef::new(program).ok()?;
    let glyphs = font.maxp().ok()?.num_glyphs();
    let places = font.loca(None).ok()?;
    let outlines = font.outline_glyphs();
    for glyph in 0..glyphs {
        if places.get_raw(usize::from(glyph))? == places.get_raw(usize::from(glyph) + 1)? {
            continue;
        }
        let mut started = Started::default();
        let settings = DrawSettings::unhinted(Size::unscaled(), LocationRef::default());
        outlines
            .get(GlyphId::new(glyph.into()))?
            .draw(settings, &mut started)
            .ok()?;
        if !started.0 {
            return None;
        }
    }
    Some(())
}
