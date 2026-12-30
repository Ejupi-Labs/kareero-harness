#!/usr/bin/env python3
"""Measure how many lines of a PDF come back from four readers.

One document:

    measure_extraction.py --pdf CV.pdf --sample samples/hindi.json --document cv --work FOLDER

Many documents, listed in a manifest as the LibreOffice writer makes it:

    measure_extraction.py --manifest FOLDER/manifest.json --work FOLDER [--again OTHER/manifest.json]

The readers are poppler (pdftotext), Chrome's engine (pypdfium2), the pdf.js
inside the installed Firefox (run by Node) and pypdf. pypdfium2 and pypdf must be
importable. pdfinfo gives the order in the tags and veraPDF, when its program is
named, checks PDF/UA-1. The answer is one JSON report, and with --table also two Markdown tables.

A line counts when the reader gives it back as a whole line, in its place among
the others. Two columns are compared with no more leniency than their name says:

    exact   the characters as they came out, no normalisation
    rule    the reader's own rule, see RULES
    marks   the rule, and direction control characters removed (looser)
    letters the rule, and direction controls, joiners and all spaces removed
            (looser, only to see whether the letters came back)
"""

import argparse
import json
import re
import subprocess
import sys
import unicodedata
import zipfile
from pathlib import Path

JOINERS = "\u200c\u200d"
DIRECTION_CONTROLS = "\u061c\u200e\u200f\u202a\u202b\u202c\u202d\u202e\u2066\u2067\u2068\u2069"
# Poppler and Chrome's engine may compose accents differently. Firefox and pypdf
# read the character map only, so compatibility forms count as their parts.
# Firefox never copies joiners, whatever the file holds.
RULES = {
    "poppler": ("NFC", ""),
    "pdfium": ("NFC", ""),
    "pdf.js": ("NFKD", JOINERS),
    "pypdf": ("NFKD", ""),
}
COLUMNS = ("exact", "rule", "marks", "letters")
MOST_PIECES_OF_A_WRAPPED_LINE = 12


def transformation(reader, column):
    if column == "exact":
        return lambda text: text
    form, removed = RULES[reader]
    if column in ("marks", "letters"):
        removed += DIRECTION_CONTROLS
    if column == "letters":
        removed += JOINERS
    table = dict.fromkeys(map(ord, removed))

    def apply(text):
        text = unicodedata.normalize(form, text).translate(table)
        return "".join(text.split()) if column == "letters" else text

    return apply


def lines_of(text):
    return [line for line in re.split(r"\r\n|[\n\r\f]", text) if line.strip()]


def pieces_make(target, pieces, without_space):
    """Whether these extracted lines, one after the other, are this wrapped line.

    A line break may stand for one space of the line. In a script written without
    spaces it may also stand between any two characters.
    """
    position = 0
    for index, piece in enumerate(pieces):
        if not target.startswith(piece, position):
            # The space of the break may have been written before the break.
            if not (index < len(pieces) - 1 and piece.endswith(" ") and target.startswith(piece[:-1], position)):
                return False
            piece = piece[:-1]
        position += len(piece)
        if index < len(pieces) - 1:
            if target.startswith(" ", position) and not piece.endswith(" "):
                position += 1
            elif not (without_space or piece.endswith(" ")):
                return False
    return position == len(target)


def compare(expected, extracted, without_space=False):
    """Which expected lines came back, in order.

    expected is a list of (text, may_wrap), extracted a list of lines. Returns the
    indexes of the expected lines which did not come back and the number of
    extracted lines which belong to no expected line.
    """
    rows, width = len(expected), len(extracted)
    best = [[0] * (width + 1) for _ in range(rows + 1)]
    used = [[0] * (width + 1) for _ in range(rows + 1)]
    step = [[None] * (width + 1) for _ in range(rows + 1)]
    for i in range(rows, -1, -1):
        for j in range(width, -1, -1):
            choices = []
            if i < rows:
                choices.append((best[i + 1][j], used[i + 1][j], (i + 1, j, False)))
            if j < width:
                choices.append((best[i][j + 1], used[i][j + 1], (i, j + 1, False)))
            if i < rows and j < width:
                target, may_wrap = expected[i]
                longest = MOST_PIECES_OF_A_WRAPPED_LINE if may_wrap else 1
                for end in range(j + 1, min(j + longest, width) + 1):
                    pieces = extracted[j:end]
                    if pieces == [target] or (may_wrap and pieces_make(target, pieces, without_space)):
                        choices.append(
                            (best[i + 1][end] + 1, used[i + 1][end] + end - j, (i + 1, end, True))
                        )
            if choices:
                best[i][j], used[i][j], step[i][j] = max(choices, key=lambda choice: choice[:2])
    missing, i, j, taken = [], 0, 0, 0
    while step[i][j] is not None:
        next_i, next_j, matched = step[i][j]
        if matched:
            taken += next_j - j
        elif next_i != i:
            missing.append(i)
        i, j = next_i, next_j
    missing.extend(range(i, rows))
    return missing, width - taken


def score(reader, expected, text, without_space, column):
    apply = transformation(reader, column)
    wanted = [(apply(line), may_wrap) for line, may_wrap in expected]
    without_space = without_space or column == "letters"
    return compare(wanted, [apply(line) for line in lines_of(text)], without_space)


def poppler_text(path):
    return subprocess.run(
        ["pdftotext", "-enc", "UTF-8", str(path), "-"], check=True, capture_output=True
    ).stdout.decode("utf-8")


def pdfium_text(path):
    import pypdfium2

    document = pypdfium2.PdfDocument(path)
    try:
        return "\n".join(page.get_textpage().get_text_range() for page in document)
    finally:
        document.close()


def pypdf_text(path):
    import pypdf

    return "\n".join(page.extract_text() for page in pypdf.PdfReader(path).pages)


def pdfjs_texts(paths, firefox, work):
    """The text of every file from the pdf.js of the installed Firefox."""
    build = work / "pdfjs"
    build.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(firefox / "omni.ja") as archive:
        for name in ("pdf.mjs", "pdf.worker.mjs"):
            (build / name).write_bytes(archive.read(f"chrome/pdfjs/content/build/{name}"))
    helper = Path(__file__).resolve().with_name("extract_with_pdfjs.mjs")
    answer = subprocess.run(
        ["node", str(helper), str(build), *map(str, paths)], check=True, capture_output=True
    ).stdout
    return json.loads(answer)


def versions(firefox, pdfjs_version, verapdf):
    import pypdf
    import pypdfium2

    said = subprocess.run(["pdftotext", "-v"], capture_output=True, text=True).stderr
    application = (firefox / "application.ini").read_text(encoding="utf-8")
    found = {
        "poppler": said.split()[2],
        "pdfium": f"pypdfium2 {pypdfium2.version.PYPDFIUM_INFO}, PDFium {pypdfium2.version.PDFIUM_INFO}",
        "pdf.js": f"{pdfjs_version}, Firefox {re.search(r'^Version=(.+)$', application, re.M).group(1)}",
        "pypdf": pypdf.__version__,
    }
    if verapdf:
        said = subprocess.run([str(verapdf), "--version"], capture_output=True, text=True).stdout
        found["veraPDF"] = said.split()[1]
    return found


def tag_texts(path):
    """The text of each block of the tag tree, in the order of the tree."""
    said = subprocess.run(
        ["pdfinfo", "-struct-text", str(path)], check=True, capture_output=True
    ).stdout.decode("utf-8")
    blocks = []
    for line in said.split("\n"):
        stripped = line.strip()
        if stripped.endswith("(block)"):
            blocks.append("")
        elif blocks and stripped.startswith('"') and stripped.endswith('"'):
            blocks[-1] += stripped[1:-1]
    return [block for block in blocks if block.strip()]


def tag_order(expected, blocks, right_to_left):
    """Lines found in the tags, as printed and, for a right-to-left document,
    also with the characters of every block turned round."""
    apply = transformation("poppler", "rule")
    wanted = [(apply(line).strip(), False) for line, _ in expected]
    found = {}
    readings = {"as_printed": blocks}
    if right_to_left:
        readings["turned_round"] = [block[::-1] for block in blocks]
    for name, reading in readings.items():
        missing, _ = compare(wanted, [apply(block).strip() for block in reading])
        found[name] = len(wanted) - len(missing)
    return found


def check_ua(paths, verapdf):
    """The veraPDF verdict of every file, with the rules which failed."""
    answer = subprocess.run(
        [str(verapdf), "-f", "ua1", "--format", "json", *map(str, paths)], capture_output=True
    ).stdout
    verdicts = {}
    for job in json.loads(answer)["report"]["jobs"]:
        result = job["validationResult"][0]
        verdicts[Path(job["itemDetails"]["name"]).name] = {
            "compliant": result["compliant"],
            "failed": [
                f"{rule['clause']}-{rule['testNumber']}" for rule in result["details"]["ruleSummaries"]
            ],
        }
    return verdicts


def expected_lines(sample, document):
    return [(line["text"], line.get("may_wrap", False)) for line in sample[document]]


def measure(entries, work, firefox=Path("/usr/lib64/firefox"), verapdf=None, again=None):
    """entries: dicts with name, pdf, sample (a path) and document."""
    work = Path(work).resolve()
    work.mkdir(parents=True, exist_ok=True)
    paths = [Path(entry["pdf"]).resolve() for entry in entries]
    pdfjs = pdfjs_texts(paths, firefox, work)
    verdicts = check_ua(paths, verapdf) if verapdf else {}
    documents = []
    for entry, path in zip(entries, paths):
        sample = json.loads(Path(entry["sample"]).read_text(encoding="utf-8"))
        expected = expected_lines(sample, entry["document"])
        texts = {
            "poppler": poppler_text(path),
            "pdfium": pdfium_text(path),
            "pdf.js": pdfjs["texts"][str(path)],
            "pypdf": pypdf_text(path),
        }
        readers = {}
        for reader, text in texts.items():
            result = {}
            for column in COLUMNS:
                missing, extra = score(reader, expected, text, sample["breaks_without_space"], column)
                result[column] = len(expected) - len(missing)
                if column == "rule":
                    result["missing"], result["extra"] = missing, extra
            readers[reader] = result
            (work / f"{entry['name']}.{reader}.txt").write_text(text, encoding="utf-8")
        second = Path(again[entry["name"]]) if again else None
        documents.append(
            {
                "name": entry["name"],
                "script": sample["script"],
                "direction": sample["direction"],
                "lines": len(expected),
                "bytes": path.stat().st_size,
                "same_bytes_twice": path.read_bytes() == second.read_bytes() if second else None,
                "tags": tag_order(expected, tag_texts(path), sample["direction"] == "rtl"),
                "ua1": verdicts.get(path.name),
                "readers": readers,
            }
        )
    return {"versions": versions(firefox, pdfjs["version"], verapdf), "documents": documents}


def tables(report):
    """The report as two Markdown tables, the CV and the letter of a sample added up."""
    samples = {}
    for document in report["documents"]:
        samples.setdefault(document["name"].rsplit("-", 1)[0], []).append(document)

    def total(documents, reader, column):
        return sum(d["readers"][reader][column] for d in documents)

    rule = ["| Sample | Lines | " + " | ".join(RULES) + " | Tags | PDF/UA-1 | Largest bytes | Same bytes twice |",
            "|" + " --- |" * (len(RULES) + 6)]
    other = ["| Sample | Lines | " + " | ".join(RULES) + " |", "|" + " --- |" * (len(RULES) + 2)]
    for name, documents in samples.items():
        lines = sum(d["lines"] for d in documents)
        tags = str(sum(d["tags"]["as_printed"] for d in documents))
        if documents[0]["direction"] == "rtl":
            tags += f" ({sum(d['tags']['turned_round'] for d in documents)} turned round)"
        verdicts = [d["ua1"] for d in documents if d["ua1"]]
        ua = "not run"
        if verdicts:
            failed = sorted({rule_id for verdict in verdicts for rule_id in verdict["failed"]})
            ua = "no failure" if all(v["compliant"] for v in verdicts) else "fails " + ", ".join(failed)
        same = {d["same_bytes_twice"] for d in documents}
        same = "not tried" if None in same else "yes" if same == {True} else "no"
        rule.append(
            f"| {name} | {lines} | "
            + " | ".join(str(total(documents, reader, "rule")) for reader in RULES)
            + f" | {tags} | {ua} | {max(d['bytes'] for d in documents)} | {same} |"
        )
        other.append(
            f"| {name} | {lines} | "
            + " | ".join(
                " / ".join(str(total(documents, reader, column)) for column in ("exact", "marks", "letters"))
                for reader in RULES
            )
            + " |"
        )
    return "\n".join(rule) + "\n\n" + "\n".join(other) + "\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    what = parser.add_mutually_exclusive_group(required=True)
    what.add_argument("--manifest", type=Path)
    what.add_argument("--pdf", type=Path)
    parser.add_argument("--sample", type=Path)
    parser.add_argument("--document", choices=("cv", "letter"))
    parser.add_argument("--again", type=Path, help="the second run of the same writer: a manifest, or one PDF")
    parser.add_argument("--work", type=Path, required=True)
    parser.add_argument("--firefox", type=Path, default=Path("/usr/lib64/firefox"))
    parser.add_argument("--verapdf", type=Path)
    parser.add_argument("--report", type=Path)
    parser.add_argument("--table", type=Path, help="also write the report as Markdown tables")
    arguments = parser.parse_args()

    if arguments.manifest:
        entries = json.loads(arguments.manifest.read_text(encoding="utf-8"))
        again = arguments.again and {
            entry["name"]: entry["pdf"]
            for entry in json.loads(arguments.again.read_text(encoding="utf-8"))
        }
    else:
        if not (arguments.sample and arguments.document):
            parser.error("--pdf needs --sample and --document")
        name = arguments.pdf.stem
        entries = [{"name": name, "pdf": arguments.pdf, "sample": arguments.sample, "document": arguments.document}]
        again = arguments.again and {name: arguments.again}

    report = measure(entries, arguments.work, arguments.firefox, arguments.verapdf, again)
    text = json.dumps(report, ensure_ascii=False, indent=1)
    if arguments.report:
        arguments.report.write_text(text, encoding="utf-8")
    else:
        sys.stdout.write(text + "\n")
    if arguments.table:
        arguments.table.write_text(tables(report), encoding="utf-8")


if __name__ == "__main__":
    main()
