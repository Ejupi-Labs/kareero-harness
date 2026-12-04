"""Add one synthetic DOCX to an existing isolated document-proof profile."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import sqlite3
import subprocess
import tempfile
import zipfile
from synthetic_documents_cli import PROFILE_PREFIX, call, selected


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(); parser.add_argument("--binary", type=Path, required=True); parser.add_argument("--profile-id", required=True)
    args = parser.parse_args()
    if os.name != "nt" or not args.binary.is_file() or not re.fullmatch(re.escape(PROFILE_PREFIX) + r"[a-z0-9]{6,32}", args.profile_id):
        raise RuntimeError("PREFLIGHT_UNAVAILABLE")
    if call(args.binary, {"version": 1, "action": "identity"}).get("profileIdentifier") != args.profile_id:
        raise RuntimeError("PROFILE_ID_MISMATCH")
    local = subprocess.check_output(["powershell", "-NoProfile", "-Command", "[Environment]::GetFolderPath('LocalApplicationData')"], text=True, timeout=15).strip()
    profile = Path(local) / args.profile_id
    draft = profile / "history-mapping-drafts.sqlite3"; database = profile / "career-documents.sqlite3"
    if not profile.is_dir() or profile.is_symlink() or not draft.is_file() or not database.is_file():
        raise RuntimeError("PROFILE_UNAVAILABLE")
    before = sha(draft)
    source = Path(tempfile.mkdtemp(prefix="kareero-docx-synthetic-")) / "sample.docx"
    with zipfile.ZipFile(source, "w", zipfile.ZIP_DEFLATED) as archive:
        archive.writestr("[Content_Types].xml", '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>')
        archive.writestr("_rels/.rels", '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="r1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>')
        archive.writestr("word/document.xml", '<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>Synthetic source</w:t></w:r></w:p></w:body></w:document>')
    saved, original = selected(args.binary, source, "document", "document")
    result = call(args.binary, {"version": 1, "action": "verify", "fileVersionId": saved["fileVersionId"], "filename": saved["filename"], "contentDigest": saved["contentDigest"]})
    if result["status"] != "verified" or result["byteLength"] != len(original):
        raise RuntimeError("DOCX_VERIFY_FAILED")
    with sqlite3.connect(database.as_uri() + "?mode=ro", uri=True) as db:
        row = db.execute("SELECT bytes FROM document_versions WHERE version_id=?", (saved["fileVersionId"],)).fetchone()
        if not row or row[0] != original:
            raise RuntimeError("ORIGINAL_BYTES_MISMATCH")
    if sha(draft) != before:
        raise RuntimeError("HISTORY_CHANGED")
    print(json.dumps({"status": "PASS", "docx": "EXACT_BYTES", "historyDraft": "UNCHANGED"}))


if __name__ == "__main__":
    try:
        main()
    except Exception as error:
        allowed = {"PREFLIGHT_UNAVAILABLE", "PROFILE_ID_MISMATCH", "PROFILE_UNAVAILABLE", "CLI_REFUSED", "CLI_INVALID_RECEIPT", "INSPECTION_MISMATCH", "IMPORT_MISMATCH", "DOCX_VERIFY_FAILED", "ORIGINAL_BYTES_MISMATCH", "HISTORY_CHANGED"}
        reason = str(error) if isinstance(error, RuntimeError) and str(error) in allowed else "UNEXPECTED"
        print(json.dumps({"status": "INCOMPLETE", "reason": reason}))
        raise SystemExit(1)
