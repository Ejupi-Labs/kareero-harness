#!/usr/bin/env python3
"""Save every sample as a PDF with LibreOffice, using only the fonts in one folder.

The result is the mark that another writer of the same lines has to reach. The
lines are laid into drawing documents, so that LibreOffice Draw, which shares
its PDF export with Writer, is enough. It runs one office process for all documents, with its own profile and its own font
configuration inside the output folder.

    write_with_libreoffice.py --samples tests/samples --fonts FONTS --out FOLDER
"""

import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
from pathlib import Path
from xml.sax.saxutils import escape, quoteattr

NAMESPACES = " ".join(
    f'xmlns:{prefix}="urn:oasis:names:tc:opendocument:xmlns:{name}:1.0"'
    for prefix, name in (
        ("office", "office"),
        ("style", "style"),
        ("text", "text"),
        ("fo", "xsl-fo-compatible"),
        ("svg", "svg-compatible"),
        ("meta", "meta"),
        ("draw", "drawing"),
    )
) + ' xmlns:dc="http://purl.org/dc/elements/1.1/"'

LINES_PER_PAGE = 26
FONT_SOURCES = Path(__file__).resolve().parent.parent / "fonts" / "sources.json"
EXPORT = {
    name: {"type": "boolean", "value": "true"}
    for name in ("PDFUACompliance", "UseTaggedPDF")
}


# LibreOffice sets these scripts like Latin ones, so their own font has to be
# named for the paragraph and Noto Sans for the runs that font does not hold.
SET_LIKE_LATIN = ("Armenian", "Georgian", "Ethiopic")


def western_font(sample, font):
    """The East Asian fonts hold digits and Latin letters, and come first in their
    documents. Most other script fonts do not, so Noto Sans writes those."""
    if "CJK" in font or sample["script"] in SET_LIKE_LATIN:
        return font
    return "Noto Sans"


def text_properties(sample, font, points, bold):
    parts = sample["language"].split("-")
    language = parts[0]
    country = parts[-1] if len(parts) > 1 and len(parts[-1]) == 2 else "none"
    family = quoteattr(font)
    western = quoteattr(western_font(sample, font))
    weight = "bold" if bold else "normal"
    sizes = " ".join(
        f'{kind}:font-size{suffix}="{points}pt" {kind}:font-weight{suffix}="{weight}"'
        for kind, suffix in (("fo", ""), ("style", "-asian"), ("style", "-complex"))
    )
    return (
        f"<style:text-properties style:font-name={western} style:font-name-asian={family}"
        f" style:font-name-complex={family}"
        f' fo:language="{language}" fo:country="{country}"'
        f' style:language-asian="{language}" style:country-asian="{country}"'
        f' style:language-complex="{language}" style:country-complex="{country}"'
        f' fo:color="#222222" {sizes}/>'
    )


def marked_up(sample, text):
    """Name Noto Sans for the runs which the script font does not hold: digits and
    Latin words in a right-to-left paragraph, where the office would otherwise
    take the script font, and also punctuation in the scripts set like Latin."""
    if sample["script"] in SET_LIKE_LATIN:
        runs = r"([!-~]+)"
    elif sample["direction"] == "rtl":
        runs = r"([0-9A-Za-z]+)"
    else:
        return escape(text)
    return "".join(
        f'<text:span text:style-name="latin">{escape(piece)}</text:span>' if index % 2 else escape(piece)
        for index, piece in enumerate(re.split(runs, text))
    )


def flat_document(sample, document, font):
    """A flat drawing: one text frame for each page, with the margins of the page.

    Drawing documents do not flow text onto a new page, so the lines are dealt
    out here, LINES_PER_PAGE to a page.
    """
    mode = "rl-tb" if sample["direction"] == "rtl" else "lr-tb"
    faces = "".join(
        f"<style:font-face style:name={quoteattr(name)} svg:font-family={quoteattr(chr(39) + name + chr(39))}/>"
        for name in dict.fromkeys(("Noto Sans", font))
    )
    styles = ""
    for name, points, bold in (("body", 10.5, False), ("heading", 13, True), ("title", 20, True)):
        styles += (
            f'<style:style style:name="{name}" style:family="paragraph">'
            f'<style:paragraph-properties style:writing-mode="{mode}" fo:text-align="start"'
            ' fo:line-height="130%" fo:margin-bottom="6pt" style:text-autospace="none"/>'
            f"{text_properties(sample, font, points, bold)}</style:style>"
        )
    styles += (
        '<style:style style:name="frame" style:family="graphic">'
        '<style:graphic-properties draw:stroke="none" draw:fill="none" fo:padding="0mm"'
        ' draw:auto-grow-height="false" draw:auto-grow-width="false" fo:wrap-option="wrap"/>'
        "</style:style>"
        '<style:style style:name="latin" style:family="text">'
        '<style:text-properties style:font-name="Noto Sans" style:font-name-complex="Noto Sans"/>'
        "</style:style>"
    )
    lines = sample[document]
    pages = ""
    for start in range(0, len(lines), LINES_PER_PAGE):
        words = "".join(
            f'<text:p text:style-name="{line["style"]}">{marked_up(sample, line["text"])}</text:p>'
            for line in lines[start : start + LINES_PER_PAGE]
        )
        pages += (
            f'<draw:page draw:name="page{start}" draw:master-page-name="Standard">'
            '<draw:frame draw:style-name="frame" svg:x="25.4mm" svg:y="25.4mm"'
            ' svg:width="159.2mm" svg:height="246.2mm">'
            f"<draw:text-box>{words}</draw:text-box></draw:frame></draw:page>"
        )
    title = escape(f"{sample['sample']} {document}")
    return (
        f'<?xml version="1.0" encoding="UTF-8"?><office:document {NAMESPACES}'
        ' office:version="1.3" office:mimetype="application/vnd.oasis.opendocument.graphics">'
        f"<office:meta><dc:title>{title}</dc:title></office:meta>"
        f"<office:font-face-decls>{faces}</office:font-face-decls>"
        f"<office:automatic-styles>{styles}"
        '<style:page-layout style:name="page">'
        '<style:page-layout-properties fo:page-width="210mm" fo:page-height="297mm"/>'
        "</style:page-layout></office:automatic-styles>"
        '<office:master-styles><style:master-page style:name="Standard" style:page-layout-name="page"/>'
        "</office:master-styles>"
        f"<office:body><office:drawing>{pages}</office:drawing></office:body></office:document>"
    )


def check_fonts(folder):
    """Stop unless the folder holds exactly the font files the repository names."""
    named = {
        source["file"]: source["sha256"]
        for source in json.loads(FONT_SOURCES.read_text(encoding="utf-8"))
    }
    held = {path.name for path in folder.iterdir() if path.suffix.lower() in (".ttf", ".ttc", ".otf")}
    wrong = sorted(held ^ set(named)) + sorted(
        name for name in held & set(named)
        if hashlib.sha256((folder / name).read_bytes()).hexdigest() != named[name]
    )
    if wrong:
        sys.exit(f"{folder} does not match {FONT_SOURCES.name}: {', '.join(wrong)}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--samples", type=Path, required=True)
    parser.add_argument("--fonts", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    arguments = parser.parse_args()
    check_fonts(arguments.fonts)
    out = arguments.out.resolve()
    for folder in ("documents", "pdf", "home", "font-cache"):
        (out / folder).mkdir(parents=True, exist_ok=True)

    entries, sources = [], []
    for path in sorted(arguments.samples.glob("*.json")):
        sample = json.loads(path.read_text(encoding="utf-8"))
        choices = [(sample["sample"], sample["fonts"][0])]
        if "also_in_font" in sample:
            other = sample["also_in_font"].split()[1].lower()
            choices.append((f"{sample['sample']}-{other}", sample["also_in_font"]))
        for variant, font in choices:
            for document in ("cv", "letter"):
                name = f"{variant}-{document}"
                source = out / "documents" / f"{name}.fodg"
                source.write_text(flat_document(sample, document, font), encoding="utf-8")
                sources.append(str(source))
                entries.append(
                    {"name": name, "sample": str(path.resolve()), "document": document,
                     "pdf": str(out / "pdf" / f"{name}.pdf")}
                )

    configuration = out / "fonts.conf"
    configuration.write_text(
        '<?xml version="1.0"?><fontconfig>'
        f"<dir>{escape(str(arguments.fonts.resolve()))}</dir>"
        f"<cachedir>{escape(str(out / 'font-cache'))}</cachedir></fontconfig>",
        encoding="utf-8",
    )
    environment = dict(
        os.environ,
        HOME=str(out / "home"),
        XDG_CONFIG_HOME=str(out / "home" / ".config"),
        XDG_CACHE_HOME=str(out / "home" / ".cache"),
        FONTCONFIG_FILE=str(configuration),
    )
    for entry in entries:
        Path(entry["pdf"]).unlink(missing_ok=True)
    subprocess.run(
        ["soffice", f"-env:UserInstallation={(out / 'profile').as_uri()}", "--headless",
         "--convert-to", "pdf:draw_pdf_Export:" + json.dumps(EXPORT),
         "--outdir", str(out / "pdf"), *sources],
        env=environment, check=True, stdout=subprocess.DEVNULL, timeout=600,
    )
    absent = [entry["name"] for entry in entries if not Path(entry["pdf"]).is_file()]
    if absent:
        sys.exit(f"LibreOffice wrote no PDF for: {', '.join(absent)}")
    (out / "manifest.json").write_text(json.dumps(entries, indent=1), encoding="utf-8")
    print(f"{len(entries)} PDF files in {out / 'pdf'}")


if __name__ == "__main__":
    main()
