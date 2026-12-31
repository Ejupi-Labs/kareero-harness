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
  A stream is decompressed to at most 4 MiB, all of them together to 16 MiB,
  and ends where its compressed data ends.
- At most 200,000 glyphs, 256 fonts, 64 characters in the text of one glyph or
  of one replacement on a page, 10,000 characters in a line and 100,000 in all
  lines. The text of a code is held once however often it is shown. Ranges of
  widths rise without overlap, so none is written out twice.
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
- A width which is not the one the embedded TrueType program states for that
  glyph.
- For the East Asian font, whose program is of the other kind: a program which
  cannot be drawn, a visible character without an outline, and a visible
  character other than a mark or the inner part of a Korean syllable which has
  no width, or whose outline reaches more than a tenth of the size past its
  width. The signs which show an empty place need no outline.
- Marked content which the tags do not hold exactly once.
- A line which stands higher than the line before it, a glyph with a width which
  starts left of the one before it, and a letter which starts more than a quarter
  of the size before the end of the letter before it. Marks and white space do
  not end a letter. A glyph without a width, as a stacked mark, is not held to a
  place; which glyphs have no width is checked against the font as above.
- A right-to-left line which does not stand as it is read. See
  [below](#lines-of-two-directions).
- Replacement text on a page which its glyphs do not support.
- Outline entries or the title of a heading tag which differ from the lines, and
  a title or language which differ between the places which hold them.
- Metadata other than the writer's to the letter, apart from title, language,
  number of pages and identifier; an identifier in the trailer which is not the
  one of the metadata; other settings of marking and of the window title than the
  writer's.

## Lines of two directions

The tags give each printed line of a paragraph with right-to-left text in the
order of reading. The reader puts the paragraph together and orders each printed
line for display by the Unicode rules for text of two directions, with the same
library as the layout of the writer. The glyphs on the page have to give every
character of the line in that order: words, digits, addresses, spaces and signs.
Only the characters of one letter may stand in any order.

The direction of the paragraph is not in the file. It is right to left when its
printed lines end at the right margin, and left to right when they start at the
left margin. A line which does both is accepted when either order fits, and a
line which does neither is refused. Words which only the direction of the
paragraph puts in order can so be read either way on a line as wide as the page.

## Which replacement text is believed

Text is compared as written or after compatibility decomposition, without the
signs which draw nothing (soft hyphen, joiners, marks of direction, variation
selectors, skin tones). The two-em and three-em dash count as two and three
dashes. Two characters also count as one when the East Asian or emoji file draws
them with the same glyph, or when a right-to-left line draws one as the mirrored
form of the other. An empty replacement text is never believed.

- On a page, the replacement text of one glyph holds the same characters as that
  glyph, in any order, or the glyph holds the text among further marks or spaces,
  as one does which first drew part of a longer letter. A mark which first drew
  such a part holds the whole of that letter.
- A sign which draws nothing can stand for the glyph of a space, if the next
  glyph of the line starts within a twentieth of the size: the sign takes no
  room. A space can stand for the glyph of such a sign.
- Several glyphs are believed only as one letter (one grapheme cluster) of the
  East Asian or emoji file, without an ASCII letter or digit, except the digit of
  a key cap. There are no more glyphs than characters; every character stands as
  often among the texts of the glyphs, where a text of several characters which
  several glyphs carry counts once; and every glyph holds a character of the
  text. The writing library writes such text where the map from glyphs to text
  cannot.

## What it cannot prove

That a glyph has the shape of its character: the person looks at the pages. The
outlines of TrueType programs are not looked at, and a damaged one can lose a
letter from the page. That a left-to-right line says what the writer was given:
the caller compares. A file whose glyph codes and maps were changed together
reads as other words, which the comparison then refuses. Within one letter of
several glyphs, the order of its characters and, where its glyphs carry the same
text, how often one of them stands. Where a glyph without a width stands is not
checked.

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
| Each of these is refused with its own reason: another amount, a reordered sentence or a repeated digit as replacement text; a word read as nothing; removed, changed or overlapping widths; a word drawn back over itself; digits, words and an address of a right-to-left line out of place, in the tags or on the page; an East Asian glyph without its width or outline; data after a compressed stream; too large streams, too many glyphs, fonts or characters; other metadata, settings, identifiers, outline, parent tree and margins. | `refused_changes` |
| A wrapped right-to-left line with a mark of direction which nothing closes comes back. | `refused_changes` |
| A small file with a long text for one glyph, or a short one shown very often, asks for little memory. | `memory_of_reading` |
| Damaged, cut, deeply nested and self-referring files are refusals, without a stopped thread. | `read_back`, unit tests |
| Too many pages, bytes or glyphs are answers of the writer. | `answers`, unit tests |
