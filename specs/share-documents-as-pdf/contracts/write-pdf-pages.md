# Write PDF pages

A crate of its own, `src-tauri/crates/pdf-document`, turns ordered lines into the
bytes of a PDF. It is not part of the Rust workspace, has its own lock file, and
**the application does not use it**. It builds on [PDF pages](pdf-pages.md), which
holds the samples, the measurement and the pass conditions.

This part writes with the PDF library as it is, the first of the three ways of
saying which character a glyph stands for. The other two ways, the reader of the
finished file and the page view are not part of it.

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
| Too large, with the limit | more than 2,000 lines, 100,000 characters, 10,000 characters in a line, 64 characters in one cluster such as a letter with its marks, 100 pages or 1 MiB |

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
the Nastaliq family first only when the input asks for it.

Titles and headings use the bold file. Where a family has none, the regular glyphs
are filled and also drawn with a thin outline of the same colour.

## Pages

- A4, margins of 25.4 mm, colour 222222, no header, footer or page number.
- Title 20 pt, heading 13 pt, body 10.5 pt, line height 1.3 (2.0 in Nastaliq,
  whose lines otherwise run into each other), 6 pt after a
  paragraph. Each line of the input is aligned to the start side of its direction.
  No justification and no hyphenation. A word wider than the page is broken.
- A title or heading stays with what follows. At least two lines of a paragraph
  stay together on each side of a page edge.
- Tags: title H1, heading H2, body P. Each word of a line with right-to-left text
  is its own piece, and the paragraph lists its pieces in reading order. One outline
  entry for each title and heading, or one with the document title when there is
  none. PDF/UA-1 as the library checks it.
- The title and language are written. No date, author or program name. The same
  input gives the same bytes from the same build.

Words of a line with right-to-left text are drawn as they stand on the page. They
can also be drawn in reading order, only so that both can be measured.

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
| All samples are measured with `tests/measure_extraction.py`. | [Measured](#measured-with-the-library-as-it-is) |

`KAREERO_PDF_OUT=FOLDER` makes `script_samples` also write every sample and a
`manifest.json` for the measurement. These tests are not part of the automated
checks of the repository yet, because the fonts are not committed.

## Tasks

1. This contract.
2. The crate: fonts, characters, lines, pages and writing, with its tests.
3. Write and measure all samples, look at the pages, record the results.

## Measured with the library as it is

Not measured yet.
