# Share documents as PDF

## Why

A CV or a letter is usually shared as PDF: it looks the same on every computer and
employers' forms and mail take it. Kareero writes Word today. Other formats stay
possible, and Word stays one press away.

## What a person gets

**The application does none of this yet.** No page, command or saved record makes
a PDF today. A [writer of pages](contracts/write-pdf-pages.md) stands outside it.

| Behaviour | State |
| --- | --- |
| The person chooses the file type before review. PDF is selected, Word is one press away. | Not built |
| Kareero proposes a file name from the person's name and the kind of document, such as `Maria-Rossi-CV.pdf`. The person can change it before saving or sending. | Not built |
| PDF and Word come from the same ordered lines. | Not built |
| The person sees the pages of the exact PDF before saving. Those bytes are saved, sent and copied. | Not built |
| Everything happens on the device and needs no other program. | Not built |
| A character Kareero cannot write is named, with its line and a way forward. It is never dropped. | Not built |
| Everything saved before keeps its bytes and its meaning. | Not built |

Out of scope: ODT, RTF and HTML, vertical writing, scripts no longer in daily use,
and turning an imported file into another format.

## What this first part delivers

Proof material and a writer of its own, in `src-tauri/crates/pdf-document/`: the
crate, its tests, the font files and the list which says where each one came from.
The folder is not part of the Rust workspace and the application does not use it.

| Item | State |
| --- | --- |
| Sample CVs and letters in the scripts of [PDF pages](contracts/pdf-pages.md#samples), as data | Built |
| A measurement of what four PDF readers give back, with the order in the tags, extra text, PDF/UA-1, size and equal bytes | Built |
| The exact font files named by project, commit, file and SHA-256 | Built |
| The same samples saved as PDF by LibreOffice, and their measured result, the mark to beat | Built |
| Kareero's own PDF writer and the way it says which character a glyph stands for, outside the application: the [second part](contracts/write-pdf-pages.md) | Built |
| The fonts inside the crate, and a [reader of the finished file](contracts/read-a-prepared-pdf.md), which proves what a file of the writer says and is no defence against a file made by hand, with committed samples of writer 1 | Built |
| [Images of the pages](contracts/read-a-prepared-pdf.md#pages-as-images) of a file which the reader accepts, outside the application, compared with poppler in two web views of Linux | Built |
| The page which shows them, the saved record, sending and every screen | Not built |

## Acceptance for this part

| Result | How it is verified |
| --- | --- |
| Every sample has a CV and a letter, holds the hard cases it names, at the line it names, and keeps the hard cases the tests require of it. | `python3 -B -m unittest -v test_measure_extraction` in the test folder |
| The measurement notices a changed letter, a lost or added space, two swapped lines and a missing joiner. | The same tests |
| The order in the tags is that of the tag tree, also with nested pieces, replacement text and reversed words, and text beside the expected lines is counted. | The same tests, with `pypdf` |
| Only the order of sara am and its tone mark is added to the leniency of the readers of the character map. | The same tests |
| A verdict of veraPDF belongs to the complete path of a file. | The same tests |
| All samples are written by LibreOffice with only the named fonts and measured by one command each, in under a few minutes. | [How to repeat the measurement](contracts/pdf-pages.md#repeat-the-measurement) |
| The result is recorded with the exact version of every reader. | [The mark to beat](contracts/pdf-pages.md#the-mark-to-beat) |

## Order of the work

1. Proof material and the mark to beat (this part).
2. A writer outside the application, measured against the six
   [pass conditions](contracts/pdf-pages.md#pass-conditions):
   [the writer and what it reaches](contracts/write-pdf-pages.md#measured).
   Right-to-left scripts do not pass.
3. A reader of the finished file, and frozen sample files of the writer:
   [read a prepared PDF](contracts/read-a-prepared-pdf.md).
4. Images of the pages of a prepared file: [pages as
   images](contracts/read-a-prepared-pdf.md#pages-as-images).
5. The saved record, sending and the screens. Not built. A saved
   record is protected by [the digest of its
   review](contracts/read-a-prepared-pdf.md#what-stops-a-replaced-file).
