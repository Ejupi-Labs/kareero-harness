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
the Nastaliq family in place of the usual Arabic one only when the input asks for
it.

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
| The tags list the words of right-to-left lines as read. | `python3 -B check_tag_order.py FOLDER` in the test folder |

`KAREERO_PDF_OUT=FOLDER` makes `script_samples` also write every sample and a
`manifest.json` for the measurement. These tests are not part of the automated
checks of the repository yet, because the fonts are not committed.

## Tasks

1. This contract.
2. The crate: fonts, characters, lines, pages and writing, with its tests.
3. Write and measure all samples, look at the pages, record the results.

## Measured with the library as it is

Each cell gives Kareero and then, after a slash, the LibreOffice mark of the same
lines, both under the reader's rule. Every sample was measured as a CV and a
letter together, with the same readers as [the mark](pdf-pages.md#the-mark-to-beat).
veraPDF reports no failure for any file of Kareero, and every file came out with the
same bytes in two separate runs.

| Sample | Lines | poppler | pdfium | pdf.js | pypdf | Tags | Largest bytes |
| --- | --- | --- | --- | --- | --- | --- | --- |
| arabic | 18 | 0 / 0 | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 | 21848 |
| armenian | 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17021 |
| bengali | 18 | 12 / 12 | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 | 20951 |
| bulgarian | 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 13900 |
| burmese | 17 | 17 / 17 | 10 / 10 | 0 / 0 | 0 / 0 | 0 / 0 | 21429 |
| chinese-hong-kong | 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 19967 |
| chinese-simplified | 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17639 |
| chinese-taiwan | 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 20032 |
| emoji-sequence | 18 | 18 / 18 | 18 / 17 | 18 / 17 | 18 / 17 | 18 / 17 | 16442 |
| ethiopic | 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 18305 |
| georgian | 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17065 |
| greek | 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 14992 |
| gujarati | 17 | 11 / 11 | 14 / 14 | 0 / 1 | 0 / 0 | 0 / 0 | 19605 |
| gurmukhi | 17 | 17 / 17 | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 | 18803 |
| hebrew | 18 | 0 / 0 | 16 / 13 | 3 / 12 | 3 / 12 | 0 / 0 | 16137 |
| hindi | 18 | 15 / 15 | 11 / 11 | 0 / 0 | 0 / 0 | 0 / 0 | 20043 |
| japanese-variant-name | 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 18865 |
| japanese | 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 19000 |
| kannada | 18 | 18 / 18 | 18 / 16 | 1 / 1 | 1 / 1 | 1 / 1 | 24198 |
| khmer | 17 | 14 / 14 | 10 / 7 | 0 / 0 | 0 / 0 | 0 / 0 | 19963 |
| korean | 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 12812 |
| lao | 17 | 1 / 1 | 9 / 9 | 0 / 0 | 0 / 0 | 0 / 0 | 17546 |
| latin | 80 | 80 / 80 | 80 / 80 | 80 / 80 | 80 / 80 | 79 / 79 | 29061 |
| malayalam | 18 | 18 / 18 | 12 / 11 | 0 / 0 | 0 / 0 | 0 / 0 | 24007 |
| marathi | 18 | 15 / 15 | 16 / 14 | 0 / 0 | 0 / 0 | 0 / 0 | 19434 |
| oriya | 17 | 4 / 4 | 14 / 14 | 0 / 0 | 0 / 0 | 0 / 0 | 20833 |
| persian | 17 | 0 / 0 | 4 / 4 | 0 / 0 | 0 / 0 | 0 / 0 | 21212 |
| russian | 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 13982 |
| serbian | 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 14031 |
| sindhi | 17 | 0 / 0 | 2 / 2 | 0 / 0 | 0 / 0 | 0 / 0 | 21376 |
| sinhala | 17 | 2 / 2 | 12 / 12 | 0 / 0 | 0 / 0 | 0 / 0 | 23835 |
| tamil | 17 | 17 / 17 | 17 / 17 | 0 / 0 | 0 / 0 | 0 / 1 | 20288 |
| telugu | 18 | 14 / 14 | 17 / 17 | 0 / 0 | 0 / 0 | 0 / 1 | 24172 |
| thaana | 17 | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 | 24793 |
| thai | 18 | 18 / 18 | 15 / 15 | 1 / 3 | 1 / 1 | 1 / 1 | 18423 |
| tibetan | 17 | 4 / 4 | 14 / 15 | 3 / 4 | 3 / 4 | 3 / 4 | 19791 |
| urdu | 17 | 0 / 0 | 8 / 8 | 0 / 0 | 0 / 0 | 0 / 0 | 20138 |
| urdu-nastaliq | 17 | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 | 26102 |
| vietnamese | 17 | 17 / 17 | 17 / 17 | 10 / 13 | 10 / 10 | 10 / 10 | 15203 |

Right-to-left samples, each cell as *exact / direction controls removed / letters
only*, with the words drawn as they stand on the page, then in reading order, then
by LibreOffice:

| Sample | Drawn | poppler | pdfium | pdf.js | pypdf |
| --- | --- | --- | --- | --- | --- |
| arabic | as on the page | 0 / 1 / 13 | 2 / 2 / 2 | 0 / 0 / 0 | 0 / 0 / 0 |
| arabic | reading order | 0 / 1 / 13 | 1 / 1 / 1 | 0 / 0 / 0 | 0 / 0 / 0 |
| arabic | LibreOffice | 0 / 1 / 13 | 2 / 2 / 2 | 0 / 0 / 0 | 0 / 0 / 0 |
| hebrew | as on the page | 0 / 12 / 16 | 16 / 16 / 16 | 3 / 3 / 3 | 3 / 3 / 3 |
| hebrew | reading order | 0 / 12 / 16 | 16 / 16 / 16 | 4 / 4 / 16 | 15 / 15 / 16 |
| hebrew | LibreOffice | 0 / 12 / 16 | 13 / 13 / 13 | 12 / 12 / 13 | 12 / 12 / 13 |
| persian | as on the page | 0 / 2 / 13 | 4 / 4 / 4 | 0 / 0 / 0 | 0 / 0 / 0 |
| persian | reading order | 0 / 2 / 13 | 3 / 3 / 3 | 0 / 0 / 0 | 0 / 0 / 0 |
| persian | LibreOffice | 0 / 2 / 13 | 4 / 4 / 5 | 0 / 0 / 0 | 0 / 0 / 0 |
| sindhi | as on the page | 0 / 2 / 14 | 2 / 2 / 2 | 0 / 0 / 0 | 0 / 0 / 0 |
| sindhi | reading order | 0 / 2 / 14 | 3 / 3 / 3 | 0 / 0 / 0 | 0 / 0 / 0 |
| sindhi | LibreOffice | 0 / 2 / 14 | 2 / 2 / 2 | 0 / 0 / 0 | 0 / 0 / 0 |
| thaana | as on the page | 0 / 0 / 0 | 0 / 0 / 10 | 0 / 0 / 0 | 0 / 0 / 0 |
| thaana | reading order | 0 / 0 / 0 | 0 / 0 / 10 | 0 / 0 / 0 | 0 / 0 / 0 |
| thaana | LibreOffice | 0 / 0 / 0 | 0 / 0 / 10 | 0 / 0 / 0 | 0 / 0 / 0 |
| urdu | as on the page | 0 / 3 / 15 | 8 / 8 / 10 | 0 / 0 / 0 | 0 / 0 / 0 |
| urdu | reading order | 0 / 3 / 15 | 9 / 9 / 9 | 0 / 0 / 0 | 0 / 0 / 0 |
| urdu | LibreOffice | 0 / 3 / 15 | 8 / 8 / 10 | 0 / 0 / 0 | 0 / 0 / 0 |
| urdu-nastaliq | as on the page | 0 / 0 / 9 | 0 / 0 / 0 | 0 / 0 / 0 | 0 / 0 / 0 |
| urdu-nastaliq | reading order | 0 / 0 / 9 | 0 / 0 / 0 | 0 / 0 / 0 | 0 / 0 / 0 |
| urdu-nastaliq | LibreOffice | 0 / 0 / 9 | 0 / 0 / 0 | 0 / 0 / 0 | 0 / 0 / 0 |

### What the run shows

- All four readers give back every line of Armenian, Bulgarian, Greek, Russian,
  Serbian, Latin, the emoji sample, Ethiopic, Georgian, Japanese, the three Chinese
  forms and Korean.
- Elsewhere the library as it is reads about as LibreOffice does. Where a letter
  takes several glyphs, every glyph carries the text of the whole letter, so pdf.js
  and pypdf repeat it. **The writer does not yet meet pass conditions 2 and 3** for
  Vietnamese, Arabic, Persian, Urdu, Sindhi, Thaana, Hebrew, the scripts of India
  and Sri Lanka, Thai, Lao, Khmer, Burmese and Tibetan. The next way, Kareero's own
  characters for each glyph, has to be tried for them.
- It reads **worse than LibreOffice** for Hebrew in pdf.js and pypdf (3 lines
  against 12), Vietnamese in pdf.js (10 against 13), Thai in pdf.js (1 against 3),
  Gujarati in pdf.js (0 against 1) and Tibetan (one line less in three readers).
  It reads better for Hebrew, Khmer, Malayalam, Marathi and Kannada in PDFium.
- **Drawing order.** Hebrew drawn as it stands on the page comes out of pdf.js and
  pypdf with its words in reverse order. Drawn in reading order, pypdf gives 15
  lines instead of 3, and pdf.js gives the letters of 16 lines but loses spaces.
  For the Arabic scripts neither order helps as long as the characters are wrong.
  The order on the page stays the default until the characters are right.
- **Tags.** For every right-to-left line the pieces stand in reading order, in both
  drawing orders (`tests/check_tag_order.py`). The Tags column is what
  `pdfinfo -struct-text` prints, which shows repeated and unordered characters in
  the same scripts as the readers do.
- Every file is below 30 KB.

### The pages

Page images of all samples were looked at. Shapes, joins, marks and direction look
right. **No reader of the languages has judged them.** Nastaliq at a line height of
1.3 ran its lines into each other; it is written at 2.0.

### How the measurement ran

`tests/measure_extraction.py` stops with an error on these files: a heading carries
its text as its title in the tags, as PDF/UA asks, and `pdfinfo -struct-text`
prints a title with other than ASCII letters as bytes which are not UTF-8. The
numbers above come from a copy of the script which replaces such bytes. They stand
in the line which names a block and are not compared. The script itself has to be
corrected the same way.

Run `tests/check_tag_order.py FOLDER` on the folder written with `KAREERO_PDF_OUT`,
and on its folder `reading-order`.
