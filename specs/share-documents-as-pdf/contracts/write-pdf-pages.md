# Write PDF pages

A crate of its own, `src-tauri/crates/pdf-document`, turns ordered lines into the
bytes of a PDF. It is not part of the Rust workspace, has its own lock file, and
**the application does not use it**. It builds on [PDF pages](pdf-pages.md), which
holds the samples, the measurement and the pass conditions.

The PDF library writes the file as it is published. The crate adds what the
library does not do: it says which character each glyph stands for, so that
[readers give the text back](#measured). The reader of the finished file and the
page view are not part of it.

## Input and answer

The input is a title, a language tag, a regional form of Chinese characters or
none, the style of writing for Urdu, and ordered lines. Each line has a style
(`title`, `heading` or `body`), a direction and its text.

The answer is one of:

| Answer | When |
| --- | --- |
| The bytes and the number of pages | every character can be written |
| The characters no font can show, each with its line | a character is in no font of the set, or a control or other sign which cannot be written |
| The exact forms no font has, each with its line | a variation selector asks for a form the font of its character does not hold |
| A regional form is needed, with the lines | there are Chinese characters and no regional form |
| Too large, with the limit | more than 2,000 lines, 100,000 characters, 10,000 characters in a line, 64 characters in one cluster such as a letter with its marks, 65,535 glyphs in one font, 100 pages or 1 MiB |

A language tag which is not well formed, an empty title, no text at all and a
failure inside a library are errors. A failure inside a library is caught, so that
a person's text never stops the program. Nothing is removed or replaced silently.
The two selectors for text or colour form are accepted after an emoji. Joiners and
marks of writing direction need no glyph.

The regional form follows from a language tag as follows: `ja` Japanese, `ko`
Korean, `Hans` Simplified, `Hant` with HK or MO Hong Kong and otherwise Taiwan;
without a script, `yue` and `zh` with HK or MO Hong Kong, `zh-TW` Taiwan, any other
`zh` Simplified. Any other language gives none.

## Fonts

`fonts/sources.json` names every file of the fixed set with its address, size and
SHA-256. The files are not committed yet. The set is loaded from a folder which the
caller names, and a missing or changed file is an error. No font is taken from the
computer. Only the glyphs used are embedded.

The order is Noto Sans, the family of the document's script, the other families,
symbols, mathematics, emoji and the East Asian family. A Japanese, Korean or
Chinese document starts with the East Asian family of its regional form. Urdu uses
the Nastaliq family in place of the usual Arabic one only when the input asks for
it.

Titles and headings use the bold file. Where a family has none, the regular glyphs
are filled and also drawn with a thin outline of the same colour.

## Which character a glyph stands for

A reader takes the text of a PDF from a map with one entry for each glyph. The
library gives every glyph of a letter the text of the whole letter, so such a
reader repeats it, and a font may draw two letters with one glyph.

- A letter, with its marks and joiners, which is one glyph for one character stays
  as it is.
- Any other letter gets new glyphs in a private copy of its font, one for each
  character. The first draws the whole letter from the glyphs of the font, the
  others are empty. The width is shared equally among the characters. Joiners and
  nonspacing marks get none: Firefox does not move after such a mark, and reads a
  gap as a space.
- Every glyph of the copy stands for one text only. A glyph wanted for a second
  text is copied.
- The copy lives only inside the file. It keeps the tables `head hhea hmtx maxp
  loca glyf name post OS/2 cvt fpgm prep`, without glyph names.
- A font with outlines of another kind, which the East Asian file has, or one which
  varies, which the emoji file is, stays as the library writes it. Their samples
  come back whole that way.

The same rule holds for every script. The shapes on the page and their places do
not change.

## Lines with right-to-left text

- Glyphs stand as on the page, from left to right.
- The whole line is drawn with the font of its first right-to-left letter: glyphs
  of other fonts, such as digits and punctuation from Noto Sans, are taken into its
  copy. Firefox reads each stretch of one font and each marked sequence by itself,
  and would put them in the wrong order.
- The line is one marked sequence, without the `ReversedChars` mark, which would
  cut it at every word.
- The tags carry the reading order: the paragraph holds one `Span` for each such
  line, whose replacement text is the line as it is read. The page holds no
  replacement text, which poppler and PDFium read badly for these scripts.

## Pages

- A4, margins of 25.4 mm, colour 222222, no header, footer or page number.
- Title 20 pt, heading 13 pt, body 10.5 pt, line height 1.3 (2.0 in Nastaliq,
  whose lines otherwise run into each other), 6 pt after a
  paragraph. Each line of the input is aligned to the start side of its direction.
  No justification and no hyphenation. A word wider than the page is broken.
- A title or heading stays with what follows. At least two lines of a paragraph
  stay together on each side of a page edge.
- Tags: title H1, heading H2, body P. One outline
  entry for each title and heading, or one with the document title when there is
  none. PDF/UA-1 as the library checks it.
- The title and language are written. No date, author or program name. The same
  input gives the same bytes from the same build.

## Acceptance and verification

Run with the fonts in a folder, inside the folder of the crate:

```sh
KAREERO_PDF_FONTS=FONTS cargo test --locked
```

| Result | Test |
| --- | --- |
| Every sample gives pages, the Latin CV three of them, and the same bytes twice. | `script_samples` |
| A missing character, a missing exact form, a needed regional form and too large an input are answers with their line. | `answers` |
| The regional forms follow the language tags. | unit tests |
| Page breaks keep headings and two lines of a paragraph together. | unit tests |
| A missing or changed font file is refused. | `answers` |
| Thai and Hindi letters come back once and in order from the map of the glyphs; Arabic words come back from the glyphs and Arabic lines from the tags. These fail when a letter carries its whole text on each glyph. | `character_maps` |
| A right-to-left line with glyphs of several kinds of font is written. | `answers` |
| All samples are measured with `tests/measure_extraction.py`. | [Measured](#measured) |

`KAREERO_PDF_OUT=FOLDER` makes `script_samples` also write every sample and a
`manifest.json` for the measurement. These tests are not part of the automated
checks of the repository yet, because the fonts are not committed.

## Tasks

1. This contract.
2. The crate: fonts, characters, lines, pages and writing, with its tests.
3. Write and measure all samples, look at the pages, record the results.
4. Which character each glyph stands for, chosen by measuring the ways on all
   samples, and the results of the chosen one.

