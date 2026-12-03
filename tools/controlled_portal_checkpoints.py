"""Application-owned controlled portal. The listener authenticates callers before dispatch."""

import hashlib
import hmac
import re
import sqlite3
import uuid


_PATH = re.compile(r"/attempts/([^/]+)/portal/([^/]+)")
_HEX = re.compile(r"[0-9a-f]{64}")
_FIELDS = {"previewId", "payloadSha256"}


def _id(value):
    try:
        if not isinstance(value, str):
            return False
        parsed = uuid.UUID(value)
        return parsed.version == 4 and str(parsed) == value
    except ValueError:
        return False


def _digest(value):
    return isinstance(value, str) and _HEX.fullmatch(value) is not None


def initialize_portal(db: sqlite3.Connection):
    db.execute(
        """CREATE TABLE IF NOT EXISTS portal_challenges (
            attempt_id TEXT PRIMARY KEY NOT NULL,
            preview_id TEXT NOT NULL,
            payload_sha256 TEXT NOT NULL,
            verifier TEXT NOT NULL,
            state TEXT NOT NULL CHECK(state IN ('enrolled','humanStepRequired','ready'))
        ) STRICT"""
    )


def _load(db, attempt_id):
    return db.execute(
        """SELECT preview_id,payload_sha256,verifier,state
           FROM portal_challenges WHERE attempt_id=?""", (attempt_id,)
    ).fetchone()


def _status(attempt_id, row):
    return 200, {
        "attemptId": attempt_id,
        "previewId": row[0] if row else None,
        "payloadSha256": row[1] if row else None,
        "state": row[3] if row else "unregistered",
    }


def _failure(code, reason):
    return code, {"error": reason}


def _transition(db, attempt_id, body, operation):
    if db.in_transaction:
        return _failure(503, "portalUnavailable")
    try:
        db.execute("BEGIN IMMEDIATE")
        if operation == "enrollment":
            db.execute(
                """INSERT INTO portal_challenges VALUES(?,?,?,?,'enrolled')
                   ON CONFLICT(attempt_id) DO NOTHING""",
                (attempt_id, body["previewId"], body["payloadSha256"], body["verifier"]),
            )
        row = _load(db, attempt_id)
        if row is None:
            result = _failure(409, "credentialSetupRequired")
        elif row[0] != body["previewId"] or row[1] != body["payloadSha256"]:
            result = _failure(409, "approvalMismatch")
        elif operation == "enrollment" and not hmac.compare_digest(row[2], body["verifier"]):
            result = _failure(409, "credentialMismatch")
        elif operation == "verify" and not hmac.compare_digest(
            row[2], hashlib.sha256(bytes.fromhex(body["proof"])).hexdigest()
        ):
            result = _failure(403, "credentialMismatch")
        elif operation == "human" and row[3] == "enrolled":
            result = _failure(409, "credentialRequired")
        else:
            state = row[3]
            if operation == "verify" and state == "enrolled":
                state = "humanStepRequired"
            if operation == "human" and state == "humanStepRequired":
                state = "ready"
            if state != row[3]:
                db.execute("UPDATE portal_challenges SET state=? WHERE attempt_id=?", (state, attempt_id))
            result = _status(attempt_id, _load(db, attempt_id))
        db.commit()
        return result
    except sqlite3.Error:
        if db.in_transaction:
            db.rollback()
        return _failure(503, "portalUnavailable")


def handle_portal(db: sqlite3.Connection, method: str, path: str, body: dict) -> tuple[int, dict] | None:
    match = _PATH.fullmatch(path)
    if not match:
        return None
    attempt_id, operation = match.groups()
    methods = {"status": "GET", "enrollment": "PUT", "verify": "POST"}
    if operation not in methods:
        return _failure(404, "unknownPortalOperation")
    if method != methods[operation]:
        return _failure(405, "methodUnavailable")
    if not _id(attempt_id) or not isinstance(body, dict):
        return _failure(400, "invalidPortalRequest")
    if operation == "status":
        if body:
            return _failure(400, "invalidPortalRequest")
        try:
            return _status(attempt_id, _load(db, attempt_id))
        except sqlite3.Error:
            return _failure(503, "portalUnavailable")
    field = "verifier" if operation == "enrollment" else "proof"
    if (set(body) != _FIELDS | {field} or not _id(body["previewId"])
            or not _digest(body["payloadSha256"]) or not _digest(body[field])):
        return _failure(400, "invalidPortalRequest")
    return _transition(db, attempt_id, body, operation)


def complete_human_step(db: sqlite3.Connection, attempt_id: str, preview_id: str, payload_sha256: str):
    """Entry for the receiver operator's explicit action, outside its HTTP dispatcher."""
    if not _id(attempt_id) or not _id(preview_id) or not _digest(payload_sha256):
        return _failure(400, "invalidPortalRequest")
    return _transition(db, attempt_id, {"previewId": preview_id, "payloadSha256": payload_sha256}, "human")


def operator_main(argv=None):
    """Local operator surface. The application cannot access this command over HTTP."""
    import argparse
    from contextlib import closing
    from pathlib import Path

    parser = argparse.ArgumentParser(description="Review one human checkpoint at the owned controlled portal.")
    parser.add_argument("--state", required=True, type=Path, help="existing controlled receiver state directory")
    parser.add_argument("--attempt-id", required=True, help="approved attempt UUID")
    args = parser.parse_args(argv)
    if not _id(args.attempt_id):
        return 2
    db_file = args.state / "applications.sqlite3"
    if not db_file.is_file() or db_file.is_symlink() or args.state.is_symlink():
        return 2
    try:
        with closing(sqlite3.connect(db_file.resolve().as_uri() + "?mode=rw", uri=True)) as db:
            row = _load(db, args.attempt_id)
            if not row or not _id(row[0]) or not _digest(row[1]) or row[3] != "humanStepRequired":
                print("There is no human checkpoint awaiting this confirmation.")
                return 1
            print(f"Controlled portal attempt {args.attempt_id}\nApproved preview {row[0]}\nPayload SHA-256 {row[1]}")
            if input("Type confirm to complete the human checkpoint: ").strip() != "confirm":
                print("The checkpoint is still pending.")
                return 1
            code, result = complete_human_step(db, args.attempt_id, row[0], row[1])
            if code != 200 or result["state"] != "ready":
                return 1
            print("Human checkpoint completed. Return to the application review.")
            return 0
    except (OSError, EOFError, sqlite3.Error):
        print("The controlled portal checkpoint is unavailable.")
        return 1


if __name__ == "__main__":
    raise SystemExit(operator_main())
