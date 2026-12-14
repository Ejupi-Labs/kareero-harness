# Synthetic retained CV expectations

The following ledgers specify every paragraph in order. The first entry in each CV is the bold title. Stock practice is a plain body label immediately followed by its content. Each block specifies one page, with its first and last nonempty lines as shown. The native save and cold-read witnesses and the retained DOCX XML must agree with the ledger before conversion. Source geometry is portrait A4 at 595.30 × 841.90 pt with a 72 pt inset on each side.

The short and replacement versions share the display filename `CV variant.docx`. Their reviewed text, version IDs and byte digests differ. Page-fit and native-scale review covers the whole page, including the title, label and its following content, the apostrophe, em dash, accented glyph and ampersand, and the final paragraph.

## Short CV

<!-- short page 1 -->
```text
Bakery role
Stock practice
I organized l’atelier — café & stock.
I checked the stock before handover.
```

The controlled paint clip removes strokes inside `café` on page 1. Its full text alternative still contains the entire accent and punctuation line.

## Flowing CV

The fixed ledger includes 26 stock batches and expects 29 lines on page 1 and three on page 2.

<!-- flowing page 1 -->
```text
Bakery role
Stock practice
I prepared and checked stock batch 01.
I prepared and checked stock batch 02.
I prepared and checked stock batch 03.
I prepared and checked stock batch 04.
I prepared and checked stock batch 05.
I prepared and checked stock batch 06.
I prepared and checked stock batch 07.
I prepared and checked stock batch 08.
I prepared and checked stock batch 09.
I prepared and checked stock batch 10.
I prepared and checked stock batch 11.
I prepared and checked stock batch 12.
I prepared and checked stock batch 13.
I prepared and checked stock batch 14.
I prepared and checked stock batch 15.
I prepared and checked stock batch 16.
I prepared and checked stock batch 17.
I prepared and checked stock batch 18.
I prepared and checked stock batch 19.
I prepared and checked stock batch 20.
I prepared and checked stock batch 21.
I prepared and checked stock batch 22.
I prepared and checked stock batch 23.
I prepared and checked stock batch 24.
I prepared and checked stock batch 25.
I prepared and checked stock batch 26.
I logged the last batch for the morning shift.
```

<!-- flowing page 2 -->
```text
I checked the first crate for the afternoon shift.
I marked the crates ready for the next shift.
I reconciled the final stock count with the handover notes.
```

The first and last lines at the natural break are complete. Page 2 starts with the afternoon check and ends with the reconciliation. The `preceding` landmark is the crate-marking paragraph. The reordered-tail control must keep that paragraph and the final paragraph readable in switched order. The removed-tail control drops only the final paragraph and leaves a nonblank page 2.

## Same-name replacement

<!-- replacement page 1 -->
```text
Bakery role
Stock practice
I organized l’atelier — café & supplies.
I checked the stock before handover.
```

## Landmark rectangles

Independent QA records the actual point rectangles against the exact saved versions, complete reference images and per-page runs. Use top-left MediaBox coordinates. Enclose each named line or paragraph and give the `clip-interior` rectangle a smaller area strictly inside the accent-line rectangle, over strokes inside `café`. Product Design confirms the location and surrounding layout at native raster size. The regions are frozen with the exact reference artifacts, source ledger and configuration before scoring. A different natural break or unclear visible placement holds that reference open for review.
