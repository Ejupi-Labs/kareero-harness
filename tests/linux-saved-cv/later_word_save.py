"""Independent later Word Saves against the actual earlier inspection original."""

from contextlib import ExitStack

import first_reservation as first
import observe
import ordinary_publication as publication
import ordinary_publication_records as records
import published_save_records as saved

COUNTS = {
    'laterSaveCases': 8, 'laterSaveWriterActors': 12, 'laterSaveColdActors': 24,
    'laterSaveReservationActors': 28, 'laterSavePreparations': 12,
    'laterSaveDraftBaselines': 2, 'laterSavePublishedBaselines': 2,
    'laterSaveWriterFirstMaterialsRefusals': 2, 'laterSaveWriterFirstOwnerRefusals': 2,
    'laterSaveGuardFirstDraftBlocks': 2, 'laterSaveGuardFirstFallbackBlocks': 2,
    'laterSaveDraftClaims': 6, 'laterSavePublishedClaims': 6,
    'laterSaveAfterRelease': 4, 'laterSavePeerRefusals': 4,
    'laterSaveColdReads': 24, 'laterSaveEmptyReads': 8, 'laterSaveReservationColdReads': 8,
    'laterSaveUnpublishedRows': 4, 'laterSaveOriginalLockChecks': 8,
}
ORIGINAL = first.ORIGINAL
DOCUMENTS = observe.DOCUMENTS


def require(condition, category='RESERVATION_RECORDS'):
    observe.require(condition, category)


class FileWriterActor(first.WriterActor):
    actor_counter = 'laterSaveWriterActors'

    def __init__(self, run, case, requested, order):
        require(requested in ('draft-file', 'published-file') and order in ('baseline', 'writer-first', 'guard-first', 'cold'))
        super().__init__(run, case, 'baseline' if order == 'cold' else order)
        self.requested = requested
        self.environment['KAREERO_INSPECTION_WRITER_CASE'] = requested
        self.environment['KAREERO_INSPECTION_WRITER_ORDER'] = order
        if order == 'cold':
            self.actor_counter = 'laterSaveColdActors'

    def prepared(self):
        self.reply()
        fields = self.nonempty().split(' ')
        require(len(fields) == 4 and fields[:2] == ['WRITER', 'PREPARED'] and observe.canonical_uuid(fields[2])
                and observe.DIGEST.fullmatch(fields[3]), 'RESERVATION_SEQUENCE')
        self.attest()
        return fields[2:]

    def begin(self, actual, *, blocked=False):
        require(actual in ({'direct-draft'} if self.requested == 'draft-file' else {'published-owner', 'published-fallback'}),
                'RESERVATION_SEQUENCE')
        self.reply()
        self.marker('WRITER ROUTE ' + actual)
        if actual != 'published-owner':
            self.marker('WRITER BEFORE store-open')
            self.marker('WRITER BEFORE store-begin')
            if blocked:
                self.marker('WRITER BLOCKED StoreUnavailable')
                self.attest()
                return
            self.marker('WRITER HELD store-begin')
        require(not blocked, 'RESERVATION_SEQUENCE')
        self.marker('WRITER BEFORE draft-file-begin')
        self.marker('WRITER HELD draft-file-begin')

    def saved(self):
        fields = self.nonempty().split(' ')
        require(len(fields) == 3 and fields[:2] == ['WRITER', 'SAVED'] and observe.DIGEST.fullmatch(fields[2]),
                'RESERVATION_SEQUENCE')
        self.finish()
        return fields[2]

    def cold(self, digest):
        self.reply()
        self.marker('WRITER COLD ' + digest)
        self.attest()


class ReservationActor(first.ReservationActor):
    actor_counter = 'laterSaveReservationActors'


def permit_retry(error, actual, entered_begin, unchanged):
    require(error == 'StoreUnavailable' and actual in ('direct-draft', 'published-fallback')
            and entered_begin is True and unchanged is True, 'RESERVATION_SEQUENCE')


def by_key(rows):
    result = {row[0]: row for row in rows}
    require(len(result) == len(rows))
    return result


def append_only(before, after):
    require(len(after) == len(before) + 1 and set(before) <= set(after))
    [new] = set(after) - set(before)
    return new


def verify_file_claim(prepared, current, old_documents, documents, old_origins, origins, draft, operation):
    require(set(prepared) == set(current))
    require(all(prepared[name] == current[name] for name in prepared if name not in ('material_reviews', 'cv_draft_file_claims')))
    old_reviews, reviews = by_key(prepared['material_reviews']), by_key(current['material_reviews'])
    require(set(old_reviews) == set(reviews) and operation in old_reviews)
    pending = old_reviews[operation]
    require(pending[-1] == 0 and reviews[operation] == pending[:-1] + (1,)
            and all(reviews[key] == row for key, row in old_reviews.items() if key != operation))
    require(append_only(prepared['cv_draft_file_claims'], current['cv_draft_file_claims']) == (operation, draft, pending[2]))
    require(documents[:-1] == old_documents and len(documents) == len(old_documents) + 1)
    doc = documents[-1]
    require((doc.operation, doc.token, doc.digest, doc.content) == (operation, pending[4], pending[7], pending[6]))
    require(all(observe.canonical_uuid(value) for value in (doc.operation, doc.token, doc.version))
            and all(doc.operation != old.operation and doc.token != old.token and doc.version != old.version for old in old_documents)
            and doc.filename == 'CV variant.docx' and doc.format == 'docx' and doc.interpretation == 'document'
            and doc.parent is None and 0 < doc.size <= 512 * 1024 and len(doc.content) == doc.size
            and observe.digest(doc.content) == doc.digest)
    duplicate = next((old.version for old in old_documents if old.content == doc.content), None)
    require(doc.duplicate_of == duplicate)
    require(append_only(old_origins, origins) == (doc.version, 'generated', operation, pending[2]))
    return doc


def verify_certificate_append(before, after, operation, actual):
    require(actual in ('direct-draft', 'published-owner', 'published-fallback'))
    expected = set(before) | ({operation} if actual == 'published-owner' else set())
    require(set(after) == expected and all(after[key] == old for key, old in before.items()))
    if actual == 'published-owner':
        require(after[operation]['binding']['claim']['review']['operationId'] == operation
                and after[operation]['file']['operation'] == operation)


def verify_preparation(before, prepared, operation, input_digest, route, *, sample='short'):
    saved.sample_facts(sample)
    require(sample == 'short' or route == 'campaign')
    require(set(before) == set(prepared) and before['cv_draft_file_claims'] == prepared['cv_draft_file_claims'])
    [prior_draft] = before['cv_drafts']
    [next_draft] = prepared['cv_drafts']
    draft, _, _, scope_raw, root, prior_operation = prior_draft
    require(next_draft == prior_draft[:-1] + (operation,) and observe.canonical_uuid(operation)
            and operation != prior_operation and operation != root)
    scope = observe.closed_json(scope_raw)
    revisions = by_key(before['cv_draft_revisions'])
    old_operation, _, ordinal, prior_raw = revisions[prior_operation]
    revision_row = append_only(before['cv_draft_revisions'], prepared['cv_draft_revisions'])
    require(revision_row[:3] == (operation, draft, ordinal + 1))
    prior, revision = observe.closed_json(prior_raw), observe.closed_json(revision_row[3])
    require(set(revision) == {'operation', 'parent', 'ordinal', 'author', 'savedAt', 'order'}
            and revision['parent'] == prior['operation'] and revision['ordinal'] == ordinal + 1
            and revision['order'] == prior['order'][::-1] and revision['author'] == prior['author'])
    review = append_only(before['material_reviews'], prepared['material_reviews'])
    old_review = by_key(before['material_reviews'])[old_operation]
    key, goal, review_digest, raw_digest, token, raw, content, digest, attempted = review
    require((key, goal, attempted) == (operation, old_review[1], 0) and observe.canonical_uuid(token)
            and all(token != row[4] and key != row[0] for row in before['material_reviews'])
            and observe.digest(raw.encode()) == raw_digest and observe.digest(content) == digest)
    value = observe.closed_json(raw)
    require(observe.digest(records.canonical([value, digest])) == review_digest
            and revision['operation'] == {'operationId': operation, 'reviewDigest': review_digest})
    earlier = observe.closed_json(old_review[5])
    require(set(value) == set(earlier) == {'request', 'eligibility', 'source', 'facts', 'paragraphs'}
            and value['eligibility'] == earlier['eligibility'] and value['source'] == earlier['source']
            and value['facts'] == earlier['facts'][::-1])
    require(value['request'] == {**earlier['request'], 'operationId': operation, 'facts': earlier['request']['facts'][::-1]})
    expected_context = 'campaignId' if route == 'campaign' else 'pantaContextId'
    require(value['request'][expected_context] == scope['context'][expected_context]
            and value['request']['selection'] == scope['context']['selection'])
    require(tuple(fact['contribution'] for fact in value['facts']) ==
            saved.sample_facts(sample, reverse=(ordinal + 1) % 2 == 0))
    words = saved.sample_words(sample, reverse=(ordinal + 1) % 2 == 0)
    require(tuple(paragraph['text'] for paragraph in value['paragraphs']) == words)
    provenance = [{'kind': 'opportunity'}]
    for fact in value['facts']:
        provenance.extend([{'kind': 'fact', 'id': fact['id'], 'revision': fact['revision']}] * len(fact['contribution'].splitlines()))
    require([paragraph['provenance'] for paragraph in value['paragraphs']] == provenance)
    saved.docx_words(content, words)
    order = append_only(before['cv_order_saves'], prepared['cv_order_saves'])
    admission, request_id, request_draft, payload, request_raw, outcome = order
    require(admission == ordinal and request_draft == draft and observe.canonical_uuid(request_id)
            and observe.digest(request_raw.encode()) == payload)
    require(observe.closed_json(request_raw) == {'binding': {'scope': scope, 'draftId': draft}, 'requestId': request_id,
            'parent': prior['operation'], 'order': revision['order'], 'intent': {'kind': 'reorder'}}
            and observe.closed_json(outcome) == {'state': 'committed', 'revision': revision})
    require(observe.digest(records.canonical({'scope': scope, 'draftId': draft, 'revision': revision['operation']})) == input_digest)
    return draft


def documents_on_disk(case):
    with observe.reader(case.root / DOCUMENTS, 0x4b444f43) as db:
        saved.exact_schema(db, 2, saved.DOCUMENTS_SCHEMA)
        documents = [observe.Document(*row) for row in observe.rows(db, 'SELECT * FROM document_versions ORDER BY rowid', 6)]
        origins = observe.rows(db, 'SELECT * FROM document_origins ORDER BY review_operation', 6)
        return documents, origins


def certificates(case, inventory, count):
    workspace = records.decode(case.read(publication.SETTLED, records.MAX_MATERIAL_RECORD), records.MAX_MATERIAL_RECORD)['workspace']
    return saved.certificates(inventory, lambda leaf: case.read(leaf, records.MAX_MATERIAL_RECORD), workspace,
                              expected_operations=count)


def with_new_operation(before):
    """The one new subdirectory adds its parent link on the original filesystem."""
    directory = before[publication.MATERIALS]
    require(directory.directory)
    return {**before, publication.MATERIALS: directory._replace(links=directory.links + 1)}


def verify_completed(case, before, prepared_rows, old_documents, old_origins, old_certificates, draft, operation, actual, digest, route):
    current = case.snapshot()
    directory = publication.MATERIALS + '/' + operation
    extra = (directory, *(directory + '/' + phase for phase in observe.PHASES)) if actual == 'published-owner' else ()
    first.unchanged_files(with_new_operation(before) if extra else before, current,
                          changed=(ORIGINAL, DOCUMENTS), added=extra)
    require(current[ORIGINAL] != before[ORIGINAL] and current[DOCUMENTS] != before[DOCUMENTS])
    materials = first.materials_rows(case)
    documents, origins = documents_on_disk(case)
    doc = verify_file_claim(prepared_rows, materials, old_documents, documents, old_origins, origins, draft, operation)
    proofs = certificates(case, current, len(old_certificates) + (actual == 'published-owner'))
    verify_certificate_append(old_certificates, proofs, operation, actual)
    scope_raw = materials['cv_drafts'][0][3]
    scope = observe.closed_json(scope_raw)
    revisions = [observe.closed_json(row[3]) for row in sorted(materials['cv_draft_revisions'], key=lambda row: row[2])]
    review = by_key(materials['material_reviews'])[operation]
    receipt = {'binding': {'scope': scope, 'draftId': draft}, 'revision': revisions[-1]['operation'],
               'document': doc.receipt(), 'origin': {'kind': 'generated', 'review': revisions[-1]['operation']}}
    require(observe.digest(records.canonical(receipt)) == digest)
    if actual == 'published-owner':
        proof = proofs[operation]
        observe.verify_claim_binding(proof['binding']['claim'], operation, draft, scope_raw, review, doc)
        require(proof['file']['document'] == doc.receipt()
                and proof['file']['savedLineage'] == observe.digest(records.canonical(saved.saved_lineage(scope, draft, revisions,
                                                                                len(revisions) - 1, doc, route))))
    return current, materials


def require_parent_holds(actor, case, inventory, access):
    for leaf in (publication.CONFIG, publication.DATA):
        first.require_actor_inode(actor, case, leaf, inventory[leaf], flock=True, access=access)


def watch_events(movement, case, allowed, evidence_watch=None, *, created_directory=None):
    watch_by_leaf = {}
    folder = None
    created = False
    for leaf, masks in allowed.items():
        parent, name = leaf.rsplit('/', 1)
        key = (movement.add(case.root / parent, publication.WATCH_MASK | publication.IN_MODIFY |
                            publication.IN_CLOSE_WRITE), name.encode())
        watch_by_leaf[key] = masks
        if leaf == created_directory:
            folder = key
    evidence = []
    for watch, mask, cookie, leaf in movement.drain():
        if watch == evidence_watch:
            evidence.append((mask, cookie, leaf))
        else:
            require(cookie == 0 and mask in watch_by_leaf.get((watch, leaf), ()))
            if (watch, leaf) == folder:
                if mask == publication.IN_CREATE | publication.IN_ISDIR:
                    require(not created)
                    created = True
                else:
                    require(created)
    require(created_directory is None or created)
    if evidence_watch is not None:
        for phase in observe.PHASES:
            name = phase.encode()
            pending = name + b'.pending'
            require(evidence and evidence.pop(0) == (publication.IN_CREATE, 0, pending))
            modified = False
            while evidence and evidence[0][0] in (publication.IN_MODIFY, publication.IN_ATTRIB):
                mask, cookie, leaf = evidence.pop(0)
                require(cookie == 0 and leaf == pending)
                modified |= mask == publication.IN_MODIFY
            require(modified and evidence and evidence.pop(0) == (publication.IN_CLOSE_WRITE, 0, pending))
            require(len(evidence) >= 2)
            departure, arrival = evidence.pop(0), evidence.pop(0)
            require(departure[0] == publication.IN_MOVED_FROM and departure[1] > 0 and departure[2] == pending
                    and arrival == (publication.IN_MOVED_TO, departure[1], name))
        require(not evidence)


def source_events(route, phase='whole'):
    return first.writer_source_closes(route, phase)


def preparation_events(route):
    return {ORIGINAL: first.WRITES, ORIGINAL + '-journal': first.SIDECAR, **source_events(route)}


def save_events(route, phase='whole'):
    return {ORIGINAL: first.WRITES, ORIGINAL + '-journal': first.SIDECAR, **source_events(route, phase), DOCUMENTS: first.WRITES,
            DOCUMENTS + '-journal': first.SIDECAR}


def prepare(run, case, movement, writer, inventory, route, proof_count, *, sample='short'):
    saved.sample_facts(sample)
    require(sample == 'short' or route == 'campaign')
    before_materials = first.materials_rows(case)
    old_documents, old_origins = documents_on_disk(case)
    old_proofs = certificates(case, inventory, proof_count)
    movement.watch_passive(case.root, inventory)
    operation, input_digest = writer.prepared()
    current = case.snapshot()
    first.unchanged_files(inventory, current, changed=(ORIGINAL,))
    require(current[ORIGINAL] != inventory[ORIGINAL])
    watch_events(movement, case, preparation_events(route))
    prepared = first.materials_rows(case)
    draft = verify_preparation(before_materials, prepared, operation, input_digest, route, sample=sample)
    require(documents_on_disk(case) == (old_documents, old_origins)
            and certificates(case, current, proof_count) == old_proofs)
    run.report['laterSavePreparations'] += 1
    return current, prepared, old_documents, old_origins, old_proofs, draft, operation


def save_completion(run, case, movement, writer, prepared, actual, route, *, after_held=False):
    before, rows, docs, origins, proofs, draft, operation = prepared
    evidence_watch = None
    if actual == 'published-owner':
        writer.marker('WRITER EVIDENCE DIRECTORY')
        writer.attest()
        require_parent_holds(writer, case, before, 'WRITE')
        first.require_actor_inode(writer, case, ORIGINAL, before[ORIGINAL])
        directory = publication.MATERIALS + '/' + operation
        held = case.snapshot()
        first.unchanged_files(with_new_operation(before), held, added=(directory,))
        require(held[directory].directory and not observe.direct(held, directory))
        watch_events(movement, case, {directory: {publication.IN_CREATE | publication.IN_ISDIR,
                                                  publication.IN_ATTRIB | publication.IN_ISDIR},
                                      ORIGINAL: first.CLOSE, **source_events(route, 'after-held' if after_held else 'whole')},
                     created_directory=directory)
        evidence_watch = movement.add(case.root / directory, publication.WATCH_MASK | publication.IN_MODIFY |
                                      publication.IN_CLOSE_WRITE)
        movement.quiet()
        writer.reply()
    digest = writer.saved()
    # The source stores may close with a write-capable descriptor without
    # changing bytes. Every actual SQL and provenance change is checked below.
    watch_events(movement, case, save_events(route, 'after-held' if after_held else 'whole'), evidence_watch)
    result, final_rows = verify_completed(case, before, rows, docs, origins, proofs, draft, operation, actual, digest, route)
    run.report['laterSavePublishedClaims' if actual == 'published-owner' else 'laterSaveDraftClaims'] += 1
    return result, final_rows, digest


def cold_save(run, case, route, requested, final, digest):
    for _ in range(2):
        with publication.Movement(case.root / publication.DATA) as movement, FileWriterActor(run, case, requested, 'cold') as reader:
            movement.watch_passive(case.root, final)
            reader.cold(digest)
            case.unchanged(final)
            movement.quiet()
            reader.reply()
            reader.finish()
            movement.quiet()
        run.no_actors()
        case.unchanged(final)
        run.report['laterSaveColdReads'] += 1


def ordinary_route(requested):
    return 'direct-draft' if requested == 'draft-file' else 'published-owner'


def baseline(run, case, route, requested, initial):
    actual = ordinary_route(requested)
    with publication.Movement(case.root / publication.DATA) as movement, FileWriterActor(run, case, requested, 'baseline') as writer:
        prepared = prepare(run, case, movement, writer, initial, route, 3)
        writer.begin(actual)
        final, rows, digest = save_completion(run, case, movement, writer, prepared, actual, route)
    run.no_actors()
    run.report['laterSaveDraftBaselines' if requested == 'draft-file' else 'laterSavePublishedBaselines'] += 1
    cold_save(run, case, route, requested, final, digest)
    return final, rows


def read_reservation(run, case, final, generation, rows, chosen=None, proof=None, reservation=None):
    mode = 'cold' if chosen is not None else first.empty_reader_mode(final)
    for _ in range(2):
        with publication.Movement(case.root / publication.DATA) as movement, ReservationActor(run, case, mode) as reader:
            movement.watch_passive(case.root, final)
            reader.reply()
            if chosen is None:
                reader.paused('reservation-' + mode)
            else:
                reader.payload('reservation-cold', observe.digest(records.canonical(chosen)), proof)
            case.unchanged(final)
            movement.quiet()
            reader.finish()
            movement.quiet()
        run.no_actors()
        case.unchanged(final)
        require(first.ledger(case, final, generation, chosen, proof) == reservation and first.materials_rows(case) == rows)
        run.report['laterSaveEmptyReads' if chosen is None else 'laterSaveReservationColdReads'] += 1


def settle(run, case, final):
    run.report['laterSaveCases'] += 1
    case.last = final
    run.retained[case.root.name] = final


def writer_first(run, case, route, requested, journey):
    initial, _, original, generation = first.prepared_original(run, case, route, journey)
    base, _ = baseline(run, case, route, requested, initial)
    actual = ordinary_route(requested)
    count = 3 + (requested == 'published-file')
    with publication.Movement(case.root / publication.DATA) as movement, FileWriterActor(run, case, requested, 'writer-first') as writer:
        prepared = prepare(run, case, movement, writer, base, route, count)
        held, rows, docs, origins, _, _, _ = prepared
        writer.begin(actual)
        writer.attest()
        first.require_actor_inode(writer, case, ORIGINAL, held[ORIGINAL])
        if actual == 'published-owner':
            require_parent_holds(writer, case, held, 'WRITE')
        case.unchanged(held)
        watch_events(movement, case, source_events(route, 'before-held'))
        with ReservationActor(run, case, 'refuse') as contender:
            contender.reply()
            if actual == 'direct-draft':
                contender.materials('REFUSED')
            contender.paused('reservation-refused')
            # The published winner owns the native parent locks before the
            # contender can reach Materials. Only the direct route establishes
            # that the actual contender reached Materials BEGIN and refused.
            first.require_actor_inode(writer, case, ORIGINAL, held[ORIGINAL])
            if actual == 'published-owner':
                require_parent_holds(writer, case, held, 'WRITE')
            refused = case.snapshot()
            first.unchanged_files(held, refused, added=(first.LOCK,) if actual == 'direct-draft' else ())
            require(first.ledger(case, refused, generation) is None and first.materials_rows(case) == rows
                    and documents_on_disk(case) == (docs, origins))
            contender.finish()
            case.unchanged(refused)
        watch_events(movement, case, {ORIGINAL: first.CLOSE, first.LOCK: first.LOCK_CREATION} if actual == 'direct-draft' else {})
        run.report['laterSaveWriterFirstMaterialsRefusals' if actual == 'direct-draft' else 'laterSaveWriterFirstOwnerRefusals'] += 1
        writer.reply()
        final, final_rows, digest = save_completion(run, case, movement, writer,
                                                     (refused, *prepared[1:]), actual, route, after_held=True)
    run.no_actors()
    require(first.ledger(case, final, generation) is None)
    cold_save(run, case, route, requested, final, digest)
    read_reservation(run, case, final, generation, final_rows)
    settle(run, case, final)


def guard_first(run, case, route, requested, journey):
    initial, _, original, generation = first.prepared_original(run, case, route, journey)
    report = run.report
    digest_binding = observe.digest(records.canonical(original))
    actual = ordinary_route(requested)
    blocked_route = 'direct-draft' if requested == 'draft-file' else 'published-fallback'
    with publication.Movement(case.root / publication.DATA) as movement, FileWriterActor(run, case, requested, 'guard-first') as writer:
        prepared = prepare(run, case, movement, writer, initial, route, 3)
        before, rows, docs, origins, _, _, _ = prepared
        with ExitStack() as actors:
            if route == 'campaign':
                winner = actors.enter_context(ReservationActor(run, case, 'reserve'))
                loser = actors.enter_context(ReservationActor(run, case, 'race-lose'))
            else:
                loser = actors.enter_context(ReservationActor(run, case, 'race-lose'))
                winner = actors.enter_context(ReservationActor(run, case, 'reserve'))
            winner.reply()
            winner.materials('HELD')
            proof = winner.payload('reservation-before-commit', digest_binding)
            held = case.snapshot()
            first.unchanged_files(before, held, added=(first.LOCK, first.JOURNAL))
            require(first.ledger(case, held, generation) is None and first.materials_rows(case) == rows
                    and documents_on_disk(case) == (docs, origins))
            require_parent_holds(winner, case, held, 'READ')
            first.require_actor_inode(winner, case, ORIGINAL, held[ORIGINAL])
            first.require_actor_inode(winner, case, first.LOCK, held[first.LOCK], flock=True)
            first.require_actor_inode(winner, case, first.LEDGER, held[first.LEDGER])
            report['laterSaveOriginalLockChecks'] += 1
            watch_events(movement, case, {ORIGINAL: first.CLOSE, first.LEDGER: first.CLOSE,
                                         first.JOURNAL: first.SIDECAR, first.LOCK: first.LOCK_CREATION})
            loser.reply()
            loser.paused('reservation-refused')
            first.require_actor_inode(winner, case, ORIGINAL, held[ORIGINAL])
            first.require_actor_inode(winner, case, first.LOCK, held[first.LOCK], flock=True)
            case.unchanged(held)
            loser.finish()
            case.unchanged(held)
            movement.quiet()
            report['laterSavePeerRefusals'] += 1
            writer.begin(blocked_route, blocked=True)
            case.unchanged(held)
            # Validate the original pager lock rather than inferring it from
            # the earlier owner hold or from the actor's refusal alone.
            require_parent_holds(winner, case, held, 'READ')
            first.require_actor_inode(winner, case, ORIGINAL, held[ORIGINAL])
            first.require_actor_inode(winner, case, first.LEDGER, held[first.LEDGER])
            require(first.ledger(case, held, generation) is None and first.materials_rows(case) == rows
                    and documents_on_disk(case) == (docs, origins))
            watch_events(movement, case, {ORIGINAL: first.CLOSE, **source_events(route)})
            permit_retry('StoreUnavailable', blocked_route, True, True)
            report['laterSaveGuardFirstDraftBlocks' if requested == 'draft-file' else 'laterSaveGuardFirstFallbackBlocks'] += 1
            winner.reply()
            winner.payload('reservation-after-commit', digest_binding, proof)
            committed = case.snapshot()
            first.unchanged_files(before, committed, changed=(first.LEDGER,), added=(first.LOCK,))
            require(committed[first.LOCK] == held[first.LOCK] and committed[first.LEDGER] != before[first.LEDGER])
            require_parent_holds(winner, case, committed, 'READ')
            first.require_actor_inode(winner, case, ORIGINAL, committed[ORIGINAL])
            first.require_actor_inode(winner, case, first.LOCK, committed[first.LOCK], flock=True)
            require(first.reserved_owner(case.root / first.LEDGER, committed[first.LEDGER]) is None, 'RESERVATION_LOCK')
            reservation = first.ledger(case, committed, generation, original, proof)
            require(first.materials_rows(case) == rows and documents_on_disk(case) == (docs, origins))
            report['laterSaveOriginalLockChecks'] += 1
            watch_events(movement, case, {first.LEDGER: first.WRITES, first.JOURNAL: first.SIDECAR})
            winner.reply()
            winner.paused('reservation-confirmed', digest_binding)
            require(first.reserved_owner(case.root / ORIGINAL, committed[ORIGINAL]) is None, 'RESERVATION_LOCK')
            case.unchanged(committed)
            require(first.ledger(case, committed, generation, original, proof) == reservation)
            winner.finish()
            case.unchanged(committed)
            watch_events(movement, case, {ORIGINAL: first.CLOSE, first.LEDGER: first.CLOSE,
                                         first.LOCK: first.CLOSE, first.JOURNAL: first.SIDECAR})
            report['laterSaveUnpublishedRows'] += 1
        writer.begin(actual)  # deliberate second Save; a published owner is available only now
        final, final_rows, digest = save_completion(run, case, movement, writer,
                                                     (committed, *prepared[1:]), actual, route)
    run.no_actors()
    report['laterSaveAfterRelease'] += 1
    require(first.ledger(case, final, generation, original, proof) == reservation)
    cold_save(run, case, route, requested, final, digest)
    read_reservation(run, case, final, generation, final_rows, original, proof, reservation)
    settle(run, case, final)
