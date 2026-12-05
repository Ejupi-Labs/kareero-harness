"""Prepare two synthetic files and check their imported versions without writing application data."""
import argparse
import hashlib
import json
import pathlib
import sqlite3
import uuid
import zipfile
from contextlib import closing


NAMES = ("synthetic.pdf", "letter.docx")


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def create_originals(directory):
    stream = b"BT /F1 14 Tf 50 700 Td (Synthetic application document) Tj ET"
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>", b"<< /Type /Pages /Count 1 /Kids [3 0 R] >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>",
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
        b"<< /Length %d >>\nstream\n" % len(stream) + stream + b"\nendstream",
    ]
    with (directory / NAMES[0]).open("xb") as pdf:
        pdf.write(b"%PDF-1.4\n")
        offsets = []
        for number, body in enumerate(objects, 1):
            offsets.append(pdf.tell())
            pdf.write(b"%d 0 obj\n" % number + body + b"\nendobj\n")
        start = pdf.tell()
        pdf.write(b"xref\n0 6\n0000000000 65535 f \n")
        for offset in offsets:
            pdf.write(b"%010d 00000 n \n" % offset)
        pdf.write(b"trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n" % start)
    parts = {
        "[Content_Types].xml": '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>',
        "_rels/.rels": '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>',
        "word/document.xml": '<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>Synthetic application letter</w:t></w:r></w:p><w:sectPr/></w:body></w:document>',
    }
    with zipfile.ZipFile(directory / NAMES[1], "x") as archive:
        for name, body in parts.items():
            archive.writestr(zipfile.ZipInfo(name, date_time=(2020, 1, 1, 0, 0, 0)), body)


def read_rows(database, query, parameters=()):
    with closing(sqlite3.connect(database.resolve().as_uri() + "?mode=ro", uri=True)) as connection:
        connection.execute("PRAGMA query_only=ON")
        require(connection.execute("PRAGMA integrity_check").fetchall() == [("ok",)], "store_integrity")
        return connection.execute(query, parameters).fetchall()


def exact_document(row, directory):
    version, filename, kind, interpretation, length, digest, data, parent, duplicate = row
    original = (directory / filename).read_bytes()
    require(kind == filename.rsplit(".", 1)[1].lower() and interpretation == "document" and
            not parent and not duplicate and length == len(original) and data == original and
            digest == hashlib.sha256(original).hexdigest(), "original_bytes_or_metadata_mismatch")
    return {"filename":filename, "fileVersionId":str(uuid.UUID(version)), "sha256":digest, "bytes":length}


def one_original(profile, directory, case, filename):
    require(filename in case["documents"] and pathlib.Path(filename).name == filename, "wrong_original")
    database = profile / "career-documents.sqlite3"
    if not database.exists():
        return "ABSENT"
    rows = read_rows(database, """SELECT version_id,filename,format,interpretation,byte_length,digest,bytes,
                     parent_version_id,duplicate_of FROM document_versions WHERE filename=? LIMIT 2""", (filename,))
    if not rows:
        return "ABSENT"
    require(len(rows) == 1, "original_count")
    exact_document(rows[0], directory)
    return "EXACT"


def snapshot(profile, directory, case):
    goals = read_rows(profile / "goals.sqlite3", "SELECT id,title,aim FROM goals LIMIT 2")
    require(len(goals) == 1 and goals[0][1:] == (case["goalTitle"], case["aim"]), "goal_mismatch")
    goal = str(uuid.UUID(goals[0][0]))
    rows = read_rows(profile / "career-documents.sqlite3",
                     """SELECT version_id,filename,format,interpretation,byte_length,digest,bytes,
                        parent_version_id,duplicate_of FROM document_versions ORDER BY filename LIMIT 3""")
    require(len(rows) == 2 and {row[1] for row in rows} == set(NAMES), "document_count_or_name")
    documents = [exact_document(row, directory) for row in rows]
    require(documents[0]["fileVersionId"] != documents[1]["fileVersionId"], "repeated_version")
    return {"goalId":goal, "documents":documents}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("step", choices=("prepare", "observe", "empty", "observe-one"))
    parser.add_argument("--case", type=pathlib.Path, required=True)
    parser.add_argument("--profile", type=pathlib.Path)
    parser.add_argument("--output", type=pathlib.Path)
    parser.add_argument("--previous", type=pathlib.Path)
    parser.add_argument("--document")
    args = parser.parse_args()
    if args.step == "prepare":
        create_originals(args.case.parent)
    elif args.step == "empty":
        database = args.profile / "career-documents.sqlite3"
        require(not database.exists() or read_rows(database, "SELECT COUNT(*) FROM document_versions") == [(0,)], "cancel_wrote_document")
    elif args.step == "observe-one":
        try:
            print(one_original(args.profile, args.case.parent, json.loads(args.case.read_bytes()), args.document))
        except ValueError:
            print("MISMATCH")
        except (OSError, sqlite3.Error):
            print("UNAVAILABLE")
    else:
        result = snapshot(args.profile, args.case.parent, json.loads(args.case.read_bytes()))
        if args.previous:
            require(result == json.loads(args.previous.read_bytes()), "cold_snapshot_changed")
        with args.output.open("x", encoding="utf-8") as file:
            json.dump(result, file)
