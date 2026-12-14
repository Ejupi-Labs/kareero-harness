#!/usr/bin/env python3
"""Compare the photo-free compositor fixtures with independent UTF-8 ledgers."""

import argparse
from hashlib import sha256
from io import BytesIO
import json
from pathlib import Path
import xml.etree.ElementTree as ET
from zipfile import BadZipFile, ZipFile

from verify_retained_plain_cv import PARTS, WORD as W, compare_order, require, verify_case


WIDTHS = {
    "equal": (4333, 4333),
    "wider-left": (5070, 3596),
    "wider-right": (3596, 5070),
}
# Original deterministic Plain output for the two fixed comparison ledgers.
PLAIN = {
    "short": "8797582c8312aaf8ad1923914c55ae2775db8842e02bbb969bb04d7731ac5919",
    "long": "e730df327ecf1bea6deaccdda243252bcb46020e5ec1c8271faa1659618e3741",
}


def one(parent, tag):
    children = parent.findall(W + tag)
    require(len(children) == 1, f"expected one {tag}")
    return children[0]


def check_styles(styles):
    items = {s.get(W + "styleId"): s for s in styles.findall(W + "style")}
    require(set(items) == {"Normal", "Title", "Heading1"}, "unexpected style")
    for name, size in (("Normal", "24"), ("Title", "44"), ("Heading1", "32")):
        style = items[name]
        require(style.get(W + "type") == "paragraph", "non-paragraph style")
        run = one(style, "rPr")
        require(one(run, "sz").get(W + "val") == size, f"wrong size of {name}")
        faces = one(run, "rFonts")
        require(all(faces.get(W + face) == "Times New Roman" for face in ("ascii", "hAnsi")), "font request")
        if name != "Normal":
            require(one(run, "b").get(W + "val", "1") == "1", f"missing bold {name}")
            require(one(one(style, "pPr"), "keepNext").get(W + "val", "1") == "1", "detached heading")


def check_sections(header, body, widths):
    for properties in (header, body):
        page, margin = one(properties, "pgSz"), one(properties, "pgMar")
        require((page.get(W + "w"), page.get(W + "h")) == ("11906", "16838"), "expected A4 portrait")
        require(all(margin.get(W + key) == "1440" for key in ("left", "right", "top", "bottom")), "margins")
    require(one(header, "cols").get(W + "num") == "1", "header width")
    require(one(body, "type").get(W + "val") == "continuous", "body does not follow header")
    columns = one(body, "cols")
    require(columns.get(W + "num") == "2" and columns.get(W + "equalWidth") == "0", "explicit columns")
    observed = [(int(col.get(W + "w")), int(col.get(W + "space"))) for col in columns.findall(W + "col")]
    require(observed == [(widths[0], 360), (widths[1], 0)], f"wrong widths or gutter {observed}")


def check_composition(data, plain, expected, headings, mode):
    with ZipFile(BytesIO(data)) as archive, ZipFile(BytesIO(plain)) as original:
        require(len(archive.namelist()) == len(PARTS) and set(archive.namelist()) == PARTS, "unexpected DOCX parts")
        require(archive.testzip() is None, "DOCX member CRC mismatch")
        for path in PARTS - {"word/document.xml", "word/styles.xml"}:
            require(archive.read(path) == original.read(path), f"changed relationship or content type in {path}")
        document = ET.fromstring(archive.read("word/document.xml"))
        check_styles(ET.fromstring(archive.read("word/styles.xml")))
    body = one(document, "body")
    paragraphs = body.findall(W + "p")
    require(len(paragraphs) == len(expected), "paragraph count")
    require(list(body) == paragraphs + [one(body, "sectPr")], "body contains non-editable structure")
    sections = list(document.iter(W + "sectPr"))
    require(len(sections) == 2, "one full-width header and one continuous two-column body required")
    require(one(one(paragraphs[2], "pPr"), "sectPr") is sections[0], "unexpected header boundary")
    check_sections(*sections, WIDTHS.get(mode, WIDTHS["equal"]))

    actual = []
    for index, paragraph in enumerate(paragraphs):
        properties = one(paragraph, "pPr")
        expected_style = "Heading1" if index in headings else "Normal"
        if index == 1 and mode != "unclassified":
            expected_style = "Title"
        require(one(properties, "pStyle").get(W + "val") == expected_style, f"paragraph style at {index + 1}")
        runs = paragraph.findall(W + "r")
        require(list(paragraph) == [properties, *runs], "unknown paragraph content")
        if index == headings[1] and mode != "continue":
            require(len(runs) == 2 and len(runs[0]) == 1, "missing column break")
            require(one(runs[0], "br").get(W + "type") == "column", "unexpected break")
            runs = runs[1:]
        require(len(runs) == 1 and len(runs[0]) == 1, "unexpected run or drawing")
        actual.append(one(runs[0], "t").text)
    compare_order(actual, expected, "editable Graphical paragraphs")


def verify(root, name, ledger, counts):
    original = verify_case(root, name, ledger, counts)
    if name in PLAIN:
        require(original["docxSha256"] == PLAIN[name], "Plain bytes changed")
    plain = (root / "CV variant.docx").read_bytes()
    expected = ledger.read_text(encoding="utf-8").splitlines()
    headings = [3, 3 + counts[0]]
    if len(counts) > 2:
        headings.append(len(expected) - 20)
        require(expected[headings[-1]] == "Final handover", "wrong continuing contribution")
    outputs = {}
    for mode in [*WIDTHS, "continue", "unclassified"]:
        data = (root / f"{mode}.docx").read_bytes()
        check_composition(data, plain, expected, headings, mode)
        outputs[mode] = sha256(data).hexdigest()
    require(len(set(outputs.values())) == len(outputs), "distinct layouts share bytes")
    return {"plain": original, "photoOffFixtureSha256": outputs}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--evidence", type=Path, required=True)
    cases = {"short": (2, 2), "width": (3, 2), "long": (2, 2, 8, 8, 8, 8, 20), "continuation": (2, 2, 8, 8, 8, 20)}
    for case in cases:
        parser.add_argument(f"--{case}-ledger", type=Path, required=True)
    args = parser.parse_args()
    try:
        results = [verify(args.evidence / k, k, getattr(args, k + "_ledger"), counts) for k, counts in cases.items()]
    except (BadZipFile, ET.ParseError, KeyError, OSError, TypeError, ValueError) as error:
        parser.exit(1, f"Graphical comparison failed: {error}\n")
    print(json.dumps(results, indent=2))


if __name__ == "__main__":
    main()
