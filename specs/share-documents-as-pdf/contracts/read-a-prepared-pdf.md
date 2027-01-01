# Read a prepared PDF back and show its pages

The crate `src-tauri/crates/pdf-document` reads a finished file of its own
[writer](write-pdf-pages.md) and answers with what the file says. A caller
compares that with what it gave the writer. It also draws the
[pages as images](#pages-as-images). **The application does not use the crate.**

## What it is for

For a file which Kareero's own writer made, the answer is what the file says, so
a caller which finds it equal to the reviewed lines knows that the file says
exactly those lines. It is there to catch faults of the writer, of the fonts and
of the libraries.

Most accidental damage is refused. Damage which is accepted can change the
answer: a changed byte in the text of a right-to-left line, which stands
uncompressed in the tags, can give a look-alike which the glyphs support, such as
a superscript two for a 2, a no-break space for a space or one invisible sign for
another. The page is unchanged, and only a caller which compares every line
notices it.

It is not a defence against a person who builds a file on purpose so that two
programs read it differently. Such a file can be made for one particular program
in more ways than a reader can rule out. The rules below refuse many of them, and
that the reader accepts a file does not show that nobody built it so. A new rule
is added against a fault which the writer or an accident can cause, or where it
takes a few lines.

## What stops a replaced file

Not the reader, but the digest of the open review. The application stores no PDF
yet. The step which stores one has to do all of this:

- The review digest covers the bytes of the file, by their length and SHA-256, as
  well as the lines, language, page format, writer and name. The page which shows
  the review holds it and sends it with the save.
- A save whose digest is not that of the stored row is refused. So a row whose
  bytes, record and digests were replaced together is not saved.
- After a restart the person sees the pages of the stored file again before
  saving.
- The reader compares every line before the review is stored and again before the
  file is saved.
- After the save the stored digests are compared, so a changed byte is refused.

Whoever can write to the store can also change the facts and the draft from which
a file is made, so a stronger reader would not protect more.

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

- Objects are numbered from 1 without a gap and follow one another, with the line
  ends of the writer and nothing else between them. The table of their places is,
  byte for byte, the one the writing library writes: 20 bytes for each entry, with
  ten digits, the generation, `n` and the same line end. The pointer to the table
  is exact too. Other programs cut the table into records of 20 bytes, so a table
  which only says the same would lead them elsewhere.
- A number has no more digits than the writer writes, and no plus sign. A string
  in parentheses holds printable ASCII only, everything else is escaped, as other
  programs read a bare line end there as another byte.
- A whole number is written with digits and no decimal point, as other programs
  ask for one.
- A value nests at most 16 deep. A stream states its length as a plain number.
  A stream is decompressed to at most 4 MiB, all of them together to 16 MiB,
  and ends where its compressed data ends. It is decompressed as strictly as zlib
  does it: a copy from before the start of the data and an impossible table of
  codes are faults, at which other programs would end the page.
- At most 200,000 glyphs, 256 fonts, 64 characters in the text of one glyph or
  of one replacement on a page, 100,000 characters in all replacements on pages,
  10,000 characters in a line and 100,000 in all lines. The text of a code is
  held once however often it is shown. Ranges of widths rise without overlap, so
  none is written out twice, and all fonts together state at most 200,000 widths.
- Whether two characters share a glyph is looked up in a table made once, so
  that no comparison opens a font.
- No comment, encryption, object stream or cross-reference stream. No name twice
  in one dictionary, and no name written with `#`, which other readers take for
  one character. No object which nothing uses.
- Following references never recurses without a bound.
- On a page, no list or dictionary stands inside another.
- A list of the parent tree is compared where it stands and never copied, however
  many pages name it.
- No input stops the program. A failure inside is a refusal. Reading asks for less
  than 512 MiB, whatever the file holds.

## What is refused

- Any entry of the file, catalogue, page, resources, font, outline or tag which
  the writer does not write, so also every annotation, action, script,
  attachment and form.
- A page of another size, or with any other box, rotation or unit. The parent of
  a page is the page tree itself, never a dictionary of its own.
- A position of text or a step between glyphs larger than the writer can need,
  10,000. A step is in thousandths of the size. No two steps follow one another
  within one `TJ`, and no string in it is empty, as other programs add many steps
  up with less precision. The reader adds places up with 64 bits.
- A font on a page whose name is not `f` and at most three digits, the names of
  the writing library. Other programs cut a long name elsewhere and draw with
  another font.
- Another value than the writer's in an entry which holds no text of the
  document: the types of the page tree, tag root and streams, the tab order, the
  set of procedures, the next key of the parent tree, the keys of the parent tree
  and of the pages, the set of glyphs of a font, and in a font description the
  flags, italic angle, ascent, descent, capital height and stem width, which are
  those of the font of the set. Only the box of a font description is checked for
  size alone. A stream is compressed exactly where the writer compresses it.
- On a page, any operator but the ones the writer uses; another colour; a text
  rendering mode other than fill, or fill with the thin outline; another size
  than that of the style; a turned or scaled text position; text outside marked
  content with a number.
- A font whose name is not the same in the font, its descendant and its
  description, is not that of a face of the set, or has a program of the other
  kind. A character in the map of the emoji font which its file does not hold.
- A visible glyph which has an outline and no width, unless its text holds a
  mark, which stacks over its letter, a character which a font of the set draws
  without a width, or a letter of Warang Citi, whose font has such forms of its
  letters.
- A glyph with code 0 or without an entry in the map to text, and a map which
  names more glyphs than a font of TrueType outlines holds.
- A map to text with anything before its first table or after its last one other
  than the writing library writes, to the letter, and a table of ranges. Other
  programs read the whole map.
- A visible glyph whose origin or width reaches outside the margins, by more than
  a quarter of the size of the text, or for a mark by more than the size.
- A width which is not the one the embedded font program states for that glyph.
- For the East Asian font, whose program is of the other kind: a program which
  cannot be drawn, is not keyed by character numbers, has subroutines, which the
  writing library takes apart, or gives a glyph another character number than its
  own place; and a visible character without an outline. The signs which show an
  empty place need none.
- A font description whose box has numbers no font has, or whose name is not
  that of a subset; another character set; other roles of tags; a tag which names
  another parent; marked content of another name than the writer
  gives it; an outline of thickness which was not set.
- Marked content which the tags do not hold exactly once.
- Glyphs which do not stand as the writer places them. See
  [below](#where-glyphs-stand).
- A glyph which draws nothing and carries something visible without its letter
  beside it. See [below](#letters-of-several-glyphs).
- A right-to-left line which does not stand as it is read. See
  [below](#lines-of-two-directions).
- Replacement text on a page which its glyphs do not support.
- Outline entries or the title of a heading tag which differ from the lines, a
  destination other than the top of a place at the left margin of a page, wrong
  links or a wrong count in the outline, and a title or language which differ
  between the places which hold them.
- Metadata other than the writer's to the letter, apart from title, language,
  number of pages and identifier; a character reference in it which is none; an identifier in the trailer which is not the
  one of the metadata; other settings of marking and of the window title than the
  writer's.

## Where glyphs stand

A glyph with a width is held to the place the writer gives it. The distances are
parts of the size of the text.

Every pair of letters, digits and signs of the measured sets is read back, in
both weights. The sets hold what the writer can write of the letters, numbers,
punctuation and symbols of: Latin with Vietnamese, Greek, Cyrillic, Armenian,
Georgian, Hebrew, Arabic, Thaana, Devanagari, Bengali, Gurmukhi, Gujarati, Odia,
Tamil, Telugu, Kannada, Malayalam, Sinhala, Thai, Lao, Tibetan, Burmese, Khmer
and Ethiopic. A pair is two characters of one set, after the digits where the set
has none of its own. Han characters, kana, Hangul and emoji were not paired.

- The glyphs of a printed line stand on one baseline. Only a glyph with a mark
  may stand up to 0.65 above or below it.
- A line starts at the left margin or ends at the right one. The next one stands
  at least the size lower, or on a later page, and every line of the input starts
  a new printed line. A first glyph with a mark may be lifted to 0.65, when the
  glyphs after it keep the size from the line above.
- From left to right, a glyph never starts before the one before it; a glyph with
  a mark may, by 0.25.
- After the last glyph which takes room, the next starts no earlier than 0.25
  before its end, and leaves at least 0.42 of its width. An Ethiopic letter may
  start 0.345 before it, as its font kerns some that far, and the Armenian signs
  which hang over the letter before them 0.5.
- A space keeps at least 0.19. So it cannot vanish.
- No gap is wider than 0.136, or 0.2 after a letter with a tilde or a caron, or a
  Tibetan bracket. Kerning leaves no more: the widest is between two Armenian
  letters of the bold face.
- A sign which takes no room takes none: the next glyph starts within 0.05.

## Letters of several glyphs

A letter of several characters is drawn as a whole by its first glyph, and each
further character has an empty glyph of its own, which stands beside it: after it
from left to right, before it from right to left. An empty glyph which carries
something visible is refused when no glyph with an outline and of the same font
stands there, with only other such glyphs and joiners between. The visible
characters of one letter are equally wide, so an empty glyph which takes a width
takes that of its first glyph. The side is that of the character of the empty
glyph, and either side when it has no direction of its own, as a mark has none,
or the line overrides the direction. A mark which takes the least width can also
stand beside a space or joiner which draws nothing.

Which further characters a first glyph is followed by is not compared across the
file: several fonts draw two spellings of a letter with one first glyph, such as
some conjuncts of Odia or the joined and unjoined forms of Malayalam.

## Lines of two directions

The tags give each printed line of a paragraph with right-to-left text in the
order of reading. The reader puts the paragraph together and orders each printed
line for display by the Unicode rules for text of two directions, with the same
library as the layout of the writer. The glyphs on the page have to give every
character of the line in that order: words, digits, addresses, spaces and signs.
Only the characters of one letter may stand in any order. A glyph carries the
character as it was written, also where its shape is the mirrored one.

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
them with the same glyph. An empty replacement text is never believed.

The emoji file draws the man, the woman and the person of many sequences with
one glyph, which carries whichever form the writer met first. So for one glyph
and its replacement text, where one of them is joined by a zero width joiner, a
man, a woman and a person count as one, and a female or male sign which follows
another character counts for nothing.

- On a page, the replacement text of one glyph holds the same characters as that
  glyph, in the same order. A glyph whose text in the map has several characters,
  as one does which first drew part of a longer letter, can also hold the text
  among further marks or spaces, and a mark which first drew such a part holds the
  whole of that letter. A glyph which carries one character loses no mark of it.
- A sign which draws nothing can stand for the glyph of a space, if the next
  glyph of the line starts within a twentieth of the size: the sign takes no
  room. A space can stand for the glyph of such a sign.
- One glyph of the East Asian file shows a sign from left to right and its
  mirrored form, such as the other bracket, from right to left, and carries
  whichever the writer met first. It can stand for the mirrored form of what it
  carries where that sign is read from right to left in its line, or when the
  same glyph elsewhere carries its character where it is read from right to left.
- Several glyphs are believed only as one letter (one grapheme cluster) of the
  East Asian or emoji file, without an ASCII letter or digit, except the digit of
  a key cap. There are no more glyphs than characters; every character stands as
  often among the texts of the glyphs, where a text of several characters which
  several glyphs carry counts once; and every glyph holds a character of the
  text. The writing library writes such text where the map from glyphs to text
  cannot.
- The characters of all glyphs under replacement texts count against a limit of
  100,000, as the replacement texts themselves do.

## What it cannot prove

That a glyph has the shape of its character: the person looks at the pages. The
outlines of TrueType programs are not looked at beyond whether they are empty,
and a damaged one can lose a letter from the page. That a left-to-right line says
what the writer was given: the caller compares. A file whose glyph codes and maps
were changed together reads as other words, which the comparison then refuses.
Words which only the glyph codes exchange within the rules above are not noticed:
the first glyph of a letter of several glyphs exchanged for that of another
letter which starts with the same character, such as one vowel sign for another;
and an empty glyph put in place of a letter which follows, in the same font, a
letter which is as wide as the empty glyph, or which the empty glyph follows
without taking a width, as a mark does. Within one letter of several glyphs, the order of its
characters and, where its glyphs carry the same text, how often one of them
stands. Where a glyph without a width stands is not checked. A gap of up to 0.136
of the size between two letters can look like a narrow space.

## Files of the writer which it does not read

A page which saves a PDF, which does not exist yet, has to offer Word for these.
They are rare:

- A Thai sara am after a space or a letter of another script, beside
  right-to-left text.
- A lone Korean filler sign, or a lone combining mark, in a right-to-left line.
- A Chinese or Korean tone mark, U+302A to U+302F, on some signs other than an
  ASCII letter or digit, such as a space or a punctuation mark.
- Some texts of random characters in Javanese, Toto, Malayalam, Thaana,
  Tifinagh or Osmanya, a row of regional indicators which make no flag, and tag
  characters on their own.
- In a document with Khmer words, an emoji made of several joined by a zero width
  joiner, followed later by an emoji which shares a part of it, such as 👩🏽‍💻 and
  then 👍🏽, 👩‍💻 and then 👩, or ❤️‍🔥 and then 🔥.
- Two emoji in one document which the emoji file draws with one glyph and which
  differ otherwise than as above:
  - couples and families, with a skin tone or without, such as 👫🏽 and 👭🏽 with
    the same skin tone, 💑 and 👩‍❤️‍👨, 💏 and 👩‍❤️‍💋‍👨, or 👨‍👦 and 🧑‍🧒;
  - some flags which look the same, such as those of Norway and of Svalbard and
    Jan Mayen, or of Australia and of Heard Island and McDonald Islands;
  - in a right-to-left line, some people who face right, such as 🏃‍♀️‍➡️ and then
    🏃;
  - Santa Claus 🎅 with Mx Claus 🧑‍🎄, 🧑‍🩰 and then 🧑, and 🤝 with two hands of two
    skin tones.
- Some old Korean letters built from single parts, such as ᄫᅳ (U+112B U+1173).
- The Greek accent sign ΅ (U+0385) on its own in a Chinese, Japanese or Korean
  document.

## Pages as images

The same crate draws the pages of a file of the writer, so that a person can see
them before saving. It takes the bytes of the file, reads them as above and draws
only a file which the reader accepts. It is for Kareero's own files, never for an
imported one. It answers one SVG document for each page, in order, or the reason
why there is none. The file is not changed.

An image

- holds shapes only, filled or outlined, on white paper of the size of the page:
  no text, script, link, handler, foreign object, picture, style or address, and
  nothing which it takes from outside itself. The only names it refers to are its
  own.
- is to be shown as a picture (`<img>`) of its own. The names inside are the same
  from image to image, so two images put into the markup of one page would show
  the shapes of one another.
- is drawn with the fonts in the file alone. The drawing library is built without
  its substitute fonts and character tables.

**A person using a screen reader gets nothing from the picture.** The page which
shows it, which does not exist yet, has to show the lines of the file as text
beside the pictures, in their order and with their headings, and the pictures
must not be announced as the content.

| Answer instead of images | When |
| --- | --- |
| Refused | the reader does not accept the file, also for a page of another size |
| Cannot be drawn | a font in the file cannot be loaded, or a TrueType glyph which has data for an outline cannot be drawn or draws nothing. The drawing library alone would leave such a letter out without a word |
| Too large | one image is more than 8 MiB, or all together more than 32 MiB |

TrueType outlines are tried with the same version of the library which draws them,
so what passes the trial is what is drawn. That version draws no glyph which is made
of more than 2,048 parts, nests them more than 64 deep or has more than 65,536
points, and such a file is answered as not drawable. No file of the writer comes
near these.

Every page holds its own copy of each shape it shows, so the images are several
times as large as the file. The limits are counted after each page is drawn, so
one page of a file built by hand can ask for more before it is refused. There is
no limit of time. The page which shows a review has to offer a way on for each of
these answers, such as Word, as for a file which the reader refuses.

A damaged outline which still draws some shape is not noticed, and neither is a
damaged one in the East Asian font beyond what the reader checks.

### Measured

A release build on a Linux ARM64 computer. The time is that of the whole call,
with the reading; the memory is what the call asks for beyond what the program
holds already.

| File | PDF | Time | Memory | All images | Largest image |
| --- | --- | --- | --- | --- | --- |
| Three-page Chinese CV | 36 KB | 10 ms | 1.1 MiB | 479 KB | 175 KB |
| Three pages of Chinese, another character each time | 1.0 MB | 63 ms | 15 MiB | 4.1 MB | 1.5 MB |
| 87 pages of Chinese | 353 KB | 290 ms | 24 MiB | 15.1 MB | 175 KB |
| 24 pages of a narrow Latin letter | 87 KB | 140 ms | 14 MiB | 10.0 MB | 422 KB |
| One page of emoji, another one each time | 387 KB | 52 ms | 16 MiB | 4.0 MB | 4.0 MB |
| Five pages of emoji | 613 KB | 249 ms | 44 MiB | 21.4 MB | 5.1 MB |
| 59 pages of Chinese titles | 450 KB | 268 ms | 32 MiB | 24.0 MB | 415 KB |

Files of 10 pages of emoji and more, and 100 pages of Chinese titles, were
answered as too large. The most memory of any measured call was 74 MiB and the
longest call for a file of the writer 472 ms, both of emoji answered so. Titles in
a script without a bold font are outlined, and each such glyph is a shape of its
own.

### Compared with another program

All 78 pages of the sample CVs and letters were drawn at 144 dots to the inch by
poppler 26.08.0 (`pdftoppm`) from the PDF, and by two web views from the images,
each shown as an `<img>` at the same size:

- WebKitGTK 2.54.5 (the 4.1 interface, which Kareero uses on Linux), on a
  compositor without a screen;
- Firefox 162.0.2 without a window.

In both views every dark pixel of the poppler picture (grey under 100) has ink
(under 200) at most one pixel away, and the other way round. What differs are the
edges of strokes, which poppler rounds to whole pixels otherwise. So the pages are
drawn as SVG and not as pictures of pixels.

**Not compared:** WebView2 on Windows and the web view of macOS.

To draw the sample pages again, set `KAREERO_PDF_OUT` to a folder and run
`cargo test --locked --test page_views`: it writes each file and its images
there.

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
| A letter of many characters, drawn by one very wide glyph, comes back. | `read_back` |
| Lines which the map from glyphs to text alone gives wrongly come back right: shared glyphs, letters of several glyphs, blank lines. | `read_back` |
| Spellings which a font draws with the same first glyph come back together, in Odia, Malayalam and Punjabi. | `read_back` |
| Forms of a person which the emoji file draws with one glyph come back together, in either order. | `read_back` |
| A file of another program is refused as not made by this writer. | `read_back` |
| Each of these changes to a file is refused or changes the answer: one changed word, two swapped lines, moved right-to-left words, other replacement text, invisible text, text outside the margins, an attachment, a script, encryption, a missing glyph. | `read_back` |
| Words exchanged by steps in either direction, a vanished space, an added gap, a moved decimal point, two lines on one row, a line above the one before, an earlier page. | `refused_changes` |
| A table after the map to text, a table of ranges, a changed start of a map, a name written with codes, other character numbers of the East Asian program, mirrored signs, a list inside a list on a page. | `refused_changes` |
| Many replacement texts, and many empty glyphs of one letter, are answered quickly. | `refused_changes` |
| A font named otherwise on a page, two steps in a row, an empty string, streams which zlib refuses, a whole number with a decimal point, an unknown character reference, a position far from the page, a program of the other kind under the description of its face. | `refused_changes` |
| Places add up over many steps without loss. | unit tests |
| Pairs of letters which their font spreads or kerns far come back. | `read_back` |
| A table of places with a short entry or a displaced record, bytes between objects, another set of glyphs, a parent of its own with a box or a rotation, large steps which cancel, a lowered word, empty glyphs in place of letters in Latin and Hindi, a replacement text without a mark or in another order, a renamed font, a font without widths, other values in entries without text, many characters under replacement texts. | `refused_changes` |
| Other parents, roles, names, destinations, outline counts, font descriptions and outlines without a thickness, two sizes in a line, too long drawn text and too many characters or parent lists. | `refused_changes` |
| A program which is not keyed by character numbers or has subroutines. | unit tests |
| A man is not taken for a woman where neither is joined to anything. | unit tests |
| Each of these is refused with its own reason: another amount, a reordered sentence or a repeated digit as replacement text; a word read as nothing; removed, changed or overlapping widths; a word drawn back over itself; digits, words and an address of a right-to-left line out of place, in the tags or on the page; an East Asian glyph without its width or outline; data after a compressed stream; too large streams, too many glyphs, fonts or characters; other metadata, settings, identifiers, outline, parent tree and margins. | `refused_changes` |
| A wrapped right-to-left line with a mark of direction which nothing closes comes back. | `refused_changes` |
| A small file with a long text for one glyph, a short one shown very often, one long list of the parent tree named by every page, or long lists and dictionaries in a page stream or in the file, also of names without letters and of dictionaries inside one another, asks for bounded memory. | `memory_of_reading` |
| Damaged, cut, deeply nested and self-referring files are refusals, without a stopped thread. | `read_back`, unit tests |
| Too many pages, bytes or glyphs are answers of the writer. | `answers`, unit tests |
| Every sample page and every page of the committed files is an image of shapes only, which names only its own parts. | `page_views` |
| Every shape is drawn in the colour of the text, on white. | `page_views` |
| A line of letters has one shape for each, and each page of the committed files has as many shapes as recorded, so that a letter which is no longer drawn is noticed. | `page_views` |
| A font whose glyphs are made of each other many times over is answered as not drawable. | `page_views` |
| A file of another program or with a page of another size has no images, a damaged font is answered as not drawable and very many shapes as too large. | `page_views` |
| A three-page Chinese CV has images of less than 1 MiB. | `page_views` |
