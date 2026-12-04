"""Private Windows acceptance for the explicitly isolated document CLI build."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import tempfile
import uuid

EXPECTED_ID = "com.ejupilabs.kareero.syntheticdocuments20261204"


def call(binary, payload):
    result = subprocess.run([str(binary)], input=json.dumps(payload).encode(), stdout=subprocess.PIPE,
                            stderr=subprocess.PIPE, timeout=30, check=False)
    if result.returncode or result.stderr:
        raise RuntimeError("CLI_REFUSED")
    value = json.loads(result.stdout)
    if value.get("version") != 1 or value.get("status") == "refused":
        raise RuntimeError("CLI_INVALID_RECEIPT")
    return value


def pdf():
    objects = [b"<< /Type /Catalog /Pages 2 0 R >>", b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
               b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Contents 4 0 R >>",
               b"<< /Length 0 >>\nstream\n\nendstream"]
    output = bytearray(b"%PDF-1.4\n")
    offsets = []
    for index, obj in enumerate(objects, 1):
        offsets.append(len(output)); output.extend(f"{index} 0 obj\n".encode() + obj + b"\nendobj\n")
    xref = len(output); output.extend(f"xref\n0 {len(objects)+1}\n0000000000 65535 f \n".encode())
    for offset in offsets:
        output.extend(f"{offset:010d} 00000 n \n".encode())
    output.extend(f"trailer\n<< /Size {len(objects)+1} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n".encode())
    return bytes(output)


def selected(binary, path, kind, interpretation):
    original = path.read_bytes(); expected = hashlib.sha256(original).hexdigest()
    inspected = call(binary, {"version": 1, "action": "inspect", "path": str(path), "sourceKind": kind})
    document = inspected["document"]
    if inspected["status"] != "inspected" or document["contentDigest"] != expected or document["byteLength"] != len(original):
        raise RuntimeError("INSPECTION_MISMATCH")
    operation = str(uuid.uuid4())
    saved = call(binary, {"version": 1, "action": "import", "path": str(path), "sourceKind": kind,
                          "token": document["token"], "contentDigest": expected, "interpretation": interpretation,
                          "parentVersionId": None, "operationId": operation})
    checked = call(binary, {"version": 1, "action": "check", "operationId": operation,
                            "token": document["token"], "contentDigest": expected})
    if saved["status"] != "saved" or checked["document"] != saved["document"]:
        raise RuntimeError("IMPORT_MISMATCH")
    return saved["document"], original


def main():
    parser = argparse.ArgumentParser(); parser.add_argument("--binary", type=Path, required=True)
    args = parser.parse_args()
    if os.name != "nt" or not args.binary.is_file():
        raise RuntimeError("PREFLIGHT_UNAVAILABLE")
    identity = call(args.binary, {"version": 1, "action": "identity"})
    if identity.get("profileIdentifier") != EXPECTED_ID:
        raise RuntimeError("PROFILE_ID_MISMATCH")
    local = subprocess.check_output(["powershell", "-NoProfile", "-Command", "[Environment]::GetFolderPath('LocalApplicationData')"], text=True, timeout=15).strip()
    profile = Path(local) / EXPECTED_ID
    if profile.exists() or profile.is_symlink():
        raise RuntimeError("PROFILE_NOT_FRESH")
    private = Path(tempfile.mkdtemp(prefix="kareero-documents-synthetic-"))
    pdf_path = private / "sample.pdf"; pdf_path.write_bytes(pdf())
    rows = [{"source": "synthetic", "posting": f"item-{index}", "status": "sent" if index < 18 else "waiting" if index < 36 else "other"} for index in range(53)]
    history_path = private / "history.json"; history_path.write_text(json.dumps({"version": 1, "rows": rows}), encoding="utf-8")
    document, pdf_bytes = selected(args.binary, pdf_path, "document", "document")
    verified = call(args.binary, {"version": 1, "action": "verify", "fileVersionId": document["fileVersionId"],
                                 "filename": document["filename"], "contentDigest": document["contentDigest"]})
    if verified["status"] != "verified" or verified["byteLength"] != len(pdf_bytes):
        raise RuntimeError("PDF_VERIFY_FAILED")
    source, history_bytes = selected(args.binary, history_path, "history", "history")
    mapping = {"sourceAuthority": "source", "postingId": "posting", "advertisedUrl": None, "destination": None,
               "channel": None, "date": None, "outcome": "status", "reportedValues": ["sent"], "uncertainValues": ["waiting"]}
    preview = call(args.binary, {"version": 1, "action": "history_preview", "fileVersionId": source["fileVersionId"],
                                 "contentDigest": source["contentDigest"], "mapping": mapping})
    if len(preview["rows"]) != 53:
        raise RuntimeError("HISTORY_PREVIEW_FAILED")
    operation = str(uuid.uuid4())
    draft = call(args.binary, {"version": 1, "action": "history_map", "input": {"operationId": operation,
        "fileVersionId": source["fileVersionId"], "contentDigest": source["contentDigest"], "mappingDigest": preview["mappingDigest"],
        "mapping": mapping, "acceptedRowIds": [row["rowId"] for row in preview["rows"]]}})
    cold = call(args.binary, {"version": 1, "action": "history_show", "operationId": operation})
    result = cold["draft"]
    if draft["draft"] != result or result["state"] != "draft_only" or len(result["rows"]) != 53 or (result["reported"], result["uncertain"], result["reviewRequired"]) != (18, 18, 17):
        raise RuntimeError("COLD_HISTORY_FAILED")
    db_path = profile / "career-documents.sqlite3"
    with sqlite3.connect(db_path.as_uri() + "?mode=ro", uri=True) as db:
        for saved, original in [(document, pdf_bytes), (source, history_bytes)]:
            found = db.execute("SELECT bytes FROM document_versions WHERE version_id=?", (saved["fileVersionId"],)).fetchone()
            if not found or found[0] != original:
                raise RuntimeError("ORIGINAL_BYTES_MISMATCH")
    print(json.dumps({"status": "PASS", "pdf": "EXACT_BYTES", "history": "DRAFT_ONLY", "rows": 53,
                      "reported": 18, "uncertain": 18, "reviewRequired": 17, "cold": "PASS"}))


if __name__ == "__main__":
    try:
        main()
    except Exception:
        print(json.dumps({"status": "INCOMPLETE"}))
        raise SystemExit(1)
