# Read a prepared PDF back

The crate `src-tauri/crates/pdf-document` reads a finished file of its own
[writer](write-pdf-pages.md) and answers with what the file says. A caller
compares that with what it gave the writer. **The application does not use the
crate.**

## Answer

The title, the language tag, the number of pages and every line in reading order,
each with its style and text. Three things of the input are not in the file as
they were given:

- A line of white space only comes back empty, with its style.
- A heading comes back as a heading also when the file tags it H1.
- The direction and the regional form are not answered.

A file which the reader does not accept gets one of two refusals:

| Refusal | When |
| --- | --- |
| Not made by this writer | the file is larger than 1 MiB, or lacks the first bytes or the last line which every file of the writer has. Nothing else of it is looked at |
| Refused, with a reason | the file has both, and something in it is not what the writer writes |

The last line of a file is `%pdf-document writer 1`. It is a gate and not a
proof: anybody can copy it. The number is that of the writer, and every later
writer keeps the files of earlier ones readable.

## Trust nothing

The reader parses the file itself, in the one form the writer produces. It does
not use a general PDF library: such a library repairs broken files, follows a
reference to learn the length of a stream and decompresses without a limit.

- Objects are numbered from 1 without a gap and follow one another; the table of
  their places and the pointer to that table must be exact.
- A value nests at most 16 deep. A stream states its length as a plain number.
  A stream is decompressed to at most 4 MiB, all of them together to 16 MiB.
- No comment, encryption, object stream or cross-reference stream. No name twice
  in one dictionary. No object which nothing uses.
- Following references never recurses without a bound.
- No input stops the program. A failure inside is a refusal.

## What is refused

- Any entry of the file, catalogue, page, resources, font, outline or tag which
  the writer does not write, so also every annotation, action, script,
  attachment and form.
- A page of another size, or with any other box, rotation or unit.
- On a page, any operator but the ones the writer uses; another colour; a text
  rendering mode other than fill, or fill with the thin outline; another size
  than that of the style; a turned or scaled text position; text outside marked
  content with a number.
- A glyph with code 0 or without an entry in the map to text, and a map which
  names more glyphs than a font of TrueType outlines holds.
- A visible glyph whose origin or width reaches outside the margins, by more than
  a quarter of the size of the text, or for a mark by more than the size.
- Marked content which the tags do not hold exactly once.
- Glyphs which step back, or a line which stands higher than the line before it,
  so that lines and words stand where they are read. A glyph without a width, as
  a stacked mark, is not held to a place.
- A right-to-left line whose glyphs are not those of its replacement text, or
  whose right-to-left words do not stand on the page in the matching places. A
  line with an explicit embedding, override or isolate mark is not held to the
  places of its words, and words on two sides of a bracket or of a letter read
  from left to right are not held to each other.
- Replacement text on a page which its glyphs do not support.
- Outline entries or the title of a heading tag which differ from the lines, and
  a title or language which differ between the places which hold them.

## Which replacement text is believed

Text is compared as written or after compatibility decomposition, without the
signs which draw nothing (soft hyphen, joiners, marks of direction, variation
selectors, skin tones), and without regard to order. The two-em and three-em dash count as
two and three dashes. Two characters also count as one when the East Asian or
emoji file draws them with the same glyph, or when a right-to-left line draws one
as the mirrored form of the other.

- For a right-to-left line, the replacement text of its tag and the text of its
  glyphs hold the same characters.
- On a page, the replacement text of one glyph holds the same characters as that
  glyph, or the glyph holds the text among further marks or spaces, as one does
  which first drew part of a longer letter. A mark which first drew such a part
  holds the whole of that letter. Of several glyphs, every character of the text is held by one of them,
  and every glyph holds a character of the text. The writing library writes such
  text where the map from glyphs to text cannot: for a letter of the East Asian
  or emoji file drawn with several glyphs, and for a glyph which two characters
  share.

## What it cannot prove

That a glyph has the shape of its character: the person looks at the pages. That
a left-to-right line says what the writer was given: the caller compares. A file
whose glyph codes and maps were changed together reads as other words, which the
comparison then refuses. Where a glyph without a width stands is not checked.

## Committed samples

`tests/written_by_version_1/` holds files of writer 1 and what they say. Every
later version of the reader, and of the libraries, must give the same answer. The
files are never written again in place. Bytes are not compared between systems
or versions: the writer promises equal bytes only from the same build on the same
computer.

## Acceptance and verification

In the folder of the crate, `cargo test --locked`.

| Result | Test |
| --- | --- |
| Every sample CV and letter comes back line by line with style, language and page count. | `read_back` |
| Every family of the font set has a line which comes back. | `read_back` |
| The committed files give their recorded answer. | `read_back` |
| Lines which the map from glyphs to text alone gives wrongly come back right: shared glyphs, letters of several glyphs, blank lines. | `read_back` |
| A file of another program is refused as not made by this writer. | `read_back` |
| Each of these changes to a file is refused or changes the answer: one changed word, two swapped lines, moved right-to-left words, other replacement text, invisible text, text outside the margins, an attachment, a script, encryption, a missing glyph. | `read_back` |
| Damaged, cut, deeply nested and self-referring files are refusals, without a stopped thread. | `read_back`, unit tests |
| Too many pages, bytes or glyphs are answers of the writer. | `answers`, unit tests |
