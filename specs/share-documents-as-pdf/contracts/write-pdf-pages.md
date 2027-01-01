# Write PDF pages

A crate of its own, `src-tauri/crates/pdf-document`, turns ordered lines into the
bytes of a PDF. It is not part of the Rust workspace, has its own lock file, and
**the application does not use it**. It builds on [PDF pages](pdf-pages.md), which
holds the samples, the measurement and the pass conditions.

The PDF library writes the file as it is published. The crate adds what the
library does not do: it says which character each glyph stands for, so that
[readers give the text back](#measured). It also [reads a finished file
back](read-a-prepared-pdf.md) and [draws its pages as
images](read-a-prepared-pdf.md#pages-as-images).

## Input and answer

The input is a title, a language tag, a regional form of Chinese characters or
none, whether the document is a letter, and ordered lines. Each line has a style
(`title`, `heading` or `body`), a direction and its text.

The answer is one of:

| Answer | When |
| --- | --- |
| The bytes and the number of pages | every character can be written |
| The characters no font can show, each with its line | a character is in no font of the set, or a control or other sign which cannot be written: line and paragraph separators, the byte order mark, the sign for a removed object, the deprecated format characters U+206A to U+206F, and the Korean tone marks U+302E and U+302F on a letter which starts with an ASCII letter or digit |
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

`fonts/` holds the 111 files of the fixed set, and `fonts/sources.json` names each
with its address, size and SHA-256. They are compiled into the crate, so a missing
file stops the build and no file can be changed on a person's computer; a test
compares every file with its digest. `fonts/OFL.txt` holds the licence once, with
the copyright line each family's font carries. No font is taken from the computer.
Only the glyphs used are embedded. A file of the set is replaced only for a stated
reason, because each one stays in the history of the repository.

The files are 31.6 MB, and a program which uses the writer grows by that much,
besides about 8 MB for the code which writes and reads back, and about 4 MB more
with the page images. Only the parts of
the files which are used are loaded: in a release build on Linux ARM64, getting
the set ready took the memory of a process from 2 MB to 14 MB, and writing and
reading back Latin, Japanese and Arabic documents took it to 23 MB.

The order is Noto Sans, the family of the document's script, the other families,
symbols, mathematics, emoji and the East Asian family. A Japanese, Korean or
Chinese document starts with the East Asian family of its regional form. Some
text takes the order of other documents there, because the East Asian file stays
as the library writes it:

- words in Latin, Greek or Cyrillic letters which stand side by side, as the parts
  of a name do, when one of them holds a mark, a Latin letter beyond ASCII, or a
  Greek or Cyrillic letter the East Asian file has no glyph for, such as ά, Ќ or Ѓ:
  the East Asian file builds some such letters from two glyphs which readers then
  give back doubled, and lacks others;
- signs which the East Asian file draws with the glyph of another character, so
  that readers give one of the two for both. Invisible signs, such as a soft
  hyphen, a zero width space or a mark of writing direction (the file also shows a
  soft hyphen), the no-break space and the non-breaking hyphen are always taken,
  since they look the same elsewhere. A sign of the table below is taken only when
  the document also holds its partner. It then has the shape of the other font,
  such as Noto Sans; in a document without the partner it keeps its East Asian
  shape, so that the double dash of Japanese stays one unbroken line.

| Sign | Partner |
| --- | --- |
| U+02BB | U+2018 |
| U+2003 | U+3000 |
| U+2012 | U+2013 |
| U+2015 | U+2014 or U+2E3A, the two-em dash, whose glyph draws two of them |
| U+2022, the bullet, in Chinese | U+00B7, U+2027 or U+30FB |
| U+2027 | U+30FB; in Chinese also U+00B7 or U+2022 |
| U+2035 | U+FF40 |
| U+2215 | U+FF0F |
| U+22EF | U+2026 |
| U+2329, U+232A | U+3008, U+3009 |
| U+2780 to U+2789 | U+2460 to U+2469 |
| U+278A to U+2793 | U+2776 to U+277F |
| U+2B95 | U+27A1 |
| U+1F10B, U+1F10C | U+24EA, U+24FF |

Urdu uses the Naskh family until a reader of Urdu has compared both styles. The
files of the Nastaliq style are not in the set, and the crate has no input for it.

Titles and headings use the bold file. Where a family has none, the regular glyphs
are filled and also drawn with a thin outline of the same colour. The one sign
U+FDFD (﷽) is taken from the regular file also there, without an outline: programs
which draw with poppler leave the one of the bold Arabic file blank.

## Which character a glyph stands for

A reader takes the text of a PDF from a map with one entry for each glyph. The
library gives every glyph of a letter the text of the whole letter, so such a
reader repeats it, and a font may draw two letters with one glyph.

- A letter, with its marks and joiners, which is one glyph for one character stays
  as it is.
- Any other letter gets new glyphs in a private copy of its font, one for each
  character. The first draws the whole letter from the glyphs of the font, the
  others are empty. The width is shared equally among the characters. Joiners and
  nonspacing marks get the least a font counts, one unit: Firefox reads a wider gap
  after such a mark as a space, and Chrome's engine, asked for the text of an area,
  gives no character whose glyph has no width. Every new glyph is at least as wide.
- Every glyph of the copy stands for one text only. A glyph wanted for a second
  text is copied. So a space takes the font of its word before any glyph gets its
  text; in its own font it keeps the glyph it was shaped with, which for Korean is
  not the plain space glyph.
- An invisible sign is drawn with the glyph of a space and takes next to no width,
  so it gets a glyph of its own of that width. Led back over the width of a space,
  poppler and Firefox lose a space which follows. An invisible sign then takes no
  space with it, before or after it, in Latin, Cyrillic, Devanagari, Thai,
  Korean, Japanese and Chinese text. In a right-to-left line an embedding or
  isolate mark can still make any reader return the words out of order. A mark of right-to-left writing inside a left-to-right line
  changes the order on the page, so such a line can come back wrong, as with right-to-left
  letters.
- A right-to-left line draws no glyph for a soft hyphen. No line breaks there, so
  it shows nothing. Drawn, it stands at the right end of a line which starts with
  it, where poppler and Chrome's engine take it for a word divided at the line's
  end and join the next line, and pypdf returns the words around it out of order.
  The tags hold it, in the text of the line; a reader of the glyphs does not get
  it.
- The copy lives only inside the file. It keeps the tables `head hhea hmtx maxp
  loca glyf name post OS/2 cvt fpgm prep`, without glyph names.
- A font with outlines of another kind, which the East Asian file has, or one which
  varies, which the emoji file is, stays as the library writes it. Their samples
  come back whole that way. Such a font can draw an emoji selector or a joiner as
  a further, empty glyph of a space, which would carry the whole letter as its
  text and give it to every space. That glyph is left out. When a letter read from
  left to right is then as many glyphs as characters, and each is the font's own
  glyph for its character, as half-width kana with a voiced mark are, each glyph
  carries its own character.
- The East Asian file draws some pairs of characters with one glyph, and they stay
  so. A reader of the map from glyphs to text, Firefox and pypdf among them, then
  gives the first one used in the document for both. poppler, Chrome's engine and
  the tags are right. These pairs are:
  - the wave dash U+301C and the full-width tilde U+FF5E, which no other font of
    the set holds;
  - two dashes side by side, U+2014 U+2014, and the two-em dash U+2E3A;
  - the middle dot U+00B7 and the katakana middle dot U+30FB in Chinese: Noto Sans
    holds U+00B7, but as a narrow dot, unlike the wide one of Chinese text;
  - many Chinese characters and their radical or compatibility forms, such as
    U+2ED1 and 長, which text copied from another PDF can hold;
  - a few pairs of ordinary Chinese characters, such as U+665A and U+6669 in
    Korean documents or U+670C and U+80A6 in Japanese ones.

The same rule holds for every script. The new glyphs do not change the shapes on
the page. A font
counts widths in whole units; what rounding adds up over a line is taken back, so
that no letter stands further than two units from where it was shaped.

## Lines with right-to-left text

- Glyphs stand as on the page, from left to right.
- The whole line is drawn with the font of its first right-to-left letter: glyphs
  of other fonts, such as digits and punctuation from Noto Sans, are taken into its
  copy. Firefox reads each stretch of one font and each marked sequence by itself,
  and would put them in the wrong order. Letters taken from a bold file into a
  family without one keep their own weight and get no outline.
- The line is one marked sequence, without the `ReversedChars` mark, which would
  cut it at every word.
- The tags carry the reading order: the paragraph holds one `Span` for each such
  line, whose replacement text is the line as it is read. The page holds no
  replacement text, which poppler and PDFium read badly for these scripts.

## Pages

- A4, margins of 25.4 mm, colour 222222, no header, footer or page number.
- Title 20 pt, heading 13 pt, body 10.5 pt, line height 1.3. Lines of tall
  scripts have a height of their own, so that they do not run into each other: 1.6
  for a paragraph with Burmese letters, 1.7 for one with Tibetan letters, 1.5 with
  Khmer and 1.45 with Lao letters. The spaces below come in addition to
  these heights. Each line of
  the input is a paragraph, aligned to the start side of its direction.
  No justification and no hyphenation. A line does not break at a soft hyphen,
  where no hyphen would be drawn. A word wider than the page is broken.
- Space between two paragraphs, by the first rule which fits:

  | Between | Space |
  | --- | --- |
  | a heading and the heading which follows it | 3 pt |
  | anything else and a heading | 12 pt before the heading |
  | the title and what follows | 4 pt |
  | a heading and what follows | 3 pt |
  | any two other paragraphs of a letter | 8 pt |
  | a paragraph of more than one line and what follows | 6 pt |
  | any other two paragraphs | 3 pt |

  No page starts with such a space. A line of the input without text keeps the
  height of a line, except at the top of a page after the first, where it is left
  out. So every such page starts with text at the margin.
- No heading or title stands at the end of a page: it moves to the next page with
  the headings and blank lines around it and the first lines of the paragraph
  after them. A paragraph of up to three lines is not split, and a longer one
  leaves at least two lines on each side of a page edge. Only headings and blank
  lines which together are higher than a page can be split.
- Tags: title H1, heading H2, or H1 when no title stands before it, body P. One outline
  entry for each title and heading, or one with the document title when there is
  none. PDF/UA-1 as the library checks it. A line without text is an empty element
  of its own, so that the file holds every line: P for a body line, Div for a
  title, Sect for a heading.
- The file ends with the line `%pdf-document writer 1`, which
  [the reader](read-a-prepared-pdf.md) asks for.
- The title and language are written. No date, author or program name. The same
  input gives the same bytes from the same build.

## Acceptance and verification

Inside the folder of the crate:

```sh
cargo test --locked
```

The repository's checks run format, lint and tests on Linux, the tests on
Windows, and the tests of the measuring script.

| Result | Test |
| --- | --- |
| Every sample gives pages, the Latin CV three of them, and the same bytes twice. | `script_samples` |
| A missing character, a missing exact form, a needed regional form and too large an input are answers with their line. | `answers` |
| The regional forms follow the language tags. | unit tests |
| The spaces between paragraphs are those of the table, and no page starts with one. | unit tests |
| No page after the first starts with a line without text. | unit tests |
| A letter is written with its wider spaces: lines which fill one page of a CV take two of a letter. | `answers` |
| Page breaks keep headings and two lines of a paragraph together, also with a blank line after a heading and where only the spaces make the difference. | unit tests |
| Lines with Tibetan, Burmese, Khmer or Lao letters have their own height, and written pages use it. | `answers`, unit tests |
| Half-width kana with a voiced mark carry one character on each glyph. | `character_maps` |
| Accented Greek, Ќ and Ѓ in East Asian documents come back once, and signs the East Asian file draws alike keep their own text. | `character_maps`, unit tests |
| A sign moves to another font only when its partner is in the document, also in a written file. | `character_maps`, unit tests |
| A right-to-left line draws no soft hyphen and its tags hold it. | `character_maps` |
| Every font file is the one `fonts/sources.json` names, and no other font file stands in the folder. | `answers` |
| Thai and Hindi letters come back once and in order from the map of the glyphs; Arabic words come back from the glyphs and Arabic lines from the tags. These fail when a letter carries its whole text on each glyph. | `character_maps` |
| A right-to-left line with glyphs of several kinds of font is written. | `answers` |
| In samples of seven scripts the new glyphs put ink where the glyphs of the fonts put it, a right-to-left line has one font, and marks are one unit wide. | unit tests |
| Spaces stay spaces before and after invisible characters in Latin, Korean, Japanese and Chinese documents, and no reader is led back over a glyph; a Korean space keeps its glyph beside a joiner. | `character_maps` |
| The page holds no replacement text, and the tags hold each line of a broken right-to-left paragraph in order. | `character_maps` |
| An emoji with a selector or joiner, a joiner, a no-break space and a non-breaking hyphen leave the spaces and hyphens of the document their own text, in Latin, Korean, Japanese and Chinese documents. | `character_maps` |
| A line does not break at a soft hyphen. | unit tests |
| Latin letters with accents in a Japanese document come back once; a name there stays in one typeface. | `character_maps`, unit tests |
| Widths rounded to whole units do not add up over a line. | unit tests |
| A heading with no title before it is tagged H1. | `character_maps` |
| The sign U+FDFD in a title or heading is drawn with the regular file and comes back. | `character_maps` |
| All samples are measured with `tests/measure_extraction.py`. | [Measured](#measured) |

`KAREERO_PDF_OUT=FOLDER` makes `script_samples` also write every sample and a
`manifest.json` for the measurement.

## Tasks

1. This contract.
2. The crate: fonts, characters, lines, pages and writing, with its tests.
3. Write and measure all samples, look at the pages, record the results.
4. Which character each glyph stands for, chosen by measuring the ways on all
   samples, and the results of the chosen one.

## Measured

The table holds the files before the line height of Khmer and Lao, the empty
elements for lines without text and the last line of the file; `urdu-nastaliq` is
a style the crate no longer has.

Measured with `tests/measure_extraction.py`, each sample as a CV and a letter
together. Readers: poppler 26.08.0; pypdfium2 5.16.1 with PDFium 161.0.8216.0;
pdf.js 7.0.182 of Firefox 162.0.2; pypdf 7.4.2; veraPDF 1.30.4.

Each cell gives Kareero and then, after a slash, the LibreOffice mark of the same
lines from [the mark](pdf-pages.md#the-mark-to-beat). Reader columns count lines
under the reader's rule, poppler and PDFium without the direction controls a reader
adds by itself. Extra lines, text which belongs to no expected line, are Kareero's
as *poppler / pdfium / pdf.js / pypdf*; the tags have none. **Way** is the first of
the three ways which passes for the sample, or 3, the best of them, where none
does: 1 the library as it is, 2 Kareero's own characters for each glyph with
replacement text where they differ, 3 new glyphs in a private copy of the font.
veraPDF reports no failure for any file, and two separate runs gave every file the
same bytes.

| Script or sample | Way | Lines | poppler | pdfium | pdf.js | pypdf | Tags | Extra lines | Largest bytes |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| arabic | 3 | 18 | 13 / 1 | 16 / 2 | 18 / 0 | 15 / 0 | 18 / 0 | 6 / 2 / 0 / 3 | 19930 / 22344 |
| armenian | 1 | 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 0 / 0 / 0 / 0 | 16843 / 18663 |
| bengali | 3 | 18 | 18 / 12 | 18 / 12 | 18 / 0 | 18 / 0 | 18 / 18 | 0 / 0 / 0 / 0 | 20885 / 22127 |
| bulgarian | 1 | 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 0 / 0 / 0 / 0 | 13920 / 16309 |
| burmese | 3 | 17 | 17 / 17 | 17 / 10 | 17 / 0 | 17 / 0 | 17 / 17 | 0 / 0 / 0 / 0 | 21607 / 22417 |
| chinese-hong-kong | 1 | 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 0 / 0 / 0 / 0 | 19967 / 33703 |
| chinese-simplified | 1 | 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 0 / 0 / 0 / 0 | 17639 / 30968 |
| chinese-taiwan | 1 | 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 0 / 0 / 0 / 0 | 20032 / 34930 |
| emoji-sequence | 1 | 18 | 18 / 18 | 18 / 17 | 18 / 17 | 18 / 17 | 18 / 17 | 0 / 0 / 0 / 0 | 16407 / 18495 |
| ethiopic | 1 | 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 0 / 0 / 0 / 0 | 18246 / 19894 |
| georgian | 1 | 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 0 / 0 / 0 / 0 | 16975 / 15596 |
| greek | 1 | 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 0 / 0 / 0 / 0 | 14989 / 17148 |
| gujarati | 3 | 17 | 17 / 11 | 17 / 14 | 17 / 1 | 17 / 0 | 17 / 17 | 0 / 0 / 0 / 0 | 19493 / 20898 |
| gurmukhi | 3 | 17 | 17 / 17 | 17 / 12 | 17 / 0 | 17 / 0 | 17 / 17 | 0 / 0 / 0 / 0 | 18753 / 20307 |
| hebrew | 3 | 18 | 12 / 12 | 16 / 13 | 18 / 12 | 14 / 12 | 18 / 0 | 7 / 2 / 0 / 4 | 15704 / 17114 |
| hindi | 3 | 18 | 18 / 15 | 18 / 11 | 18 / 0 | 18 / 0 | 18 / 18 | 0 / 0 / 0 / 0 | 19748 / 21245 |
| japanese-variant-name | 1 | 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 0 / 0 / 0 / 0 | 18455 / 33201 |
| japanese | 1 | 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 0 / 0 / 0 / 0 | 19302 / 34805 |
| kannada | 3 | 18 | 18 / 18 | 18 / 16 | 18 / 1 | 18 / 1 | 18 / 18 | 0 / 0 / 0 / 0 | 24396 / 25129 |
| khmer | 3 | 17 | 17 / 14 | 17 / 7 | 17 / 0 | 17 / 0 | 17 / 17 | 0 / 0 / 0 / 0 | 19453 / 21322 |
| korean | 1 | 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 0 / 0 / 0 / 0 | 12775 / 26634 |
| lao | 3 | 17 | 17 / 1 | 17 / 9 | 17 / 0 | 17 / 0 | 17 / 17 | 0 / 0 / 0 / 0 | 17128 / 19226 |
| latin | 1 | 80 | 80 / 80 | 80 / 80 | 80 / 80 | 80 / 80 | 80 / 80 | 0 / 0 / 0 / 0 | 28884 / 30037 |
| malayalam | 3 | 18 | 18 / 18 | 18 / 11 | 18 / 0 | 18 / 0 | 18 / 18 | 0 / 0 / 0 / 0 | 24535 / 24921 |
| marathi | 3 | 18 | 18 / 15 | 18 / 14 | 18 / 0 | 18 / 0 | 18 / 18 | 0 / 0 / 0 / 0 | 19048 / 20757 |
| oriya | 3 | 17 | 17 / 4 | 17 / 14 | 17 / 0 | 17 / 0 | 17 / 17 | 0 / 0 / 0 / 0 | 20789 / 22307 |
| persian | 3 | 17 | 12 / 2 | 15 / 4 | 15 / 0 | 14 / 0 | 17 / 0 | 6 / 2 / 3 / 3 | 18883 / 21504 |
| russian | 1 | 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 0 / 0 / 0 / 0 | 14181 / 16547 |
| serbian | 1 | 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 17 / 17 | 0 / 0 / 0 / 0 | 14033 / 16366 |
| sindhi | 3 | 17 | 12 / 2 | 15 / 2 | 16 / 0 | 14 / 0 | 17 / 0 | 7 / 2 / 1 / 3 | 18733 / 21849 |
| sinhala | 3 | 17 | 17 / 2 | 17 / 12 | 17 / 0 | 17 / 0 | 17 / 17 | 0 / 0 / 0 / 0 | 23685 / 24846 |
| tamil | 3 | 17 | 17 / 17 | 17 / 17 | 17 / 0 | 17 / 0 | 17 / 17 | 0 / 0 / 0 / 0 | 20616 / 21625 |
| telugu | 3 | 18 | 18 / 14 | 18 / 17 | 18 / 0 | 18 / 0 | 18 / 18 | 0 / 0 / 0 / 0 | 24255 / 24951 |
| thaana | 3 | 17 | 12 / 0 | 6 / 0 | 1 / 0 | 14 / 0 | 17 / 0 | 6 / 12 / 17 / 3 | 23994 / 25723 |
| thai | 3 | 18 | 18 / 18 | 18 / 15 | 18 / 3 | 18 / 1 | 18 / 18 | 0 / 0 / 0 / 0 | 17964 / 19999 |
| tibetan | 3 | 17 | 17 / 4 | 17 / 15 | 17 / 4 | 17 / 4 | 17 / 17 | 0 / 0 / 0 / 0 | 19374 / 17753 |
| urdu | 3 | 17 | 13 / 3 | 15 / 8 | 17 / 0 | 15 / 0 | 17 / 0 | 4 / 2 / 0 / 2 | 17825 / 20599 |
| urdu-nastaliq | 3 | 17 | 13 / 0 | 15 / 0 | 17 / 0 | 15 / 0 | 17 / 0 | 4 / 2 / 0 / 2 | 23175 / 25649 |
| vietnamese | 3 | 17 | 17 / 17 | 17 / 17 | 17 / 13 | 17 / 10 | 17 / 17 | 0 / 0 / 0 / 0 | 14860 / 17568 |

No sample reads worse in any reader than the LibreOffice file of the same lines.

### Chrome's engine, asked by area

The counts above ask Chrome's engine for text by character number. A program can
also ask for the text of an area (`get_text_bounded` of pypdfium2, without
arguments the whole page), which `tests/measure_extraction.py` does not do. Asked
this way for each page, **no character of any sample is lost**. Whole lines, as
Kareero / LibreOffice, each compared after composing accents and without direction
controls; a broken paragraph counts as missed here:

| Sample (lines) | Whole | Sample (lines) | Whole | Sample (lines) | Whole |
| --- | --- | --- | --- | --- | --- |
| arabic (18) | 15 / 2 | armenian (17) | 16 / 16 | bengali (18) | 17 / 12 |
| bulgarian (17) | 16 / 16 | burmese (17) | 16 / 10 | chinese-hong-kong (17) | 16 / 16 |
| chinese-simplified (17) | 16 / 16 | chinese-taiwan (17) | 16 / 16 | emoji-sequence (18) | 17 / 16 |
| ethiopic (17) | 16 / 16 | georgian (17) | 16 / 16 | greek (17) | 16 / 16 |
| gujarati (17) | 16 / 14 | gurmukhi (17) | 16 / 12 | hebrew (18) | 15 / 13 |
| hindi (18) | 17 / 11 | japanese-variant-name (17) | 16 / 16 | japanese (17) | 16 / 16 |
| kannada (18) | 17 / 16 | khmer (17) | 16 / 8 | korean (17) | 16 / 16 |
| lao (17) | 16 / 10 | latin (80) | 79 / 79 | malayalam (18) | 17 / 11 |
| marathi (18) | 17 / 14 | oriya (17) | 16 / 14 | persian (17) | 14 / 4 |
| russian (17) | 16 / 16 | serbian (17) | 16 / 16 | sindhi (17) | 14 / 2 |
| sinhala (17) | 16 / 12 | tamil (17) | 16 / 16 | telugu (18) | 17 / 16 |
| thaana (17) | 6 / 0 | thai (18) | 17 / 15 | tibetan (17) | 16 / 14 |
| urdu (17) | 14 / 8 | urdu-nastaliq (17) | 14 / 0 | vietnamese (17) | 16 / 16 |

Characters lost by LibreOffice this way: Persian 13 of 470, Kannada 2, and one each
in Hindi, Malayalam and Telugu.

Right-to-left samples, each cell as *exact / direction controls removed / letters
only*:

| Sample | Lines | poppler | pdfium | pdf.js | pypdf |
| --- | --- | --- | --- | --- | --- |
| arabic | 18 | 0 / 13 / 16 | 13 / 16 / 16 | 18 / 18 / 18 | 15 / 15 / 15 |
| hebrew | 18 | 0 / 12 / 16 | 16 / 16 / 16 | 18 / 18 / 18 | 14 / 14 / 14 |
| persian | 17 | 0 / 12 / 15 | 15 / 15 / 15 | 12 / 15 / 17 | 14 / 14 / 14 |
| sindhi | 17 | 0 / 12 / 15 | 15 / 15 / 15 | 16 / 16 / 17 | 14 / 14 / 14 |
| thaana | 17 | 0 / 12 / 15 | 6 / 6 / 6 | 1 / 1 / 7 | 14 / 14 / 14 |
| urdu | 17 | 0 / 13 / 15 | 15 / 15 / 15 | 17 / 17 / 17 | 15 / 15 / 15 |
| urdu-nastaliq | 17 | 0 / 13 / 15 | 15 / 15 / 15 | 17 / 17 / 17 | 15 / 15 / 15 |

### Pass conditions

| Condition | Holds for | Does not hold for |
| --- | --- | --- |
| 1. A person has looked at every page | the Latin script | every other script: nobody has judged these pages as a reader of the language. A release which offers PDF has to say so, and a wrong shape is an ordinary fault to report |
| 2. poppler and PDFium give every line exactly, and no other | every left-to-right sample | Arabic, Persian, Sindhi, Urdu in both styles, Thaana, Hebrew |
| 3. Firefox gives every line and no other; pypdf too for left-to-right | every left-to-right sample, Arabic, Hebrew, Urdu in both styles | Persian, Sindhi, Thaana |
| 4. The tags give every line in reading order; veraPDF has no failure | every sample; right-to-left lines through their replacement text | |
| 5. A Latin CV under 100 KB, every sample under 1 MiB | every sample | |
| 6. The same bytes twice | every sample | |

**These results hold for the lines of the samples only.** The right-to-left samples
hold no e-mail address, telephone number or link, and the Arabic one no Latin word,
which almost every CV has. With them more fails than the table says. Measured on
four Arabic lines (a label with a telephone number, an e-mail address, a link and
"Microsoft Excel" inside), each in a CV and a letter: poppler 0 of 8, PDFium 0,
Firefox 2, pypdf 0, tags 8. Two Hebrew lines of the same kind: every reader 0 of 4,
tags 4. Firefox returns a telephone number back to front, and PDFium turns two Latin
words round. A left-to-right line with Arabic or Hebrew words can fail too: of two
Italian lines, each twice, poppler gave 2 of 4, PDFium 4, Firefox 2 and pypdf none,
the tags 4. So condition 3 does not hold for Arabic, Hebrew or Urdu documents with
such lines, nor for Latin documents which quote these scripts. The samples need such
lines before anybody relies on the table for these scripts.

**Arabic, Persian, Urdu and Hebrew do not pass any of the three ways.** Under
[pass condition](pdf-pages.md#when-a-script-fails-all-three-ways) this needs a
decision before a PDF is offered for them. Sindhi and Thaana read better than the
LibreOffice file.

What fails, as far as the files and the readers' output show:

- **poppler** keeps a comma or full stop and the space after it in the order of the
  page, as if they were written from left to right. It does the same with the
  LibreOffice files.
- **PDFium** puts a comma before a number which begins a right-to-left line.
  Thaana loses most lines.
- **Firefox** reads a space before a nonspacing mark which ends a word, in
  Persian, Sindhi and most Thaana lines. Giving the mark and its letter one glyph
  with both characters in reading order made every right-to-left sample pass in
  Firefox, and cost PDFium and poppler lines (Arabic in PDFium 13 lines of 18
  instead of 16, Thaana none). Both orders inside one glyph were tried; neither
  suits all three readers. The glyphs stay apart.

### What the ways gave

Samples which the library as it is does not pass, in lines which came back from
*poppler / pdfium / pdf.js / pypdf*:

| Sample | Lines | Way 1: poppler / pdfium / pdf.js / pypdf | Way 2 | Way 3 |
| --- | --- | --- | --- | --- |
| arabic | 18 | 1 / 2 / 0 / 0 | 1 / 2 / 0 / 0 | 13 / 16 / 18 / 15 |
| bengali | 18 | 12 / 12 / 0 / 0 | 1 / 6 / 1 / 1 | 18 / 18 / 18 / 18 |
| burmese | 17 | 17 / 10 / 0 / 0 | 2 / 13 / 2 / 1 | 17 / 17 / 17 / 17 |
| gujarati | 17 | 11 / 14 / 0 / 0 | 7 / 16 / 9 / 9 | 17 / 17 / 17 / 17 |
| gurmukhi | 17 | 17 / 12 / 0 / 0 | 10 / 17 / 10 / 10 | 17 / 17 / 17 / 17 |
| hebrew | 18 | 12 / 16 / 3 / 3 | 12 / 16 / 6 / 6 | 12 / 16 / 18 / 14 |
| hindi | 18 | 15 / 11 / 0 / 0 | 8 / 13 / 9 / 7 | 18 / 18 / 18 / 18 |
| kannada | 18 | 18 / 18 / 1 / 1 | 8 / 14 / 6 / 6 | 18 / 18 / 18 / 18 |
| khmer | 17 | 14 / 10 / 0 / 0 | 2 / 5 / 2 / 2 | 17 / 17 / 17 / 17 |
| lao | 17 | 1 / 9 / 0 / 0 | 3 / 1 / 17 / 1 | 17 / 17 / 17 / 17 |
| malayalam | 18 | 18 / 12 / 0 / 0 | 7 / 15 / 4 / 5 | 18 / 18 / 18 / 18 |
| marathi | 18 | 15 / 16 / 0 / 0 | 10 / 14 / 9 / 9 | 18 / 18 / 18 / 18 |
| oriya | 17 | 4 / 14 / 0 / 0 | 2 / 4 / 9 / 2 | 17 / 17 / 17 / 17 |
| persian | 17 | 2 / 4 / 0 / 0 | 2 / 4 / 0 / 0 | 12 / 15 / 15 / 14 |
| sindhi | 17 | 2 / 2 / 0 / 0 | 2 / 2 / 0 / 0 | 12 / 15 / 16 / 14 |
| sinhala | 17 | 2 / 12 / 0 / 0 | 3 / 4 / 7 / 2 | 17 / 17 / 17 / 17 |
| tamil | 17 | 17 / 17 / 0 / 0 | 4 / 15 / 3 / 3 | 17 / 17 / 17 / 17 |
| telugu | 18 | 14 / 17 / 0 / 0 | 14 / 15 / 10 / 10 | 18 / 18 / 18 / 18 |
| thaana | 17 | 0 / 0 / 0 / 0 | 0 / 1 / 1 / 1 | 12 / 6 / 1 / 14 |
| thai | 18 | 18 / 15 / 1 / 1 | 11 / 15 / 18 / 18 | 18 / 18 / 18 / 18 |
| tibetan | 17 | 4 / 14 / 3 / 3 | 4 / 4 / 17 / 4 | 17 / 17 / 17 / 17 |
| urdu | 17 | 3 / 8 / 0 / 0 | 3 / 8 / 0 / 0 | 13 / 15 / 17 / 15 |
| urdu-nastaliq | 17 | 0 / 0 / 0 / 0 | 0 / 0 / 0 / 0 | 13 / 15 / 17 / 15 |
| vietnamese | 17 | 17 / 17 / 10 / 10 | 17 / 17 / 10 / 10 | 17 / 17 / 17 / 17 |

Way 3 is the way for every script which needs it, and way 2 is not built. The
columns of ways 1 and 2 were measured before new glyphs were at least one unit wide
and before the present spacing between paragraphs; the counts of way 3 did not
change with either. Way 2 is worse than way 1 for many scripts of India and South-East Asia. It cannot
serve a letter with more glyphs than characters, and it keeps one glyph for two
characters where the font does. No sample needs way 2, so it is not in the crate.
Way 3 hardly changes a page. Compared before the present spacing, drawn at 300 dots
an inch by poppler, no dark pixel
of one is further than one pixel from ink of way 1, or the reverse; drawn by
PDFium, a few pixels at edges are two pixels away, none further.

### Right-to-left lines

Measured before the line became one piece, with each word its own piece and the
`ReversedChars` mark, lines of 18 for Arabic and Hebrew and of 17 for the others,
*poppler / pdfium / pdf.js / pypdf*:

| Sample | As on the page | In reading order |
| --- | --- | --- |
| arabic | 13 / 16 / 3 / 3 | 13 / 16 / 3 / 17 |
| hebrew | 12 / 16 / 3 / 3 | 12 / 16 / 4 / 17 |
| persian | 12 / 15 / 2 / 2 | 12 / 15 / 2 / 16 |

Firefox cuts such a line at every mark, so neither drawing order can pass there.
Replacement text on the page for a whole line gave no line in poppler or PDFium.
Without any mark and with the pieces in one sequence, Arabic reached 10 lines in
Firefox; with one font for the line as well, all 18. Only the drawing as on the
page is in the crate.

### The pages

Every page of every sample was drawn as an image with the present spacing and looked
at: the sections of a CV stand apart, and no heading ends a page. Before that
spacing, page images were compared with those of the library as it is, by pixels.
**No reader of the languages has judged them.** Orca, PDFBox, pdfminer.six, Preview and Acrobat were not tried.

Run `tests/measure_extraction.py` on the folder written with `KAREERO_PDF_OUT`;
[PDF pages](pdf-pages.md#repeat-the-measurement) gives the commands.
