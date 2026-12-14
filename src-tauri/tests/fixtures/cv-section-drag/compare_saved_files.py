"""Read every physical DOCX paragraph against the independent section fixture."""

import argparse
import hashlib
import json
from pathlib import Path
import xml.etree.ElementTree as ET
import zipfile


W = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"


def read_json(path):
    return json.loads(path.read_text(encoding="utf-8"))


def decode_file(path, receipt, expected):
    content = path.read_bytes()
    with zipfile.ZipFile(path) as archive:
        body = ET.fromstring(archive.read("word/document.xml")).find(W + "body")
    assert body is not None, path
    paragraphs = []
    for paragraph in body.iter(W + "p"):
        fragments = []
        for element in paragraph.iter():
            if element.tag == W + "t":
                fragments.append(element.text or "")
            elif element.tag in (W + "br", W + "cr"):
                fragments.append("\n")
            elif element.tag == W + "tab":
                fragments.append("\t")
        paragraphs.append("".join(fragments))
    digest = hashlib.sha256(content).hexdigest()
    assert len(content) == receipt["byteLength"], path
    assert digest == receipt["contentDigest"], path
    assert paragraphs == expected, (path, paragraphs, expected)
    return {
        "fileVersionId": receipt["fileVersionId"],
        "sha256": digest,
        "byteLength": len(content),
        "paragraphs": paragraphs,
    }


def compare_route(route, directory, fixture):
    head = read_json(directory / "cold-draft.json")
    cv = read_json(directory / "original-cv-receipt.json")
    letter = read_json(directory / "saved-letter.json")
    letter_review = read_json(directory / "letter-review.json")
    facts = read_json(directory / "confirmed-facts.json")
    narrative = read_json(directory / "narrative-file.json")
    scope = head["binding"]["scope"]
    context = scope["context"]
    request = head["review"]["draft"]["request"]
    assert bool(context.get("campaignId")) == (route == "campaign")
    assert bool(context.get("pantaContextId")) == (route == "retained-panta")
    for key in ("assessmentId", "selection", "campaignId", "pantaContextId"):
        assert context.get(key) == request.get(key) == letter_review["draft"]["request"].get(key)
    assert head["binding"] == cv["binding"]
    assert head["head"]["operation"] == cv["revision"] == cv["origin"]["review"]
    assert head["root"] == cv["revision"]
    assert letter_review["operation"] != cv["revision"]
    assert letter["fileVersionId"] != cv["document"]["fileVersionId"]
    assert request["narrative"]["fileVersionId"] == narrative["fileVersionId"]
    assert request["narrative"]["contentDigest"] == narrative["contentDigest"]
    facts_by_label = {}
    occurrences = []
    sections = {section["label"]: section for section in fixture["sections"]}
    assert len(facts) == len(head["head"]["order"]) == len(sections) == 4
    for label, fact, order in zip(fixture["initialOrder"], facts, head["head"]["order"], strict=True):
        assert order == {"id": fact["id"], "revision": fact["revision"]}
        section = sections[label]
        assert fact["wording"] == "\n".join(section["paragraphs"])
        facts_by_label[label] = order
        for index, text in enumerate(section["paragraphs"]):
            occurrences.append({"section": label, **order, "sourceParagraphIndex": index,
                                "original": text, "effective": text})
    assert len({ref["id"] for ref in facts_by_label.values()}) == 4
    fixed = [fixture["title"], *fixture["narrative"]]
    expected_cv = fixed + [occurrence["effective"] for occurrence in occurrences]
    letter_label = fixture["earlierLetterSection"]
    expected_letter = [fixture["title"], *sections[letter_label]["paragraphs"]]
    saved_cv = decode_file(directory / "original-cv.docx", cv["document"], expected_cv)
    saved_letter = decode_file(directory / "saved-letter.docx", letter, expected_letter)
    return {
        "binding": head["binding"], "root": head["root"], "head": head["head"]["operation"],
        "confirmedSections": facts_by_label, "occurrences": occurrences,
        "selectedNarrative": narrative, "cv": saved_cv, "cvOrigin": cv["origin"],
        "letter": saved_letter, "letterOperation": letter_review["operation"],
        "earlierInspection": {"status": "unobserved", "fileVersionId": saved_cv["fileVersionId"]},
        "futureColdParagraphs": fixed + [
            text for label in fixture["campaignColdAgentOrder" if route == "campaign"
                                      else "retainedPantaColdShortlistOrder"]
            for text in sections[label]["paragraphs"]
        ],
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("capture", type=Path)
    args = parser.parse_args()
    fixture = read_json(Path(__file__).with_name("saved-sections.json"))
    records = {route: compare_route(route, args.capture / route, fixture)
               for route in ("campaign", "retained-panta")}
    assert records["campaign"]["binding"] != records["retained-panta"]["binding"]
    print(json.dumps(records, indent=2))
