#!/usr/bin/env python3
"""Verify exact native Plain CV evidence against independently supplied ledgers."""

import argparse
from hashlib import sha256
from io import BytesIO
import json
from pathlib import Path
import xml.etree.ElementTree as ET
from zipfile import BadZipFile, ZipFile


WORD = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
REL = "{http://schemas.openxmlformats.org/package/2006/relationships}"
OFFICE_REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/"
PARTS = {
    "[Content_Types].xml",
    "_rels/.rels",
    "word/_rels/document.xml.rels",
    "word/document.xml",
    "word/styles.xml",
}


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def check_relationship(archive, part, role, target):
    root = ET.fromstring(archive.read(part))
    require(root.tag == REL + "Relationships" and len(root) == 1, part)
    relation = root[0]
    require(
        relation.tag == REL + "Relationship"
        and relation.attrib == {"Id": "rId1", "Type": OFFICE_REL + role, "Target": target},
        f"unexpected relationship in {part}",
    )


def editable_paragraphs(data):
    with ZipFile(BytesIO(data)) as archive:
        names = archive.namelist()
        require(len(names) == len(PARTS) and set(names) == PARTS, "unexpected Plain DOCX parts")
        require(archive.testzip() is None, "DOCX member CRC mismatch")
        check_relationship(archive, "_rels/.rels", "officeDocument", "word/document.xml")
        check_relationship(archive, "word/_rels/document.xml.rels", "styles", "styles.xml")
        document = ET.fromstring(archive.read("word/document.xml"))

    require(document.tag == WORD + "document" and len(document) == 1, "unexpected document root")
    body = document[0]
    require(body.tag == WORD + "body" and len(body) > 1, "missing editable document body")
    section = body[-1]
    require(section.tag == WORD + "sectPr", "missing final Plain section")
    section_children = [child.tag for child in section]
    require(
        section_children in ([WORD + "pgSz", WORD + "pgMar"], [WORD + "pgSz", WORD + "pgMar", WORD + "cols"]),
        "unexpected Plain section properties",
    )
    columns = section.find(WORD + "cols")
    require(
        columns is None or (columns.get(WORD + "num", "1") == "1" and len(columns) == 0),
        "Plain section must have one column",
    )

    paragraphs = []
    for index, paragraph in enumerate(body[:-1]):
        ordinal = index + 1
        require(paragraph.tag == WORD + "p" and len(paragraph) > 1, f"paragraph {ordinal} is not editable")
        style = "Title" if index == 0 else "Normal"
        properties = paragraph[0]
        require(
            properties.tag == WORD + "pPr"
            and len(properties) == 1
            and properties[0].tag == WORD + "pStyle"
            and properties[0].get(WORD + "val") == style,
            f"unexpected style or section break at paragraph {ordinal}",
        )
        runs = paragraph[1:]
        require(
            all(
                run.tag == WORD + "r"
                and len(run) == 1
                and run[0].tag == WORD + "t"
                and len(run[0]) == 0
                for run in runs
            ),
            f"unexpected non-text content at paragraph {ordinal}",
        )
        paragraphs.append("".join(run[0].text or "" for run in runs))
    return paragraphs


def compare_order(actual, expected, source):
    require(len(actual) == len(expected), f"{source} has {len(actual)} paragraphs, expected {len(expected)}")
    for index, (observed, wanted) in enumerate(zip(actual, expected), 1):
        require(observed == wanted, f"{source} differs at paragraph {index}: {observed!r} vs {wanted!r}")


def check_native_binding(receipt, case, expected, fact_counts):
    require(receipt["case"] == case and receipt["nativeTestPid"] > 0, "wrong native fixture")
    review = receipt["review"]
    draft = review["draft"]
    request = draft["request"]
    document = receipt["document"]
    narrative = receipt["providedNarrative"]
    source = draft["source"]
    require(
        request["kind"] == "cv"
        and request["campaignId"]
        and "pantaContextId" not in request
        and request["operationId"] == review["operation"]["operationId"]
        and request["selection"]["goalId"] == source["goalId"] == receipt["goalId"]
        and request["selection"]["vacancyId"] == source["vacancyId"]
        and source["listingTitle"] == expected[0],
        "CV review does not match the typed adopted Campaign selection",
    )
    require(
        review["state"] == "saved"
        and review["document"] == document
        and review["contentDigest"] == document["contentDigest"]
        and document["format"] == "docx"
        and document["interpretation"] == "document"
        and document["filename"] == "CV variant.docx",
        "missing exact saved Plain CV receipt",
    )
    excerpt = "\n".join(expected[1:3])
    excerpt_bytes = excerpt.encode("utf-8")
    choice = request["narrative"]
    require(
        narrative["format"] == "text"
        and narrative["interpretation"] == "narrative"
        and narrative["byteLength"] == len(excerpt_bytes)
        and narrative["contentDigest"] == sha256(excerpt_bytes).hexdigest()
        and choice == {
            "fileVersionId": narrative["fileVersionId"],
            "contentDigest": narrative["contentDigest"],
            "excerpt": excerpt,
        },
        "wrong original narrative version, content or selection",
    )
    paragraphs = draft["paragraphs"]
    compare_order([paragraph["text"] for paragraph in paragraphs], expected, "native review")
    narrative_identity = {key: choice[key] for key in ("fileVersionId", "contentDigest")}
    provenance = [{"kind": "opportunity"}] + [{"kind": "narrative", **narrative_identity}] * 2
    requested_facts = request["facts"]
    retained_facts = draft["facts"]
    confirmations = receipt["factConfirmations"]
    require(len(fact_counts) == len(requested_facts) == len(retained_facts) == len(confirmations), "wrong confirmed fact count")
    require(len({fact["id"] for fact in retained_facts}) == len(fact_counts), "duplicate confirmed fact")
    start = 3
    for count, requested, fact, confirmation in zip(fact_counts, requested_facts, retained_facts, confirmations):
        contribution = "\n".join(expected[start : start + count])
        identity = {key: fact[key] for key in ("id", "revision")}
        require(
            requested == {**identity, "wording": contribution}
            and fact["contribution"] == contribution
            and confirmation["factId"] == identity["id"]
            and confirmation["resultRevision"] == identity["revision"]
            and confirmation["confirmedAt"] == fact["confirmedAt"],
            f"wrong confirmed fact identity or text at paragraph {start + 1}",
        )
        provenance.extend([{"kind": "fact", **identity}] * count)
        start += count
    require([paragraph["provenance"] for paragraph in paragraphs] == provenance, "wrong paragraph provenance")
    return document


def verify_case(root, case, ledger, fact_counts):
    ledger_bytes = ledger.read_bytes()
    expected = ledger_bytes.decode("utf-8").splitlines()
    require(len(expected) == 3 + sum(fact_counts), f"wrong number of paragraphs in {case} ledger")
    require(ledger_bytes == ("\n".join(expected) + "\n").encode("utf-8"), f"{case} ledger must use LF")
    receipt_path = root / "receipt.json"
    receipt_bytes = receipt_path.read_bytes()
    receipt = json.loads(receipt_bytes)
    document = check_native_binding(receipt, case, expected, fact_counts)
    path = root / document["filename"]
    data = path.read_bytes()
    digest = sha256(data).hexdigest()
    require((digest, len(data)) == (document["contentDigest"], document["byteLength"]), "retained DOCX digest or length differs")
    compare_order(editable_paragraphs(data), expected, "DOCX editable paragraphs")
    require(path.read_bytes() == data, "retained DOCX changed during readback")
    require(receipt_path.read_bytes() == receipt_bytes, "native receipt changed during readback")
    return {
        "case": case,
        "paragraphs": len(expected),
        "columns": 1,
        "photos": 0,
        "ledgerSha256": sha256(ledger_bytes).hexdigest(),
        "docxSha256": digest,
        "docxBytes": len(data),
        "fileVersionId": document["fileVersionId"],
        "reviewOperation": receipt["review"]["operation"],
        "receiptSha256": sha256(receipt_bytes).hexdigest(),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--evidence", type=Path, required=True, help="directory with the native short and long evidence")
    parser.add_argument("--short-ledger", type=Path, required=True, help="independent UTF-8 ledger with seven paragraphs")
    parser.add_argument("--long-ledger", type=Path, required=True, help="independent UTF-8 ledger with 59 paragraphs")
    args = parser.parse_args()
    try:
        short = verify_case(args.evidence / "short", "short", args.short_ledger, (2, 2))
        long = verify_case(args.evidence / "long", "long", args.long_ledger, (2, 2, 8, 8, 8, 8, 20))
        require(short["fileVersionId"] != long["fileVersionId"], "short and long native file versions collide")
        require(
            short["reviewOperation"]["operationId"] != long["reviewOperation"]["operationId"],
            "short and long native review operations collide",
        )
    except (BadZipFile, ET.ParseError, KeyError, OSError, TypeError, ValueError) as error:
        parser.exit(1, f"Plain CV comparison failed: {error}\n")
    print(json.dumps([short, long], indent=2))


if __name__ == "__main__":
    main()
