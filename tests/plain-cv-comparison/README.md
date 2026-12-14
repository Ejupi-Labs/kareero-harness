# Retained Plain CV comparison

The [approved ordered Unicode inputs](../../specs/compose-graphical-cv-variant/quickstart.md#native-ordered-unicode-ledger) describe two fixtures. An independent reviewer supplies `short.txt` and `long.txt` with the exact seven and 59 paragraphs respectively, one per line in UTF-8 with a final LF. Preserve the title, both narrative lines, every contribution, and their punctuation and order. The short case uses the two starter contributions. The 59-paragraph case also uses the four eight-line fillers and complete Final handover contribution. The separately calibrated Graphical page-break case has its own ledger and remains separate.

From the repository root, with the usual native test prerequisites and built frontend in place, run both fixtures and verify the resulting retained Plain files.

```sh
evidence_dir=$(mktemp -d)
KAREERO_PLAIN_CV_COMPARISON_OUTPUT="$evidence_dir" \
  cargo test --manifest-path src-tauri/Cargo.toml --locked --lib \
    campaign_materials::plain_cv_comparison_tests -- --test-threads=1
python3 tests/plain-cv-comparison/verify_retained_plain_cv.py \
  --evidence "$evidence_dir" --short-ledger short.txt --long-ledger long.txt
```

Each fixture uses an isolated synthetic profile, an adopted Campaign opportunity, a provided narrative version and confirmed fact revisions. The test uses the native review, Save, and exact Generated-origin read APIs. Preserve both specimen directories with the exact `CV variant.docx` bytes and receipt. The verifier checks the native source provenance and saved-byte binding, then reads the actual OOXML structure and exact editable text. It checks a single continuous body section, one column, and absence of media and drawings. The fixture establishes the controlled native Plain baseline. Ordinary installed interaction, rendered page layout, fonts, and Graphical output remain separate acceptance checks.

## Compare the editable columns with Photo off

The [layout comparison](../../specs/compose-graphical-cv-variant/quickstart.md#frozen-synthetic-inputs) uses the same native materializer and retained Plain review. A test-only compositor writes five DOCX specimens beside each Plain file. Equal, Wider left and Wider right start **Shift handover** in the next column. Continue removes that break. Unclassified preserves the full text without designating the two narrative lines as name and contact. Only the original Plain file has a native file version and receipt.

Supply independent UTF-8 ledgers with a final LF. Use the same short and long inputs as above. For `width.txt`, insert the following line at paragraph six of the short case, in the **Stock practice** contribution.

> Before opening I counted the flour and entered the numbers on the stock sheet for the next shift.

For `continuation.txt`, omit the final filler contribution from the long case (checked crates 25 through 32). This 51-paragraph calibration preserves **Final handover** and all 19 following lines. Retain the native fact ID and revision when comparing that contribution across a natural page break.

```sh
graphical_dir=$(mktemp -d)
KAREERO_GRAPHICAL_CV_COMPARISON_OUTPUT="$graphical_dir" \
  cargo test --manifest-path src-tauri/Cargo.toml --locked --lib \
    campaign_materials::plain_cv_comparison_tests::graphical -- --test-threads=1
python3 -B tests/plain-cv-comparison/verify_graphical_cv.py \
  --evidence "$graphical_dir" --short-ledger short.txt --long-ledger long.txt \
  --width-ledger width.txt --continuation-ledger continuation.txt
```

The verifier checks Plain custody and exact text, Graphical package parts, editable paragraph order and roles, page settings, the column transition and the one optional column break. Compare actual pages, extraction, effective fonts, reflow and editability separately on disposable copies. These file comparisons grant no Graphical Save, History, inspection or delivery authority.
