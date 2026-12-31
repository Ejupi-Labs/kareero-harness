#!/usr/bin/env python3
"""Whether the tags of a right-to-left PDF list the words of every line as read.

    check_tag_order.py FOLDER...

Each folder holds a manifest.json as `script_samples` writes it. pypdf walks the
tag tree and PDFium gives the text of each tagged piece. A line counts when its
pieces, in the order of the tags, make up its words one after the other. Within a
word only the set of characters is compared, so the order of the letters is not
judged here. `pdfinfo -struct-text` cannot judge the order: it prints right-to-left
text in the order of the glyphs. pypdf and pypdfium2 must be importable.
"""

import json, sys, unicodedata, ctypes
from pathlib import Path
import pypdf, pypdfium2, pypdfium2.raw as c

def letters(text):
    text = unicodedata.normalize("NFKD", text)
    return {ch for ch in text if not ch.isspace() and unicodedata.category(ch) != "Cf"}

def piece_texts(path):
    doc = pypdfium2.PdfDocument(path)
    found = {}
    for number, page in enumerate(doc):
        textpage = page.get_textpage()
        for obj in page.get_objects(filter=[c.FPDF_PAGEOBJ_TEXT], textpage=textpage):
            mcid = c.FPDFPageObj_GetMarkedContentID(obj)
            size = c.FPDFTextObj_GetText(obj, textpage, None, 0)
            buffer = (ctypes.c_ushort * (size // 2 + 1))()
            c.FPDFTextObj_GetText(obj, textpage, buffer, size)
            text = bytes(buffer)[: max(size - 2, 0)].decode("utf-16-le", "replace")
            found[(number, mcid)] = found.get((number, mcid), "") + text
    return found

def blocks(path):
    reader = pypdf.PdfReader(path)
    pages = {page.indirect_reference.idnum: n for n, page in enumerate(reader.pages)}
    out = []
    def walk(element):
        kids = element.get("/K", [])
        kids = kids if isinstance(kids, list) else [kids]
        leaves = []
        for kid in kids:
            value = kid.get_object() if hasattr(kid, "get_object") else kid
            if isinstance(value, int):
                leaves.append((pages[element.raw_get("/Pg").idnum], int(value)))
            elif value.get("/Type") == "/MCR":
                where = value.raw_get("/Pg") if "/Pg" in value else element.raw_get("/Pg")
                leaves.append((pages[where.idnum], int(value["/MCID"])))
            else:
                walk(value)
        if leaves:
            out.append(leaves)
    walk(reader.trailer["/Root"]["/StructTreeRoot"].get_object())
    return out

def in_order(line, pieces):
    words = [letters(w) for w in line.split(" ") if letters(w)]
    at, union = 0, set()
    for piece in pieces:
        got = letters(piece)
        if not got:
            continue
        if at >= len(words) or not got <= words[at]:
            return False
        union |= got
        if union == words[at]:
            at, union = at + 1, set()
    return at == len(words)

failed = False
for folder in sys.argv[1:]:
    total = {}
    for entry in json.loads(Path(folder, "manifest.json").read_text()):
        sample = json.loads(Path(entry["sample"]).read_text())
        if sample["direction"] != "rtl":
            continue
        texts = piece_texts(entry["pdf"])
        found = blocks(entry["pdf"])
        lines = sample[entry["document"]]
        assert len(found) == len(lines), (entry["name"], len(found), len(lines))
        good = sum(in_order(l["text"], [texts.get(k, "") for k in b]) for l, b in zip(lines, found))
        key = entry["name"].rsplit("-", 1)[0]
        a, b = total.get(key, (0, 0))
        total[key] = (a + good, b + len(lines))
    print(Path(folder).name, total)
    failed = failed or not total or any(good != lines for good, lines in total.values())
sys.exit(1 if failed else 0)
