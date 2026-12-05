"""Compare one ordinary campaign application's retained state with its owned recipient's Maildir."""

import argparse
from contextlib import closing
from email import policy
from email.parser import BytesParser
import hashlib
import json
from pathlib import Path
import re
import sqlite3
import sys
from uuid import UUID


STAGES = ("review", "approved", "sent", "cold")
ATTACHMENT_TYPES = {".pdf": "application/pdf",
                    ".docx": "application/vnd.openxmlformats-officedocument.wordprocessingml.document"}
COMPARISONS = ("resolved_case", "native_database", "native_review", "recipient_mime", "prior_stage", "save_receipt")
MAX_MESSAGE = 40 * 1024 * 1024


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def require_uuid(value):
    require(isinstance(value, str) and str(UUID(value)) == value and UUID(value).version == 4,
            "expected a canonical version 4 ID")
    return value


def read_bounded(path, maximum):
    require(path.is_file() and not path.is_symlink(), "invalid evidence file")
    with path.open("rb") as stream:
        data = stream.read(maximum + 1)
    require(len(data) <= maximum, "evidence too large")
    return data


def expected_case(path, originals=None):
    raw = read_bounded(path, 64 * 1024)
    case = json.loads(raw)
    for key in ("goalId", "campaignId", "assessmentId", "verificationId", "packetVersionId"):
        require_uuid(case[key])
    for key in ("sourceUrl", "recipient", "sender", "subject", "body"):
        require(isinstance(case[key], str) and bool(case[key].strip()), "missing case value")
    require(case["sourceUrl"].startswith("https://"), "missing official source")
    require(case["sender"].casefold() != case["recipient"].casefold(), "separate test accounts required")
    names = case["documents"]
    require(isinstance(names, list) and 1 <= len(names) <= 16, "expected reviewed documents")
    require(all(isinstance(name, str) and name not in ("", ".", "..") and "/" not in name
                and "\\" not in name for name in names), "document must be a basename")
    require(len(set(names)) == len(names), "duplicate document")
    expected = []
    for name in names:
        data = read_bounded((originals or path.parent) / name, MAX_MESSAGE)
        expected.append({"name": name, "bytes": len(data), "sha256": digest(data)})
    return case, expected, digest(raw)


def read_application(database, case):
    require(database.is_file(), "native database missing")
    sql = """SELECT a.value FROM sessions AS s, json_each(s.state, '$.applications') AS a
             WHERE s.goal_id = ? AND json_extract(s.state, '$.goalId') = ?
               AND json_extract(a.value, '$.review.campaignMail.packet.operation.packetVersionId') = ?
             LIMIT 2"""
    with closing(sqlite3.connect(database.resolve().as_uri() + "?mode=ro", uri=True)) as db:
        db.execute("PRAGMA query_only=ON")
        require(db.execute("PRAGMA application_id").fetchone()[0] == 0x4B474153, "wrong application database")
        rows = db.execute(sql, (case["goalId"], case["goalId"], case["packetVersionId"])).fetchall()
    require(len(rows) == 1, "expected exactly one application for this campaign packet")
    return json.loads(rows[0][0])


def native_snapshot(app, case, documents, stage):
    require(app["status"] == ("sent" if stage == "cold" else stage), "unexpected application state")
    require(app["batchId"] is None, "expected individual approval")
    review = app["review"]
    wire = json.dumps(review, ensure_ascii=False, separators=(",", ":")).encode()
    require(digest(wire) == app["reviewDigest"], "invalid native review digest")
    for key in ("recipient", "subject", "body"):
        require(review[key] == case[key], "review differs from expected case")
    require(review["attachments"] == documents, "reviewed documents differ from originals")
    require(review["accountLabel"].casefold() == case["sender"].casefold(), "wrong reviewed sender")
    require(review["packetOperationId"] == case["packetVersionId"], "wrong packet")
    mail = review["campaignMail"]
    packet = mail["packet"]
    for owner, key in ((mail, "verificationId"), (mail, "sourceUrl"),
                       (packet, "campaignId"), (packet, "assessmentId"),
                       (packet["operation"], "packetVersionId")):
        require(owner[key] == case[key], "wrong official source or assessment")
    require(re.fullmatch(r"[a-f0-9]{64}", mail["evidenceDigest"]) and mail["excerpt"].strip()
            and re.fullmatch(r"[a-f0-9]{64}", packet["operation"]["reviewDigest"]),
            "missing publication or packet evidence")
    if "packetReviewDigest" in case:
        require(packet["operation"]["reviewDigest"] == case["packetReviewDigest"], "different saved packet review digest")
    if stage == "review":
        require(app["mandateId"] is None, "unexpected prior approval")
    else:
        require_uuid(app["mandateId"])
    if stage in ("review", "approved"):
        require(app["attemptId"] is None and app["receipt"] is None, "unexpected delivery")
    else:
        require_uuid(app["attemptId"])
        receipt = app["receipt"]
        require(isinstance(receipt, dict) and receipt["attemptId"] == app["attemptId"]
                and bool(receipt["providerRef"].strip()) and bool(receipt["settledAt"].strip()),
                "missing correlated provider acceptance")
    return {key: app[key] for key in ("id", "status", "reviewDigest", "mandateId", "attemptId", "receipt")}


def check_recipient(folder, case, documents, attempt, receiver_envelope=None):
    files = []
    for name in ("new", "cur"):
        directory = folder / name
        require(directory.is_dir() and not directory.is_symlink(), "dedicated recipient Maildir required")
        for file in directory.iterdir():
            files.append(file)
            require(len(files) <= 1, "multiple items in the dedicated recipient folder")
    require(len(files) == int(attempt is not None), "unexpected recipient count")
    if not files:
        require(receiver_envelope is None or not receiver_envelope.exists(), "unexpected prior receiver envelope")
        return None
    raw = read_bounded(files[0], MAX_MESSAGE)
    msg = BytesParser(policy=policy.default).parsebytes(raw)
    if receiver_envelope is not None:
        envelope = json.loads(read_bounded(receiver_envelope, 4096))
        require(envelope == {"boundary":"synthetic_gmail_api", "subject":"synthetic-subject",
                "sender":case["sender"], "attemptId":attempt, "sha256":digest(raw)}, "wrong authenticated receiver envelope")
    for header in ("To", "From", "Subject", "Message-ID", "Date"):
        require(len(msg.get_all(header, [])) == 1, "missing or duplicated message header")
    date = msg["Date"]
    require(not date.defects and date.datetime is not None and date.datetime.utcoffset() is not None, "invalid origination date")
    for header, key in (("To", "recipient"), ("From", "sender")):
        addresses = [addr.addr_spec.casefold() for addr in msg[header].addresses]
        require(addresses == [case[key].casefold()], "unexpected sender or recipient")
    require(not msg.get_all("Cc") and not msg.get_all("Bcc"), "unexpected additional recipient")
    require(str(msg["Message-ID"]) == f"<{attempt}@application.kareero.local>", "wrong message attempt")
    require(str(msg["Subject"]) == case["subject"] and msg.get_content_type() == "multipart/mixed",
            "unexpected message subject or MIME container")
    parts = list(msg.iter_parts())
    require(len(parts) == len(documents) + 1 and not any(p.defects for p in msg.walk()),
            "unexpected MIME structure")
    require(parts[0].get_content_type() == "text/plain" and parts[0].get_content_disposition() is None
            and parts[0].get_payload(decode=True) == case["body"].encode("utf-8"), "wrong received body")
    for part, expected in zip(parts[1:], documents, strict=True):
        require(not part.is_multipart() and part.get_content_disposition() == "attachment"
                and part.get_filename() == expected["name"] and part.get_content_type() == ATTACHMENT_TYPES.get(
                    Path(expected["name"]).suffix.lower()), "wrong received attachment or MIME type")
        data = part.get_payload(decode=True)
        require(isinstance(data, bytes) and len(data) == expected["bytes"]
                and digest(data) == expected["sha256"], "wrong received bytes")
    return digest(raw)


def capture(stage, case_path, database, maildir, evidence, originals=None, receiver_envelope=None, checking=lambda _: None):
    checking("resolved_case")
    case, docs, case_digest = expected_case(case_path, originals)
    checking("native_database")
    app = read_application(database, case)
    checking("native_review")
    native = native_snapshot(app, case, docs, stage)
    checking("recipient_mime")
    mail = check_recipient(maildir, case, docs, native["attemptId"], receiver_envelope)
    result = {"stage": stage, "caseDigest": case_digest, "application": native, "receivedMessageSha256": mail}
    index = STAGES.index(stage)
    if index:
        checking("prior_stage")
        previous = json.loads(read_bounded(evidence / (STAGES[index - 1] + ".json"), 4096))
        require(previous["stage"] == STAGES[index - 1] and previous["caseDigest"] == case_digest,
                "different case or previous stage")
        for field in ("id", "reviewDigest") + (("mandateId",) if index > 1 else ()):
            require(previous["application"][field] == native[field], "application changed after review")
        if stage == "cold":
            require(previous["application"] == native and previous["receivedMessageSha256"] == mail,
                    "restarted application or recipient evidence changed")
    checking("save_receipt")
    with (evidence / (stage + ".json")).open("x", encoding="utf-8") as output:
        json.dump(result, output, ensure_ascii=False)


def projected_checkpoint(value):
    if (isinstance(value, dict) and value.get("stage") in STAGES and value.get("comparison") in COMPARISONS
            and value.get("status") in ("started", "failed", "passed")):
        return {key: value[key] for key in ("stage", "comparison", "status")}
    return None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stage", choices=STAGES)
    for flag in ("case", "database", "maildir", "evidence"):
        parser.add_argument("--" + flag, type=Path, required=True)
    parser.add_argument("--originals", type=Path, help="directory containing the agreed original documents")
    parser.add_argument("--synthetic-receiver-envelope", type=Path, help="OAuth envelope produced by the isolated loopback receiver")
    args = parser.parse_args()
    comparison = "resolved_case"

    def record(name, status="started"):
        nonlocal comparison
        comparison = name
        temp = args.evidence / "mail-comparison.tmp"
        temp.write_text(json.dumps({"stage": args.stage, "comparison": name, "status": status}), encoding="utf-8")
        temp.replace(args.evidence / "mail-comparison.json")

    try:
        capture(args.stage, args.case, args.database, args.maildir, args.evidence, args.originals, args.synthetic_receiver_envelope, record)
    except (ValueError, KeyError, TypeError, AttributeError, OSError, sqlite3.Error):
        record(comparison, "failed")
        print(f"INCOMPLETE {args.stage} {comparison}", file=sys.stderr)
        return 1
    record(comparison, "passed")
    print(f"Evidence matched: {args.stage}.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
