"""Publish only validated fixed outcomes, counts and build identities."""

import json
from pathlib import Path
import re
import sys

from case_results import CASES as PARENT_CASES
from visit_progress import STEPS as VISIT_STEPS, last_progress


ORIGINAL_SCHEMA = "linux-saved-cv-v1"
PUBLICATION_SCHEMA = "linux-saved-cv-v2"
NATIVE_CHOICE_SCHEMA = "linux-saved-cv-v3"
PUBLISHED_SAVE_SCHEMA = "linux-saved-cv-v4"
INSPECTION_SCHEMA = "linux-saved-cv-v5"
RESERVATION_SCHEMA = "linux-saved-cv-v6"
LATER_SAVE_SCHEMA = "linux-saved-cv-v7"
REORDER_SCHEMA = "linux-saved-cv-v8"
SCHEMA = "linux-saved-cv-v9"
EARLIER_WRITER_COMMIT = "a94770b7ea8e0e1994f4d01eca7ed70844a256c6"
EARLIER_WRITER_TREE = "a3259ae9e5f50d68934a3ebd3f39544027ae86fc"
REPORT_BYTES = 4096
# Publication requires this exact v9 schedule even if supplied an older
# progress reader that would otherwise accept its own shorter sequence.
EXPECTED_VISIT_STEPS = tuple((phase, ordinal) for phase, count in (
    ("parent", 8), ("ordinary", 59), ("native-choice", 3), ("published-save", 4),
    ("inspection", 4), ("first-reservation", 4), ("later-word-save", 8),
    ("reorder", 12), ("interrupted-reservation", 8), ("final-verification", 1),
) for ordinal in range(1, count + 1))
PUBLICATION_EXPECTED = {
    "ordinaryCases": 59, "ordinaryActors": 122, "ordinaryColdReads": 59,
    "ordinaryInterruptions": 42, "ordinaryColdConfirmed": 9,
    "ordinaryMoves": 21, "ordinarySyncBoundaries": 269,
}
NATIVE_CHOICE_EXPECTED = {
    "nativeChoiceCases": 3, "nativeChoiceActors": 4, "nativePreparations": 3,
    "nativeDeclines": 1, "nativeCompetitionRefusals": 1,
    "nativePublications": 1, "nativeColdConfirmed": 1,
}
PUBLISHED_SAVE_EXPECTED = {
    "publishedSaveCases": 2, "publishedSaveActors": 8, "publishedSavePreparations": 2,
    "publishedSavePublications": 2, "publishedSavePublicationColdReads": 2,
    "publishedSaveIssues": 2, "publishedSaveColdReads": 2,
    "publishedSaveQualifiedClaims": 6, "publishedSaveOrdinaryClaims": 2,
}
INSPECTION_EXPECTED = {
    "inspectionCases": 2, "inspectionActors": 4, "inspectionPreparations": 6,
    "inspectionCancellations": 2, "inspectionWithdrawals": 2, "inspectionStaleRefusals": 4,
    "inspectionGenerations": 2, "inspectionSuppressedReplies": 1, "inspectionReplayRefusals": 1,
    "inspectionSettledPrepareRefusals": 2, "inspectionColdActors": 2,
    "inspectionInitialChecks": 2, "inspectionHistoricalChecks": 6, "inspectionUnwitnessedRefusals": 4,
}
RESERVATION_EXPECTED = {
    "reservationCases": 4, "reservationActors": 16, "reservationWriterActors": 6,
    "reservationWriterBaselines": 2, "reservationWriterFirstRefusals": 2,
    "reservationWriterGuardFirstBlocks": 2, "reservationWriterAfterRelease": 2,
    "reservationPeerRefusals": 2, "reservationConfirmed": 2, "reservationColdReads": 4,
    "reservationEmptyReads": 4,
    "reservationOriginalLockChecks": 4, "reservationUnpublishedRows": 2,
    "reservationPassageConfirmations": 4, "reservationPassageReopens": 2,
    "reservationPassageColdReads": 4,
}
LATER_SAVE_EXPECTED = {
    "laterSaveCases": 8, "laterSaveWriterActors": 12, "laterSaveColdActors": 24,
    "laterSaveReservationActors": 28, "laterSavePreparations": 12,
    "laterSaveDraftBaselines": 2, "laterSavePublishedBaselines": 2,
    "laterSaveWriterFirstMaterialsRefusals": 2, "laterSaveWriterFirstOwnerRefusals": 2,
    "laterSaveGuardFirstDraftBlocks": 2, "laterSaveGuardFirstFallbackBlocks": 2,
    "laterSaveDraftClaims": 6, "laterSavePublishedClaims": 6,
    "laterSaveAfterRelease": 4, "laterSavePeerRefusals": 4,
    "laterSaveColdReads": 24, "laterSaveEmptyReads": 8, "laterSaveReservationColdReads": 8,
    "laterSaveUnpublishedRows": 4, "laterSaveOriginalLockChecks": 8,
}
# The observer owns its activity counters. Publication independently pins the
# required aggregate across two writers, two sources and three orders.
REORDER_EXPECTED = {
    "reorderCases": 12, "reorderWriterActors": 12, "reorderInspectionActors": 32,
    "reorderEarlierWriters": 6, "reorderCurrentWriters": 6,
    "reorderStages": 12, "reorderCommittedEdits": 12, "reorderBaselines": 4,
    "reorderWriterFirstRefusals": 4, "reorderGuardFirstSchemaBlocks": 4, "reorderAfterRelease": 4,
    "reorderEmptyReads": 16, "reorderReservedReads": 8, "reorderUnpublishedRows": 4, "reorderLockChecks": 28,
}
INTERRUPTED_EXPECTED = {
    "interruptedReservationCases": 8, "interruptedReservationActors": 24,
    "interruptedReservationColdReads": 16, "interruptedReservationBeforeCommit": 2,
    "interruptedReservationAfterCommit": 2, "interruptedReservationBeforeReply": 2,
    "interruptedReservationForceLoss": 2, "interruptedReservationUnconfirmed": 4,
    "interruptedReservationReserved": 12,
}
GUARD_FIRST_SEQUENCE_REFUSALS = frozenset(
    "RESERVATION_SEQUENCE_" + boundary for boundary in (
        "CHOICE_CONFIRMATION", "CHOICE_CORRECTION", "CHOICE_COMPLETION",
        "WINNER_REOPEN", "WINNER_PROPOSAL", "WINNER_COMMITMENT", "WINNER_REPLY", "WINNER_COMPLETION",
        "COMPETITOR_REFUSAL", "COMPETITOR_COMPLETION",
        "WRITER_READY", "WRITER_STORE_OPEN", "WRITER_STORE_BEGIN", "WRITER_BLOCKED",
        "WRITER_RESUME_STORE_OPEN", "WRITER_RESUME_STORE_BEGIN", "WRITER_COMPLETION",
        "COLD_FIRST_READ", "COLD_FIRST_COMPLETION", "COLD_SECOND_READ", "COLD_SECOND_COMPLETION",
    )
)
RESERVATION_REFUSALS = {"RESERVATION_ACTOR", "RESERVATION_SEQUENCE", "RESERVATION_RECORDS",
                        "RESERVATION_COUNTS", "RESERVATION_LOCK"}
RESERVATION_PROCESS_REFUSALS = frozenset(
    f"RESERVATION_PROCESS_{role}_{boundary}_{failure}"
    for role in ("CHOICE", "WINNER", "COMPETITOR", "WRITER", "COLD")
    for boundary in ("STARTUP", "READY", "CHECKPOINT", "COMPLETION")
    for failure in ("DEADLINE", "EOF", "OUTPUT", "IDENTITY", "HARNESS")
)
INSPECTION_REFUSALS = {"INSPECTION_ACTOR", "INSPECTION_SEQUENCE", "INSPECTION_RECORDS", "INSPECTION_COUNTS"}
PUBLISHED_SAVE_REFUSALS = {"PUBLISHED_SAVE_ACTOR", "PUBLISHED_SAVE_SEQUENCE", "PUBLISHED_SAVE_RECORDS",
                           "PUBLISHED_SAVE_COUNTS"}
PUBLICATION_REFUSALS = {
    "ORDINARY_GATE", "ORDINARY_ACTOR", "ORDINARY_SEQUENCE", "ORDINARY_RECORDS", "ORDINARY_MOVE",
    "ORDINARY_CATALOGUE", "ORDINARY_STATE", "ORDINARY_RETIREMENT", "ORDINARY_COUNTS",
}
REFUSALS = {
    "NONE", "ISOLATION", "IMAGE", "PARENT", "ACTOR", "SEQUENCE", "DISK", "COUNTS", "LIMIT", "INCOMPLETE",
    "CANDIDATE", "CONTROLS", "BUILD", "ARTIFACT", "STAGE", "CREDENTIALS", "NSS", "NATIVE_HANDLES",
    "OBSERVATION", "CLEANUP", "REPORT",
    "NAMESPACE_CREATE", "NAMESPACE_ENTRY", "STAGED_SCOPE", "RUNTIME_LAYOUT", "MOUNT_RUNTIME",
    "MOUNT_PROC", "MOUNT_PRIVATE", "DEVICE_SETUP", "ACCOUNT_SETUP", "PRIVILEGE_DROP",
    "LIMIT_SETUP", "FIXED_CHROOT", "FIXED_SETPRIV", "FIXED_ENV", "FIXED_PYTHON",
    "ACCOUNT_BOOTSTRAP", "NATIVE_IMPORT", "OBSERVER_IMPORT",
    "PYTHON_START", "NATIVE_EXEC", "OBSERVER_EXEC", "RUNTIME_ACCESS", "RUNTIME_MISSING",
    "NATIVE_NAMESPACES", "NATIVE_MOUNTS", "NATIVE_NETWORK", "NATIVE_PATHS", "NSS_CONFIGURATION",
    "OBSERVER_CREDENTIALS", "OBSERVER_PATHS", "OBSERVER_ACCOUNT", "OBSERVER_NETWORK",
    "OBSERVER_EMPTY", "OBSERVER_NAMESPACES",
}
CASE_NAMES = {"SETUP", "COMPLETE", *(case.rsplit("::", 1)[1] for case in PARENT_CASES)}
COUNTS = (
    "parents", "actors", "successfulWorkspaces", "controlledClaims",
    "ordinaryClaims", "interruptionWorkspaces", "coldReads",
)
IDENTITY = {"schema", "outcome", "case", "refusal", "executableSha256"}
WRITER_FIELDS = ("earlierWriterSha256", "currentWriterSha256")
PUBLICATION_COUNTS = (*COUNTS, *PUBLICATION_EXPECTED)
NATIVE_CHOICE_COUNTS = (*PUBLICATION_COUNTS, *NATIVE_CHOICE_EXPECTED)
PUBLISHED_SAVE_COUNTS = (*NATIVE_CHOICE_COUNTS, *PUBLISHED_SAVE_EXPECTED)
INSPECTION_COUNTS = (*PUBLISHED_SAVE_COUNTS, *INSPECTION_EXPECTED)
RESERVATION_COUNTS = (*INSPECTION_COUNTS, *RESERVATION_EXPECTED)
LATER_SAVE_COUNTS = (*RESERVATION_COUNTS, *LATER_SAVE_EXPECTED)
REORDER_COUNTS = (*LATER_SAVE_COUNTS, *REORDER_EXPECTED)
CURRENT_COUNTS = (*REORDER_COUNTS, *INTERRUPTED_EXPECTED)
SCHEMA_COUNTS = {
    ORIGINAL_SCHEMA: COUNTS,
    PUBLICATION_SCHEMA: PUBLICATION_COUNTS,
    NATIVE_CHOICE_SCHEMA: NATIVE_CHOICE_COUNTS,
    PUBLISHED_SAVE_SCHEMA: PUBLISHED_SAVE_COUNTS,
    INSPECTION_SCHEMA: INSPECTION_COUNTS,
    RESERVATION_SCHEMA: RESERVATION_COUNTS,
    LATER_SAVE_SCHEMA: LATER_SAVE_COUNTS,
    REORDER_SCHEMA: REORDER_COUNTS,
    SCHEMA: CURRENT_COUNTS,
}


def unique_fields(pairs):
    obj = {}
    for key, value in pairs:
        if key in obj:
            raise ValueError("duplicate observation field")
        obj[key] = value
    return obj


def digest(value, digits):
    if isinstance(value, str) and len(value) == digits and re.fullmatch(r"[0-9a-f]+", value):
        return value
    return None


def fallback(phase, executable):
    return {
        "schema": SCHEMA, "outcome": "INCOMPLETE", "case": "SETUP",
        "refusal": phase if phase in REFUSALS - {"NONE"} else "REPORT",
        "executableSha256": executable, **dict.fromkeys(WRITER_FIELDS, ""), **dict.fromkeys(CURRENT_COUNTS, 0),
    }


def observed(path: Path, executable):
    with path.open("rb") as file:
        data = file.read(REPORT_BYTES + 1)
    if len(data) > REPORT_BYTES:
        raise ValueError("excessive observation report")
    result = json.loads(data, object_pairs_hook=unique_fields)
    schema = result.get("schema") if isinstance(result, dict) else None
    if not isinstance(schema, str) or schema not in SCHEMA_COUNTS:
        raise ValueError("unrecognized observation schema")
    counts = SCHEMA_COUNTS[schema]
    current = schema == SCHEMA
    reorder = current or schema == REORDER_SCHEMA
    later_save = reorder or schema == LATER_SAVE_SCHEMA
    reservation = later_save or schema == RESERVATION_SCHEMA
    inspection = reservation or schema == INSPECTION_SCHEMA
    published_save = inspection or schema == PUBLISHED_SAVE_SCHEMA
    native_choice = published_save or schema == NATIVE_CHOICE_SCHEMA
    publication = native_choice or schema == PUBLICATION_SCHEMA
    cases = CASE_NAMES | {"ORDINARY_PUBLICATION"} if publication else CASE_NAMES
    refusals = REFUSALS | PUBLICATION_REFUSALS if publication else REFUSALS
    if published_save:
        cases = cases | {"PUBLISHED_SAVE"}
        refusals = refusals | PUBLISHED_SAVE_REFUSALS
    if inspection:
        cases = cases | {"INSPECTION"}
        refusals = refusals | INSPECTION_REFUSALS
    if reservation:
        cases = cases | {"FIRST_RESERVATION"}
        refusals = refusals | RESERVATION_REFUSALS
    if later_save:
        cases = cases | {"LATER_WORD_SAVE"}
    identity = IDENTITY
    if current:
        cases = cases | {"INTERRUPTED_RESERVATION"}
        if result["case"] == "FIRST_RESERVATION" and result["outcome"] == "INCOMPLETE":
            refusals = refusals | RESERVATION_PROCESS_REFUSALS | GUARD_FIRST_SEQUENCE_REFUSALS
    if reorder:
        cases = cases | {"REORDER"}
        identity = identity | set(WRITER_FIELDS)
    if (
        set(result) != identity | set(counts)
        or result["executableSha256"] != executable or executable is None
        or result["case"] not in cases or result["refusal"] not in refusals
        or any(type(result[key]) is not int or not 0 <= result[key] <= 10000 for key in counts)
    ):
        raise ValueError("unexpected observation report")
    if reorder:
        writers = tuple(result[key] for key in WRITER_FIELDS)
        unqualified = (writers == ("", "") and result["outcome"] == "INCOMPLETE"
                       and result["case"] == "SETUP" and not any(result[key] for key in counts))
        if not digest(executable, 64) or (not unqualified and (
                not all(digest(writer, 64) for writer in writers) or len({executable, *writers}) != 3)):
            raise ValueError("invalid reorder writer identities")
    if result["outcome"] == "PASS":
        expected = {
            "parents": 8, "actors": 107, "coldReads": 51,
            "successfulWorkspaces": 2, "controlledClaims": 6,
            "ordinaryClaims": 2, "interruptionWorkspaces": 12,
        }
        if publication:
            expected.update(PUBLICATION_EXPECTED)
        if native_choice:
            expected.update(NATIVE_CHOICE_EXPECTED)
        if published_save:
            expected.update(PUBLISHED_SAVE_EXPECTED)
        if inspection:
            expected.update(INSPECTION_EXPECTED)
        if reservation:
            # Each order and writer route needs its own positively settled original.
            multiple = 16 if current else 12 if reorder else 6 if later_save else 2
            expected.update({key: count * multiple for key, count in PUBLISHED_SAVE_EXPECTED.items()})
            expected.update({key: count * multiple for key, count in INSPECTION_EXPECTED.items()})
            expected.update(RESERVATION_EXPECTED)
        if later_save:
            expected.update(LATER_SAVE_EXPECTED)
        if reorder:
            expected.update(REORDER_EXPECTED)
        if current:
            expected.update(INTERRUPTED_EXPECTED)
        if (
            result["case"] != "COMPLETE" or result["refusal"] != "NONE"
            or any(result[k] != expected[k] for k in expected)
        ):
            raise ValueError("incomplete independent observations")
    elif result["outcome"] != "INCOMPLETE" or result["refusal"] == "NONE":
        raise ValueError("unrecognized observation outcome")
    return result


def primary_result(raw, executable, phase, status, writers, instrumentation):
    result = fallback(phase, executable)
    if phase == "OBSERVATION":
        try:
            result = observed(Path(raw), executable)
            if result["schema"] != SCHEMA:
                raise ValueError("historical observation cannot qualify this build")
            reported = tuple(result[key] for key in WRITER_FIELDS)
            if reported != ("", "") and reported != writers:
                raise ValueError("reorder writer images do not match the supervised build")
            if result["refusal"] in RESERVATION_PROCESS_REFUSALS and status != "1":
                raise ValueError("reservation process refusal has no matching observer exit")
            if result["refusal"] in GUARD_FIRST_SEQUENCE_REFUSALS and status != "1":
                result["refusal"] = "RESERVATION_SEQUENCE"
            if result["outcome"] == "PASS":
                if not instrumentation:
                    raise ValueError("reorder instrumentation is unavailable")
                if status != "0":
                    result = fallback("INCOMPLETE", executable)
        except (ValueError, KeyError, TypeError, OSError, RecursionError):
            result = fallback("REPORT", executable)
    return result


def supervised_result(result, executable, phase, trace, cleanup):
    # The progress stream is a diagnostic only, never actor evidence. It may
    # exist only once the observer could have started in the private scope.
    last = last_progress(Path(trace), executable) if trace is not None and phase in (
        "OBSERVATION", "LIMIT", "REPORT", "OBSERVER_EXEC", "PRIVILEGE_DROP") else None
    if result["refusal"] in RESERVATION_PROCESS_REFUSALS and (
            last is None or last[0] != "first-reservation"):
        result = fallback("REPORT", executable)
    if cleanup not in ("confirmed", "unconfirmed"):
        cleanup = "unconfirmed"
    if result["refusal"] in GUARD_FIRST_SEQUENCE_REFUSALS and (
            phase != "OBSERVATION" or last != ("first-reservation", 2) or cleanup != "confirmed"):
        result = {**result, "refusal": "RESERVATION_SEQUENCE"}
    if result["outcome"] == "PASS":
        if VISIT_STEPS != EXPECTED_VISIT_STEPS or last != EXPECTED_VISIT_STEPS[-1]:
            result = fallback("REPORT", executable)
        elif cleanup != "confirmed":
            result = fallback("CLEANUP", executable)
        else:
            return result
    # No provisional counter from any interrupted visit qualifies a case.
    # Keep the primary closed refusal separately from namespace/log retirement.
    return {**fallback("REPORT", executable), "refusal": result["refusal"], "cleanup": cleanup,
            "progress": None if last is None else {"phase": last[0], "ordinal": last[1]}}


def main():
    if len(sys.argv) != 12:
        return 2
    raw, candidate, tree, executable, phase, status, trace, cleanup, earlier, current, instrumentation = sys.argv[1:]
    executable = digest(executable, 64)
    candidate = digest(candidate, 40)
    tree = digest(tree, 40)
    writers = digest(earlier, 64), digest(current, 64)
    instrumentation = digest(instrumentation, 64)
    result = primary_result(raw, executable, phase, status, writers, instrumentation)
    if result["outcome"] == "PASS" and (candidate is None or tree is None):
        result = fallback("CANDIDATE", executable)
    result = supervised_result(result, executable, phase, trace if candidate and tree else None, cleanup)
    result.update(workflow="Checks", candidate=candidate, tree=tree)
    if result["outcome"] == "PASS":
        result.update(earlierWriterCommit=EARLIER_WRITER_COMMIT, earlierWriterTree=EARLIER_WRITER_TREE,
                      instrumentationSha256=instrumentation)
    print(json.dumps(result, sort_keys=True, separators=(",", ":")))
    return 0 if result["outcome"] == "PASS" else 1


if __name__ == "__main__":
    raise SystemExit(main())
