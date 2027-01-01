# PDF pages

What a PDF of Kareero has to do with text, how that is measured, and the mark set
by LibreOffice. A writer outside the application exists: [Write PDF
pages](write-pdf-pages.md) says what it does and what was measured, and where the
plan below and that file differ, that file holds.

## The plan for the writer

- One library writes a tagged PDF with embedded subsets of fixed fonts, another
  breaks lines and shapes text. No font is taken from the computer and no date is
  written.
- Fonts: the Noto families, Noto Sans first, then the family of the script, then
  symbols, mathematics and emoji. In a Japanese or Chinese document the East Asian
  font comes first.
- A4, margins of 25.4 mm, text colour 222222. Title 20 pt bold, heading 13 pt bold,
  body 10.5 pt, line height 1.3, 6 pt after a paragraph, aligned to the start side.
- Tags: title H1, heading H2, body P, in reading order, also between right-to-left
  words.
- To say which character a glyph stands for, three ways are measured in this order
  and the first which passes for a script is used there: the writing library as it
  is, Kareero's own characters for each glyph without changing the font, and new
  glyphs in a private copy of the font.
- Right-to-left words are measured in two drawing orders: as they stand on the page,
  and in reading order.

## Samples

`tests/samples/` in `src-tauri/crates/pdf-document` holds one JSON file for each
sample: `language`, `regional_form` (East Asian only), `direction`, `fonts`
(`also_in_font` for a second style of writing),
`breaks_without_space`, and the ordered lines of a `cv` and a `letter`, each with a
`style` of `title`, `heading` or `body`. `may_wrap` marks a paragraph long enough to
be broken over lines. `hard_cases` names each difficult sequence with its code
points and the line which holds it. Characters which cannot be seen or told apart
are written as `\u` escapes.

- Latin (composed and combining accents, the word "office"), Vietnamese, Greek,
  Russian, Serbian, Bulgarian.
- Arabic (lam-alef, a vocalised name), Persian (zero width non-joiner), Sindhi,
  Urdu (in Naskh), Hebrew (a number and a Latin word inside),
  Thaana.
- Hindi, Marathi, Bengali, Gurmukhi, Gujarati, Oriya, Tamil, Telugu, Kannada,
  Malayalam, Sinhala, with a joiner where the language uses one.
- Thai (sara am and tone marks), Lao, Khmer, Burmese, Tibetan, Ethiopic, Georgian,
  Armenian.
- Japanese, Simplified, Taiwan and Hong Kong Chinese, Korean, a name with a
  variation selector, an emoji sequence.

The Latin CV is three pages long. Every person, place and employer is invented. No
name is meant to be a known person's, and any match with a real person is
accidental. The tests keep a fixed list of the hard cases each sample must declare
and hold, so that a difficult sequence cannot leave together with its declaration.
**No native speaker has checked the sentences.** A wrong word does not change what
is measured, but it has to be checked before anybody judges the pages.

## Fonts

`src-tauri/crates/pdf-document/fonts/sources.json` names every font file with its
address, size and SHA-256. The address holds the project, the commit and the file:

| Project | Commit or release | Files |
| --- | --- | --- |
| notofonts/notofonts.github.io | `e0ddd89f2ace818daaa29029b6f19374b8ce4d77` | the script, symbol and mathematics families |
| notofonts/noto-cjk | release Sans2.004, `523d033d6cb47f4a80c58a35753646f5c3608a78` | the East Asian file |
| google/fonts | `8b0a1d0f5983c89bc2b93f1b5fb55f9e252744b5` | the emoji file |

The files stand in `src-tauri/crates/pdf-document/fonts/`. The LibreOffice writer
refuses a folder which does not hold exactly these font files. The mark for Urdu
in Nastaliq below was taken while the two files of that style were named too; they
are no longer in the set, and the measurement is not repeated for it.

## What is measured

`tests/measure_extraction.py` takes a PDF and its expected lines and reports:

- for poppler (`pdftotext`), Chrome's engine (`pypdfium2`), the pdf.js inside the
  installed Firefox (run in Node) and `pypdf`, with their exact versions, how many
  lines came back as whole lines and in order;
- the lines found in the tag tree;
- for each reader and for the tags, the extra lines: text which belongs to no
  expected line, which includes a line that came back wrong;
- the veraPDF verdict for PDF/UA-1, for each file by its complete path;
- the size in bytes, and whether two runs of a writer gave the same bytes.

Trying PDFBox, pdfminer.six, Preview on macOS, Acrobat and a screen reader is not
part of the script and **has not been done**.

### The order in the tags

`tests/tag_tree.py` reads the tag tree itself with `pypdf`, for every script. The
tree gives the order of the marked pieces, also of pieces nested inside a
paragraph. Inside a piece the text stands in content order, turned round inside a
`ReversedChars` sequence, and replacement text takes the place of the glyphs it
covers. Replacement text of a sequence outside every piece counts only for a
piece that sequence encloses.

**A writer of right-to-left text has to mind how the column turns text round.** The
strings of one show operator are turned round together, and separate operators
and sequences keep their order. So a word split over several operators, for
example at a raised mark, comes out with its parts in the wrong order even when
the tree holds the word in its place. Whether PDF asks for each string alone to be
turned round **has not been checked** against the standard, and it has to be
settled before a writer is judged by this column. Nothing is reordered by direction: a right-to-left word drawn from left to
right comes out in that order unless the file says `ReversedChars`. The column
says what the file holds. It does not say what a screen reader does with it.

### Comparison rules

| Reader | Rule | Why |
| --- | --- | --- |
| poppler, Chrome's engine | accents composed (NFC), judged without direction controls | these use the replacement text a PDF may carry |
| pdf.js | compatibility decomposition (NFKD), joiners removed, either order of sara am and its tone mark | it reads the character map only and never copies joiners |
| pypdf | compatibility decomposition (NFKD), either order of sara am and its tone mark | it reads the character map only |
| tags | accents composed (NFC) | |

- **Direction controls.** Poppler puts direction controls around right-to-left text
  whatever the file holds. Pass condition 2 is judged without the controls a reader
  adds by itself. No sample holds a direction control, which a test checks, so
  every one which comes back was added. The removal cannot tell a control a reader
  adds from one a file holds.
- **Thai and Lao sara am.** It is a round mark above and a tail. A tone mark stored
  before or after the round part is the same visible text, so for the two readers
  of the character map both orders are equal, only where the tail follows. Nothing
  else is loosened by this rule.

In the first table below, poppler and Chrome's engine show the judged number, and
in brackets the number with the controls where the two differ. The extra lines are
given as *poppler / pdfium / pdf.js / pypdf / tags*. The second table shows the
same lines compared exactly, under the reader's rule with direction controls
removed, and with direction controls, joiners and all spaces removed. A paragraph
marked `may_wrap` also counts when its pieces on consecutive lines make it, a line
break standing for one space, or for nothing in a script written without spaces.
The letters column allows that in every script.

## Pass conditions

For a writer of Kareero. [Which of them hold](write-pdf-pages.md#pass-conditions)
is recorded with the writer.

1. A person has looked at every page. Shapes, joins, marks and direction are right.
2. Poppler and Chrome's engine give back every line exactly, with its spaces, in
   both directions, after composing accents, judged without the direction controls
   a reader adds by itself. They give back no extra line.
3. Firefox gives back every line, with its spaces, after compatibility
   decomposition and no extra line. So does pypdf for left-to-right lines.
4. The tags give every line in reading order, also between right-to-left words,
   and no extra line. veraPDF reports no failure.
5. A Latin CV stays under 100 KB and every sample under 1 MiB.
6. The same build writes the same bytes twice on the same computer.

### When a script fails all three ways

- **Latin, Greek, Cyrillic, East Asian, Arabic (also Persian and Urdu), Hebrew,
  Devanagari, Bengali, Thai:** the work stops and comes back for a decision, with
  the LibreOffice numbers beside the writer's. Kareero does not quietly give these
  people Word instead.
- **Any other script:** Kareero proposes Word there only when its PDF reads worse
  than the LibreOffice PDF of the same lines, and says why. Otherwise PDF stays
  proposed and this specification lists what was measured.

## The mark to beat

`tests/write_with_libreoffice.py` lays the same lines into A4 drawing documents with
the sizes and spacing above (the writer has since taken [its own
spacing](write-pdf-pages.md#pages)), and saves them as tagged PDF/UA with LibreOffice
26.8.4.1. **It uses Draw, not Writer**, which was not available. Both save PDF
through the same export, but Writer sets lines and tags headings in its own way, so
**the mark should be measured again with Writer** before it decides about a script.
The office sees only the font files named above; where it embeds no bold file for
Georgian and Tibetan headings it thickens the regular one, although the folder
holds a bold file for both. Automatic spacing between East Asian and
Latin text is off, because readers copy that gap as a space.

Readers: poppler 26.08.0; pypdfium2 5.16.1 with PDFium 161.0.8216.0; pdf.js 7.0.182
of Firefox 162.0.2; pypdf 7.4.2; veraPDF 1.30.4. Each row adds up a CV and a
letter.

| Sample | Lines | poppler | pdfium | pdf.js | pypdf | Tags | Extra lines | PDF/UA-1 | Largest bytes | Same bytes twice |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| arabic | 18 | 1 (0) | 2 | 0 | 0 | 0 | 18 / 21 / 21 / 52 / 18 | fails 7.21.7-1 | 22344 | no |
| armenian | 17 | 17 | 17 | 17 | 17 | 17 | 0 / 0 / 0 / 0 / 0 | no failure | 18663 | no |
| bengali | 18 | 12 | 12 | 0 | 0 | 18 | 8 / 8 / 20 / 43 / 0 | fails 7.21.7-1 | 22127 | no |
| bulgarian | 17 | 17 | 17 | 17 | 17 | 17 | 0 / 0 / 0 / 0 / 0 | no failure | 16309 | no |
| burmese | 17 | 17 | 10 | 0 | 0 | 17 | 0 / 9 / 19 / 39 / 0 | fails 7.21.7-1 | 22417 | no |
| chinese-hong-kong | 17 | 17 | 17 | 17 | 17 | 17 | 0 / 0 / 0 / 0 / 0 | no failure | 33703 | no |
| chinese-simplified | 17 | 17 | 17 | 17 | 17 | 17 | 0 / 0 / 0 / 0 / 0 | no failure | 30968 | no |
| chinese-taiwan | 17 | 17 | 17 | 17 | 17 | 17 | 0 / 0 / 0 / 0 / 0 | no failure | 34930 | no |
| emoji-sequence | 18 | 18 | 17 | 17 | 17 | 17 | 0 / 1 / 1 / 1 / 1 | no failure | 18495 | no |
| ethiopic | 17 | 17 | 17 | 17 | 17 | 17 | 0 / 0 / 0 / 0 / 0 | no failure | 19894 | no |
| georgian | 17 | 17 | 17 | 17 | 17 | 17 | 0 / 0 / 0 / 0 / 0 | no failure | 15596 | no |
| greek | 17 | 17 | 17 | 17 | 17 | 17 | 0 / 0 / 0 / 0 / 0 | no failure | 17148 | no |
| gujarati | 17 | 11 | 14 | 1 | 0 | 17 | 7 / 4 / 17 / 24 / 0 | fails 7.21.7-1 | 20898 | no |
| gurmukhi | 17 | 17 | 12 | 0 | 0 | 17 | 0 / 6 / 18 / 39 / 0 | fails 7.21.7-1 | 20307 | no |
| hebrew | 18 | 12 (0) | 13 | 12 | 12 | 0 | 7 / 6 / 7 / 7 / 18 | no failure | 17114 | no |
| hindi | 18 | 15 | 11 | 0 | 0 | 18 | 4 / 8 / 19 / 41 / 0 | fails 7.21.7-1 | 21245 | no |
| japanese-variant-name | 17 | 17 | 17 | 17 | 17 | 17 | 0 / 0 / 0 / 0 / 0 | no failure | 33201 | no |
| japanese | 17 | 17 | 17 | 17 | 17 | 17 | 0 / 0 / 0 / 0 / 0 | no failure | 34805 | no |
| kannada | 18 | 18 | 16 | 1 | 1 | 18 | 0 / 4 / 19 / 21 / 0 | fails 7.21.7-1 | 25129 | no |
| khmer | 17 | 14 | 7 | 0 | 0 | 17 | 4 / 11 / 18 / 32 / 0 | fails 7.21.7-1 | 21322 | no |
| korean | 17 | 17 | 17 | 17 | 17 | 17 | 0 / 0 / 0 / 0 / 0 | no failure | 26634 | no |
| lao | 17 | 1 | 9 | 0 | 0 | 17 | 17 / 9 / 18 / 32 / 0 | fails 7.21.7-1 | 19226 | no |
| latin | 80 | 80 | 80 | 80 | 80 | 80 | 0 / 0 / 0 / 0 / 0 | no failure | 30037 | no |
| malayalam | 18 | 18 | 11 | 0 | 0 | 18 | 0 / 10 / 21 / 35 / 0 | fails 7.21.7-1 | 24921 | no |
| marathi | 18 | 15 | 14 | 0 | 0 | 18 | 4 / 5 / 19 / 29 / 0 | fails 7.21.7-1 | 20757 | no |
| oriya | 17 | 4 | 14 | 0 | 0 | 17 | 14 / 4 / 18 / 25 / 0 | fails 7.21.7-1 | 22307 | no |
| persian | 17 | 2 (0) | 4 | 0 | 0 | 0 | 16 / 15 / 20 / 56 / 17 | fails 7.21.7-1 | 21504 | no |
| russian | 17 | 17 | 17 | 17 | 17 | 17 | 0 / 0 / 0 / 0 / 0 | no failure | 16547 | no |
| serbian | 17 | 17 | 17 | 17 | 17 | 17 | 0 / 0 / 0 / 0 / 0 | no failure | 16366 | no |
| sindhi | 17 | 2 (0) | 2 | 0 | 0 | 0 | 17 / 21 / 19 / 57 / 17 | fails 7.21.7-1 | 21849 | no |
| sinhala | 17 | 2 | 12 | 0 | 0 | 17 | 19 / 7 / 19 / 39 / 0 | fails 7.21.7-1 | 24846 | no |
| tamil | 17 | 17 | 17 | 0 | 0 | 17 | 0 / 0 / 20 / 51 / 0 | fails 7.21.7-1 | 21625 | no |
| telugu | 18 | 14 | 17 | 0 | 0 | 18 | 6 / 1 / 20 / 21 / 0 | fails 7.21.7-1 | 24951 | no |
| thaana | 17 | 0 | 0 | 0 | 0 | 0 | 18 / 18 / 25 / 45 / 17 | fails 7.21.7-1 | 25723 | no |
| thai | 18 | 18 | 15 | 3 | 1 | 18 | 0 / 4 / 16 / 18 / 0 | fails 7.21.7-1 | 19999 | no |
| tibetan | 17 | 4 | 15 | 4 | 4 | 17 | 14 / 2 / 14 / 23 / 0 | fails 7.21.7-1 | 17753 | no |
| urdu | 17 | 3 (0) | 8 | 0 | 0 | 0 | 15 / 11 / 18 / 67 / 17 | fails 7.21.7-1 | 20599 | no |
| urdu-nastaliq | 17 | 0 | 0 | 0 | 0 | 0 | 35 / 139 / 27 / 40 / 17 | fails 7.21.7-1 | 25649 | no |
| vietnamese | 17 | 17 | 17 | 13 | 10 | 17 | 0 / 0 / 4 / 7 / 0 | fails 7.21.7-1 | 17568 | no |

The same lines, each cell as *exact / direction controls removed / letters only*:

| Sample | Lines | poppler | pdfium | pdf.js | pypdf |
| --- | --- | --- | --- | --- | --- |
| arabic | 18 | 0 / 1 / 13 | 2 / 2 / 2 | 0 / 0 / 0 | 0 / 0 / 0 |
| armenian | 17 | 17 / 17 / 17 | 17 / 17 / 17 | 17 / 17 / 17 | 17 / 17 / 17 |
| bengali | 18 | 12 / 12 / 18 | 12 / 12 / 18 | 0 / 0 / 0 | 0 / 0 / 0 |
| bulgarian | 17 | 17 / 17 / 17 | 17 / 17 / 17 | 17 / 17 / 17 | 17 / 17 / 17 |
| burmese | 17 | 17 / 17 / 17 | 10 / 10 / 17 | 0 / 0 / 0 | 0 / 0 / 0 |
| chinese-hong-kong | 17 | 17 / 17 / 17 | 17 / 17 / 17 | 17 / 17 / 17 | 17 / 17 / 17 |
| chinese-simplified | 17 | 17 / 17 / 17 | 17 / 17 / 17 | 17 / 17 / 17 | 17 / 17 / 17 |
| chinese-taiwan | 17 | 17 / 17 / 17 | 17 / 17 / 17 | 17 / 17 / 17 | 17 / 17 / 17 |
| emoji-sequence | 18 | 18 / 18 / 18 | 17 / 17 / 17 | 17 / 17 / 17 | 17 / 17 / 17 |
| ethiopic | 17 | 17 / 17 / 17 | 17 / 17 / 17 | 17 / 17 / 17 | 17 / 17 / 17 |
| georgian | 17 | 17 / 17 / 17 | 17 / 17 / 17 | 17 / 17 / 17 | 17 / 17 / 17 |
| greek | 17 | 17 / 17 / 17 | 17 / 17 / 17 | 17 / 17 / 17 | 17 / 17 / 17 |
| gujarati | 17 | 11 / 11 / 17 | 14 / 14 / 17 | 1 / 1 / 1 | 0 / 0 / 0 |
| gurmukhi | 17 | 17 / 17 / 17 | 12 / 12 / 17 | 0 / 0 / 0 | 0 / 0 / 0 |
| hebrew | 18 | 0 / 12 / 16 | 13 / 13 / 13 | 12 / 12 / 13 | 12 / 12 / 13 |
| hindi | 18 | 15 / 15 / 18 | 11 / 11 / 18 | 0 / 0 / 0 | 0 / 0 / 0 |
| japanese-variant-name | 17 | 17 / 17 / 17 | 17 / 17 / 17 | 17 / 17 / 17 | 17 / 17 / 17 |
| japanese | 17 | 17 / 17 / 17 | 17 / 17 / 17 | 17 / 17 / 17 | 17 / 17 / 17 |
| kannada | 18 | 18 / 18 / 18 | 16 / 16 / 18 | 1 / 1 / 1 | 1 / 1 / 1 |
| khmer | 17 | 14 / 14 / 17 | 7 / 7 / 7 | 0 / 0 / 0 | 0 / 0 / 0 |
| korean | 17 | 17 / 17 / 17 | 17 / 17 / 17 | 17 / 17 / 17 | 17 / 17 / 17 |
| lao | 17 | 1 / 1 / 17 | 9 / 9 / 17 | 0 / 0 / 0 | 0 / 0 / 0 |
| latin | 80 | 80 / 80 / 80 | 80 / 80 / 80 | 79 / 80 / 80 | 79 / 80 / 80 |
| malayalam | 18 | 18 / 18 / 18 | 11 / 11 / 18 | 0 / 0 / 0 | 0 / 0 / 0 |
| marathi | 18 | 15 / 15 / 18 | 14 / 14 / 18 | 0 / 0 / 0 | 0 / 0 / 0 |
| oriya | 17 | 4 / 4 / 17 | 14 / 14 / 17 | 0 / 0 / 0 | 0 / 0 / 0 |
| persian | 17 | 0 / 2 / 13 | 4 / 4 / 5 | 0 / 0 / 0 | 0 / 0 / 0 |
| russian | 17 | 17 / 17 / 17 | 17 / 17 / 17 | 17 / 17 / 17 | 17 / 17 / 17 |
| serbian | 17 | 17 / 17 / 17 | 17 / 17 / 17 | 17 / 17 / 17 | 17 / 17 / 17 |
| sindhi | 17 | 0 / 2 / 14 | 2 / 2 / 2 | 0 / 0 / 0 | 0 / 0 / 0 |
| sinhala | 17 | 2 / 2 / 15 | 12 / 12 / 17 | 0 / 0 / 0 | 0 / 0 / 0 |
| tamil | 17 | 17 / 17 / 17 | 17 / 17 / 17 | 0 / 0 / 0 | 0 / 0 / 0 |
| telugu | 18 | 14 / 14 / 18 | 17 / 17 / 18 | 0 / 0 / 0 | 0 / 0 / 0 |
| thaana | 17 | 0 / 0 / 0 | 0 / 0 / 10 | 0 / 0 / 0 | 0 / 0 / 0 |
| thai | 18 | 18 / 18 / 18 | 15 / 15 / 15 | 3 / 3 / 3 | 1 / 1 / 3 |
| tibetan | 17 | 4 / 4 / 17 | 15 / 15 / 17 | 4 / 4 / 4 | 4 / 4 / 4 |
| urdu | 17 | 0 / 3 / 15 | 8 / 8 / 10 | 0 / 0 / 0 | 0 / 0 / 0 |
| urdu-nastaliq | 17 | 0 / 0 / 9 | 0 / 0 / 0 | 0 / 0 / 0 | 0 / 0 / 0 |
| vietnamese | 17 | 17 / 17 / 17 | 17 / 17 / 17 | 13 / 13 / 13 | 10 / 10 / 13 |

### What the mark shows

- Latin, Greek, Russian, Serbian, Bulgarian, Armenian, Georgian, Ethiopic, Japanese,
  Chinese and Korean come back whole from all four readers and from the tags, with
  no extra line. One Latin line, with a combining accent, differs only in how the
  accent is composed.
- Vietnamese, a Latin script, loses lines in pdf.js and pypdf: the character map
  gives wrong characters for some stacked accents, and veraPDF reports it.
- In the other scripts of India and South-East Asia, pdf.js and pypdf mostly give
  back nothing, while poppler or Chrome's engine often give back most lines. The
  tags hold every line of these scripts.
- Arabic, Persian, Sindhi, Urdu in Naskh, Urdu in Nastaliq and Thaana mostly come
  back wrong. The best result is Chrome's engine on Urdu in Naskh, 8 of 17 lines.
  Hebrew comes back in part.
- The tags give no right-to-left line. LibreOffice draws these words from left to
  right without `ReversedChars`, so the tree holds them in the order of the glyphs.
- In the emoji sample one line of the tags has the emoji sequence at its end, away
  from its place.
- Every file is far below 100 KB. LibreOffice never wrote the same bytes twice.
- veraPDF reports rule 7.21.7-1, a glyph without a usable character, for many
  complex scripts.

### What the writer has to mind

- **Noto Sans Hebrew has no digits**, and most script fonts have no Latin letters.
  The font order with Noto Sans first is needed, or digits are taken from whatever
  font comes next.

## Repeat the measurement

The test folder is the working folder. The tests of the tag tree need `pypdf` and
are skipped without it. The measurement needs LibreOffice with Draw, poppler,
Node 22 or newer, Firefox, Java with veraPDF, `pypdf` and `pypdfium2`. `FONTS` is
`../fonts`. Nothing is downloaded by these commands. Give LibreOffice and
Java a home folder of their own, so that no personal profile is opened.

```sh
python3 -B -m unittest -v test_measure_extraction
python3 -B write_with_libreoffice.py --samples samples --fonts FONTS --out FIRST
python3 -B write_with_libreoffice.py --samples samples --fonts FONTS --out SECOND
python3 -B measure_extraction.py --manifest FIRST/manifest.json \
    --again SECOND/manifest.json --work WORK --verapdf VERAPDF \
    --report report.json --table table.md
```

A writer is measured with the same script, one file at a time (`--pdf`, `--sample`,
`--document`) or through a manifest which lists `name`, `pdf`, `sample` and
`document` for each file. Page images come from `pdftoppm`.

The automated checks of the repository run these tests without `pypdf`, so the
tests of the tag tree are skipped there. They do not run the measurement.
