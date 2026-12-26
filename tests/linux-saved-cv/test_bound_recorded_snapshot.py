"""Independent controls for publication and recorded recovery of the original."""

from copy import deepcopy
import unittest

import observe
from ordinary_publication_records import canonical
from test_bound_reservation import GENERATION, LOCK, ORIGINAL, SIBLING, digest, expected_commitment, identity


OPERATION = "campaign-confirmed-first"
ATTEMPT = "campaign-confirmed-attempt"
RESERVATION = {
    "request": {"operationId": OPERATION, "binding": ORIGINAL, "intent": {"action": "start"}},
    "attempt_id": ATTEMPT, "requested_configuration": "a" * 64, "store_witness": identity(9),
    "first_snapshot": True, "lock": LOCK, "passage_commitment": expected_commitment(),
}
WITNESS = {"device": 41, "inode": 503, "handle_type": 1, "handle": [3, 42, 0, 0]}
SNAPSHOT = {"device": 41, "inode": 504, "handle_type": 1, "handle": [4, 42, 0, 0]}
ANCHOR = ((1, GENERATION, 1, OPERATION),)
RESERVATION_DIGEST = digest(RESERVATION)
BINDING_DIGEST = digest(ORIGINAL)
SNAPSHOT_LEAF = "saved-cv-inspection.json"
WITNESS_LEAF = "saved-cv-inspection-admission"


def recorded_snapshot():
    attempt = {"operationId": OPERATION, "intent": {"action": "start"}, "id": ATTEMPT,
               "requestedConfiguration": "a" * 64, "stage": "admitted", "status": {"kind": "open"},
               "textEvidence": None, "pages": None, "coverageCommitment": None, "position": None,
               "positionRevision": 0, "checks": [], "findings": [], "settlementRevision": 0,
               "decisions": [], "reservationDigest": RESERVATION_DIGEST}
    return {"version": 2, "admissionWitness": identity(9),
            "records": [{"binding": ORIGINAL, "attempts": [attempt]}]}


def completed_row(snapshot, *, changes=None, phase=2):
    completed = {"witness": WITNESS, "snapshot": SNAPSHOT, "reservationDigest": RESERVATION_DIGEST,
                 "snapshotDigest": observe.digest(snapshot)}
    payload = {"generation": GENERATION, "reservation": RESERVATION, "legacy": None,
               "publicationCompletion": completed, **(changes or {})}
    return (1, OPERATION, ORIGINAL["fileVersionId"], ATTEMPT,
            canonical(payload).decode("utf-8"), digest(payload), phase)


class BoundRecordedControls(unittest.TestCase):
    def verify(self, raw=None, *, row=None, anchor=ANCHOR, objects=None, witness=None):
        from bound_recorded_snapshot import verify_recorded_snapshot

        if raw is None:
            raw = canonical(recorded_snapshot())
        return verify_recorded_snapshot(
            anchor, (completed_row(raw) if row is None else row,), raw,
            bytes.fromhex(identity(9).replace("-", "")) if witness is None else witness,
            {WITNESS_LEAF: WITNESS, SNAPSHOT_LEAF: SNAPSHOT} if objects is None else objects,
            generation=GENERATION, reservation=RESERVATION,
        )

    def test_exact_first_record_requires_real_completion_and_original_physical_objects(self):
        raw = canonical(recorded_snapshot())
        self.assertEqual(self.verify(raw), observe.digest(raw))
        for changed in (
                {WITNESS_LEAF: WITNESS}, {SNAPSHOT_LEAF: SNAPSHOT},
                {WITNESS_LEAF: WITNESS, SNAPSHOT_LEAF: {**SNAPSHOT, "inode": 505}},
                {WITNESS_LEAF: {**WITNESS, "handle": [99]}, SNAPSHOT_LEAF: SNAPSHOT},
                {WITNESS_LEAF: WITNESS, SNAPSHOT_LEAF: SNAPSHOT, "residual-temporary": SNAPSHOT}):
            with self.assertRaises(observe.Refusal):
                self.verify(objects=changed)
        completion = observe.closed_json(completed_row(raw)[4])["publicationCompletion"]
        for changed in (
                {"legacy": {}}, {"generation": identity(10)}, {"publicationCompletion": None},
                {"publicationCompletion": {**completion, "snapshot": WITNESS}},
                {"publicationCompletion": {**completion, "snapshotDigest": "0" * 64}},
                {"publicationCompletion": {**completion, "reservationDigest": "0" * 64}},
                {"publicationCompletion": {**completion, "unexpected": True}},
                {"reservation": {**RESERVATION, "lock": {**LOCK, "nonce": identity(11)}}},
                {"reservation": {**RESERVATION, "passage_commitment": {
                    **RESERVATION["passage_commitment"], "operation": identity(12)}}}):
            with self.assertRaises(observe.Refusal):
                self.verify(row=completed_row(raw, changes=changed))
        missing = {key: value for key, value in observe.closed_json(completed_row(raw)[4]).items()
                   if key != "publicationCompletion"}
        row = (*completed_row(raw)[:4], canonical(missing).decode(), digest(missing), 2)
        with self.assertRaises(observe.Refusal):
            self.verify(row=row)
        for phase in (0, 1, True):
            with self.assertRaises(observe.Refusal):
                self.verify(row=completed_row(raw, phase=phase))
        with self.assertRaises(observe.Refusal):
            self.verify(witness=bytes(16))
        with self.assertRaises(observe.Refusal):
            self.verify(anchor=((1, GENERATION, 1, "other-operation"),))

    def test_rehashed_altered_attempts_are_not_the_canonical_first_snapshot(self):
        for changed in (
                {"stage": "rendering"}, {"status": {"kind": "finished"}},
                {"reservationDigest": None}, {"reservationDigest": "f" * 64},
                {"positionRevision": True}, {"position": {"ordinal": 1}},
                {"settlementRevision": 1}, {"unknown": "extra"}):
            value = recorded_snapshot()
            value["records"][0]["attempts"][0].update(changed)
            with self.assertRaises(observe.Refusal):
                self.verify(canonical(value))
        for changed in (
                lambda value: value["records"][0]["attempts"][0].pop("reservationDigest"),
                lambda value: value["records"][0]["attempts"].append(value["records"][0]["attempts"][0]),
                lambda value: value["records"][0].update(binding=SIBLING),
                lambda value: value["records"].append(value["records"][0]),
                lambda value: value.update(admissionWitness=identity(42))):
            value = recorded_snapshot()
            changed(value)
            with self.assertRaises(observe.Refusal):
                self.verify(canonical(value))
        raw = canonical(recorded_snapshot())
        for changed in (canonical(dict(reversed(tuple(recorded_snapshot().items())))),
                        raw + b"\n", raw.replace(b'"stage":"admitted"', b'"stage":"admitted","stage":"admitted"')):
            with self.assertRaises(observe.Refusal):
                self.verify(changed)

    def test_publication_requires_two_original_readers_and_single_durable_winner(self):
        from bound_recorded_snapshot import verify_publication_trace

        publisher, contender = (701, 6510), (702, 6511)
        actors = {"publisher": publisher, "contender": contender}

        def proof(step, process, **state):
            return {"step": step, "process": process, "bindingDigest": BINDING_DIGEST,
                    "reservationDigest": RESERVATION_DIGEST, **state}

        events = (
            proof("publication-current", publisher),
            proof("publication-current", contender),
            proof("publication-held", publisher, held=True, phase=0),
            {"step": "publication-refused", "process": contender, "ledgerUnchanged": True},
            proof("publication-fenced", publisher, held=True, phase=1),
            proof("publication-witnessed", publisher, held=True, phase=1, witness=True),
            proof("publication-claimed", publisher, held=True, phase=2, witness=True),
            proof("publication-completed", publisher, held=True, phase=2, witness=True, snapshot=True,
                  pairedRename=True, completion=True),
            proof("publication-before-reply", publisher, released=True, completion=True),
        )
        campaign = {"process": publisher, "group": publisher[0], "status": 0, "retired": True,
                    "answer": proof("publication-answered", publisher)}
        panta = {**campaign, "status": -9, "answer": None}

        def verify(route, trace, exit_proof, **kwargs):
            return verify_publication_trace(
                route, kwargs.get("actors", actors), tuple(
                    {**item, "observed_ns": index + 10} for index, item in enumerate(trace)),
                exit_proof, binding_digest=BINDING_DIGEST, reservation_digest=RESERVATION_DIGEST,
                deadline_ns=kwargs.get("deadline", 30),
            )

        self.assertIsNone(verify("campaign", events, campaign))
        self.assertIsNone(verify("panta", events, panta))
        for index, changes in (
                (1, {"process": publisher}), (1, {"reservationDigest": "1" * 64}),
                (2, {"held": False}), (3, {"ledgerUnchanged": False}),
                (4, {"phase": 2}), (5, {"witness": False}), (6, {"phase": 1}),
                (7, {"pairedRename": False}), (7, {"completion": False}), (8, {"released": False})):
            changed = list(events)
            changed[index] = {**changed[index], **changes}
            with self.assertRaises(observe.Refusal):
                verify("campaign", changed, campaign)
        for changed in (events[:4] + events[5:], (*events[:7], events[8], events[7]), (*events, events[-1])):
            with self.assertRaises(observe.Refusal):
                verify("campaign", changed, campaign)
        for route, outcome in (("campaign", panta), ("panta", campaign), ("panta", {**panta, "status": -15}),
                               ("panta", {**panta, "group": contender[0]}),
                               ("panta", {**panta, "retired": False})):
            with self.assertRaises(observe.Refusal):
                verify(route, events, outcome)
        with self.assertRaises(observe.Refusal):
            verify("campaign", events, campaign, actors={**actors, "extra": (703, 6512)})
        with self.assertRaises(observe.Refusal):
            verify("campaign", events, campaign, deadline=17)

    def test_cold_history_and_receipt_recover_the_same_original_before_and_after_draft_changes(self):
        from bound_recorded_snapshot import verify_recorded_reads

        response = {"state": "recorded", "binding": ORIGINAL}

        def sample(process, draft, **changes):
            return {"process": process, "retired": True, "unchanged": True, "draft": draft,
                    "entries": (("history", response), ("receipt", response)),
                    "reservationDigest": RESERVATION_DIGEST, **changes}

        before, after = sample((801, 6700), identity(71)), sample((802, 6701), identity(73))
        verify = lambda first, second: verify_recorded_reads(
            (first, second), binding=ORIGINAL, reservation_digest=RESERVATION_DIGEST,
            draft_before=identity(71), draft_after=identity(73),
        )
        self.assertEqual(verify(before, after), 4)
        for changes in (
                {"process": before["process"]}, {"retired": False}, {"unchanged": False},
                {"draft": before["draft"]}, {"reservationDigest": "0" * 64},
                {"entries": (("receipt", response), ("history", response))},
                {"entries": (("history", response), ("receipt", {**response, "binding": SIBLING}))},
                {"entries": (("history", response), ("receipt", {**response, "attempt": ATTEMPT}))},
                {"entries": (("history", response), ("receipt", {**response, "state": "reserved"}))}):
            with self.assertRaises(observe.Refusal):
                verify(before, {**after, **changes})


def draft_history(route):
    """Make six linked ordinary revision rows and both staged writer snapshots."""
    from io import BytesIO
    from zipfile import ZipFile

    import published_save_records as saved

    def raw(value):
        return canonical(value).decode()

    def docx(words):
        body = "".join(
            f'<w:p><w:pPr><w:pStyle w:val="{style}"/></w:pPr><w:r><w:t>{word}</w:t></w:r></w:p>'
            for word, style in zip(words, ("Title", *("Normal",) * 4), strict=True)
        )
        output = BytesIO()
        with ZipFile(output, "w") as archive:
            for name in ("[Content_Types].xml", "_rels/.rels", "word/styles.xml", "word/_rels/document.xml.rels"):
                archive.writestr(name, "<synthetic/>")
            archive.writestr("word/document.xml", '<w:document xmlns:w="http://schemas.openxmlformats.org/'
                             'wordprocessingml/2006/main"><w:body>' + body + '<w:sectPr/></w:body></w:document>')
        return output.getvalue()

    documents = (docx(saved.REVERSED), docx(saved.WORDS))
    goal, draft = identity(80), identity(81)
    route_key = "campaignId" if route == "campaign" else "pantaContextId"
    context = {route_key: identity(82), "assessmentId": identity(83),
               "selection": {"goalId": goal, "vacancyId": "2" * 64, "postingIndex": 0, "revision": "3" * 64}}
    scope = {"context": context, "publication": {"title": saved.WORDS[0]}}
    facts = [{"id": identity(90 + index), "revision": identity(100 + index), "contribution": words}
             for index, words in enumerate(("\n".join(saved.WORDS[1:3]), *saved.WORDS[3:]))]
    order = [{key: fact[key] for key in ("id", "revision")} for fact in facts]
    before = {"cv_drafts": [], "cv_draft_revisions": [], "cv_order_saves": [],
              "material_reviews": [], "cv_draft_file_claims": []}
    prior = None
    snapshots = []
    for ordinal in range(1, 7):
        operation = identity(110 + ordinal)
        selected = facts if ordinal % 2 else facts[::-1]
        arrangement = order if ordinal % 2 else order[::-1]
        words = saved.WORDS if ordinal % 2 else saved.REVERSED
        provenance = [{"kind": "opportunity"}]
        for fact in selected:
            provenance.extend([{"kind": "fact", "id": fact["id"], "revision": fact["revision"]}]
                              * len(fact["contribution"].splitlines()))
        value = {"request": {"operationId": operation, **context, "kind": "cv", "language": "en", "facts": selected},
                 "eligibility": {}, "source": {}, "facts": selected,
                 "paragraphs": [{"text": word, "provenance": source}
                                for word, source in zip(words, provenance, strict=True)]}
        document = documents[ordinal % 2]
        document_digest = observe.digest(document)
        review_digest = digest([value, document_digest])
        key = {"operationId": operation, "reviewDigest": review_digest}
        revision = {"operation": key, "parent": prior, "ordinal": ordinal, "author": "Local editor",
                    "savedAt": f"2027-01-15T08:00:0{ordinal}Z", "order": arrangement}
        stage_rows = before["cv_order_saves"]
        committed_rows = stage_rows
        if prior is not None:
            request = identity(120 + ordinal)
            command = {"binding": {"scope": scope, "draftId": draft}, "requestId": request, "parent": prior,
                       "order": arrangement, "intent": {"kind": "reorder"}}
            entry = (ordinal - 1, request, draft, digest(command), raw(command))
            stage_rows = [*stage_rows, (*entry, raw({"state": "pending"}))]
            committed_rows = [*committed_rows, (*entry, raw({"state": "committed", "revision": revision}))]
        staged = {**before, "cv_order_saves": stage_rows}
        claims = before["cv_draft_file_claims"]
        if ordinal <= 4:
            claims = [*claims, (operation, draft, review_digest)]
        after = {**staged, "cv_drafts": [(draft, "a" * 64, "b" * 64, raw(scope), identity(111), operation)],
                 "cv_draft_revisions": [*before["cv_draft_revisions"], (operation, draft, ordinal, raw(revision))],
                 "material_reviews": [*before["material_reviews"], (operation, goal, review_digest, digest(value),
                                     identity(130 + ordinal), raw(value), document, document_digest, int(ordinal <= 4))],
                 "cv_order_saves": committed_rows, "cv_draft_file_claims": claims}
        snapshots.append((staged, after))
        prior, before = key, after
    return snapshots[3][1], tuple(snapshots[4:]), observe.digest(documents[1])


class BoundDraftControls(unittest.TestCase):
    def test_two_draft_updates_keep_the_immutable_prefix_and_original_word_bytes(self):
        from bound_recorded_snapshot import verify_draft_updates

        for route in ("campaign", "panta"):
            before, steps, original_digest = draft_history(route)
            self.assertEqual(verify_draft_updates(before, steps, original_digest, route),
                             (identity(115), identity(116)))
            for index, table in ((0, "cv_draft_file_claims"), (1, "material_reviews"),
                                 (1, "cv_draft_revisions"), (1, "cv_order_saves"), (1, "cv_drafts")):
                crossed = deepcopy(steps)
                staged, after = crossed[index]
                if table == "cv_draft_file_claims":
                    after[table].append((identity(115), identity(81), "f" * 64))
                elif table == "cv_drafts":
                    after[table] = before[table]
                else:
                    after[table][0] = after[table][-1]
                with self.subTest(route=route, table=table), self.assertRaises(observe.Refusal):
                    verify_draft_updates(before, crossed, original_digest, route)
            with self.assertRaises(observe.Refusal):
                verify_draft_updates(before, (steps[1], steps[0]), original_digest, route)
            with self.assertRaises(observe.Refusal):
                verify_draft_updates(before, steps[:1], original_digest, route)
            with self.assertRaises(observe.Refusal):
                verify_draft_updates(before, steps, "0" * 64, route)
            staged, committed = deepcopy(steps[0])
            pending = staged["cv_order_saves"][-1]
            staged["cv_order_saves"][-1] = (*pending[:-1], committed["cv_order_saves"][-1][-1])
            with self.assertRaises(observe.Refusal):
                verify_draft_updates(before, ((staged, committed), steps[1]), original_digest, route)
