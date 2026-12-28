"""Independent closed-record checks for actual Saves on an ordinary published root."""

import io
import zipfile
import xml.etree.ElementTree as ET

import observe
import ordinary_publication as publication
import ordinary_publication_records as records


WORDS = ('Synthetic warehouse role', 'Counted test cartons.', 'Recorded the total.',
         'Printed destination labels.', 'Checked package weights.')
REVERSED = (WORDS[0], WORDS[4], WORDS[3], WORDS[1], WORDS[2])
COMMON_NEW = {'campaigns.sqlite3', 'career-profile.sqlite3', 'career-documents.sqlite3', 'goal-vacancies.sqlite3',
              'goals.sqlite3', 'test-receipts.json'}
PENDING = 'pending-panta-sources-v2.sqlite3'
MATERIALS_SCHEMA = {
    'material_reviews': publication.DATABASE_SCHEMA,
    'cv_drafts': 'CREATE TABLE cv_drafts(id TEXT PRIMARY KEY NOT NULL,context_key TEXT NOT NULL,scope_key TEXT NOT NULL UNIQUE,scope TEXT NOT NULL,root TEXT NOT NULL,head TEXT NOT NULL) STRICT',
    'cv_drafts_by_context': 'CREATE INDEX cv_drafts_by_context ON cv_drafts(context_key)',
    'cv_draft_revisions': 'CREATE TABLE cv_draft_revisions(operation TEXT PRIMARY KEY NOT NULL,draft TEXT NOT NULL,ordinal INTEGER NOT NULL CHECK(ordinal>0),record TEXT NOT NULL,UNIQUE(draft,ordinal)) STRICT',
    'cv_order_saves': 'CREATE TABLE cv_order_saves(admission INTEGER PRIMARY KEY,request TEXT NOT NULL UNIQUE,draft TEXT NOT NULL,payload_digest TEXT NOT NULL,record TEXT NOT NULL,outcome TEXT NOT NULL) STRICT',
    'cv_order_saves_by_draft': 'CREATE INDEX cv_order_saves_by_draft ON cv_order_saves(draft,admission)',
    'cv_draft_file_claims': 'CREATE TABLE cv_draft_file_claims(operation TEXT PRIMARY KEY NOT NULL,draft TEXT NOT NULL,review_digest TEXT NOT NULL) STRICT',
}
DOCUMENTS_SCHEMA = {
    'document_versions': 'CREATE TABLE document_versions(operation TEXT PRIMARY KEY NOT NULL,token TEXT NOT NULL,version_id TEXT NOT NULL UNIQUE,filename TEXT NOT NULL,format TEXT NOT NULL,interpretation TEXT NOT NULL,digest TEXT NOT NULL,byte_length INTEGER NOT NULL,bytes BLOB NOT NULL,duplicate_of TEXT,parent_version_id TEXT) STRICT',
    'document_origins': "CREATE TABLE document_origins(version_id TEXT PRIMARY KEY NOT NULL,kind TEXT NOT NULL CHECK(kind IN ('provided','generated')),review_operation TEXT,review_digest TEXT,CHECK((kind='provided' AND review_operation IS NULL AND review_digest IS NULL) OR (kind='generated' AND review_operation IS NOT NULL AND review_digest IS NOT NULL))) STRICT",
}


def require(condition):
    observe.require(condition, 'PUBLISHED_SAVE_RECORDS')


def sample_facts(sample, *, reverse=False):
    require(type(sample) is str and sample in ('short', 'multipage') and type(reverse) is bool)
    if sample == 'short':
        facts = ('Counted test cartons.\nRecorded the total.', 'Printed destination labels.', 'Checked package weights.')
    else:
        facts = tuple('\n'.join(
            f'I checked café deliveries for team {team} on shift {shift}. I logged the carton totals and marked fragile stock. I handed the signed inventory to the next supervisor.'
            for shift in range(1, 11)) for team in range(1, 4))
    return facts[::-1] if reverse else facts


def sample_words(sample, *, reverse=False):
    return (WORDS[0], *(line for fact in sample_facts(sample, reverse=reverse) for line in fact.split('\n')))


def canonical_fields(value, fields):
    require(type(value) is dict and set(value) == set(fields))
    return {key: value[key] for key in fields}


def certificates(inventory, read, workspace, *, expected_operations=3):
    origin_raw = read(publication.SETTLED)
    origin = records.decode(origin_raw, records.MAX_MATERIAL_RECORD)
    require(origin['workspace'] == workspace and origin['phase']['phase'] == 'origin_settled')
    require(origin['phase']['store'] == records.witness(inventory[observe.MATERIALS]))
    control = records.witness(inventory[publication.MATERIALS], True)
    require(origin['control'] == control and origin['witness'] == records.witness(inventory[publication.SETTLED]))
    operations = observe.direct(inventory, publication.MATERIALS) - set(observe.ORIGIN)
    require(len(operations) == expected_operations and all(observe.canonical_uuid(op) for op in operations))
    pending = {}
    for operation in operations:
        directory = publication.MATERIALS + '/' + operation
        require(observe.direct(inventory, directory) == set(observe.PHASES))
        current = None
        for phase in observe.PHASES:
            leaf = directory + '/' + phase
            raw = read(leaf)
            record = records.decode(raw, records.MAX_MATERIAL_RECORD)
            predecessor = record['predecessor']
            require(observe.DIGEST.fullmatch(predecessor) and (current is None or predecessor == current))
            if current is None:
                first = predecessor
                binding = record['phase']['binding']
                claim = canonical_fields(binding['claim'], ('goal', 'draft', 'review', 'frozenSource', 'importToken', 'content', 'bytes'))
                claim['review'] = canonical_fields(claim['review'], ('operationId', 'reviewDigest'))
                require(claim['review']['operationId'] == operation and all(observe.canonical_uuid(claim[key]) for key in ('goal', 'draft'))
                        and all(observe.DIGEST.fullmatch(value) for value in (claim['review']['reviewDigest'], claim['frozenSource'], claim['importToken'], claim['content']))
                        and type(claim['bytes']) is int and 0 < claim['bytes'] <= 512 * 1024)
                binding = {'store': records.witness(inventory[observe.MATERIALS]),
                           'directory': records.witness(inventory[directory], True), 'claim': claim}
            outcome = {'phase': 'export_' + phase.removesuffix('.json'), 'binding': binding}
            if phase == 'completed.json':
                file = canonical_fields(record['phase']['file'], ('operation', 'document', 'savedLineage'))
                require(file['operation'] == operation and observe.DIGEST.fullmatch(file['savedLineage']))
                outcome['file'] = file
            expected = {'version': 1, 'purpose': records.MATERIAL_PURPOSE, 'workspace': workspace,
                        'control': control, 'witness': records.witness(inventory[leaf]),
                        'predecessor': predecessor, 'phase': outcome}
            require(raw == records.canonical(expected))
            current = observe.digest(raw)
        require(first not in pending)
        pending[first] = (operation, current, outcome)
    head = observe.digest(origin_raw)
    result = {}
    while head in pending:
        operation, head, outcome = pending.pop(head)
        require(operation not in result)
        result[operation] = outcome
    require(not pending and len(result) == expected_operations)
    return result


def exact_schema(db, version, expected):
    require(db.execute('PRAGMA user_version').fetchone() == (version,))
    require(db.execute('PRAGMA integrity_check(1)').fetchone() == ('ok',))
    actual = observe.rows(db, 'SELECT name,sql FROM sqlite_schema WHERE sql IS NOT NULL', len(expected))
    require(dict(actual) == expected and len(actual) == len(expected))


def docx_words(content, expected):
    namespace = '{http://schemas.openxmlformats.org/wordprocessingml/2006/main}'
    with zipfile.ZipFile(io.BytesIO(content)) as archive:
        entries = archive.infolist()
        require([entry.filename for entry in entries] == ['[Content_Types].xml', '_rels/.rels', 'word/styles.xml',
                'word/_rels/document.xml.rels', 'word/document.xml'])
        require(all(entry.compress_type == zipfile.ZIP_STORED and 0 < entry.file_size <= 512 * 1024 for entry in entries))
        root = ET.fromstring(archive.read('word/document.xml'))
    body = root.find(namespace + 'body')
    require(root.tag == namespace + 'document' and body is not None and len(body) == len(expected) + 1)
    require([item.tag for item in body] == [namespace + 'p'] * len(expected) + [namespace + 'sectPr'])
    for index, (paragraph, words) in enumerate(zip(body, expected)):
        require([node.tag for node in paragraph] == [namespace + 'pPr', namespace + 'r'])
        style = paragraph.find(namespace + 'pPr/' + namespace + 'pStyle')
        text = list(paragraph.iter(namespace + 't'))
        require(style is not None and style.get(namespace + 'val') == ('Title' if index == 0 else 'Normal')
                and len(text) == 1 and text[0].text == words and len(text[0]) == 0)


def saved_lineage(scope, draft, revisions, index, document, route):
    context = scope['context']
    selection = context['selection']
    source = scope['publication']
    key = revisions[index]['operation']
    route_key = 'campaignId' if route == 'campaign' else 'pantaContextId'
    observation = {**canonical_fields(source['identity'], ('authority', 'tenant', 'postingId')),
                   **{field: source[field] for field in ('verificationId', 'responseSha256', 'contentSha256', 'textSha256')}}
    return {'opportunity': {'goalId': selection['goalId'], 'context': {'kind': route, route_key: context[route_key]},
                            'assessmentId': context['assessmentId'], 'vacancyId': selection['vacancyId'],
                            'postingIndex': selection['postingIndex'], 'selectionRevision': selection['revision'],
                            'observation': observation}, 'review': key, 'generatedOrigin': key,
            'fileVersionId': document.version, 'filename': document.filename, 'format': 'docx', 'interpretation': 'document',
            'byteLength': document.size, 'contentDigest': document.digest,
            'lineage': {'kind': 'draft', 'claimId': key['operationId'], 'draftId': draft, 'root': revisions[0]['operation'],
                        'revisionId': key['operationId'], 'parentRevisionId': revisions[index - 1]['operation']['operationId'] if index else None,
                        'exportedReview': key}}


def check_source(root, scope, route):
    context, source = scope['context'], scope['publication']
    identity = source['identity']
    goal = context['selection']['goalId']
    expected = ('greenhouse', 'synthetic', '42') if route == 'campaign' else ('lever', 'fixture', '3e4be417-5d1b-4797-a7fe-48ef6c20f5aa')
    require(tuple(identity[key] for key in ('authority', 'tenant', 'postingId')) == expected and source['title'] == WORDS[0])
    with observe.reader(root / 'goal-vacancies.sqlite3', 0x4b565343) as db:
        [(vacancy, row)] = observe.rows(db, 'SELECT vacancy_id,record FROM vacancies', 1)
        saved = observe.closed_json(row)
        require(vacancy == context['selection']['vacancyId'] and saved['goalId'] == goal and saved['vacancyId'] == vacancy
                and saved['lead']['title'] == WORDS[0] and saved['lead']['jobUrl'] == source['sourceUrl'])
        require(saved['officialSource'] == {**identity, **{key: source[key] for key in ('verificationId', 'responseSha256', 'contentSha256', 'textSha256')}})
    with observe.reader(root / 'goals.sqlite3', 0) as db:
        require(observe.rows(db, 'SELECT id,title FROM goals', 1) == [(goal, 'Synthetic warehouse goal')])
    with observe.reader(root / 'campaigns.sqlite3', 1263752014) as db:
        requests = {key: observe.closed_json(raw) for key, raw in observe.rows(db, 'SELECT id,receipt FROM requests', 16)}
        decision = requests[context['assessmentId']]['assessment']
        require(decision['status'] == 'eligible' and decision['observation'] == source and decision['binding']['verificationId'] == source['verificationId'])
        if route == 'campaign':
            [(campaign, revision, raw)] = observe.rows(db, 'SELECT id,revision,plan FROM campaigns', 1)
            require(campaign == context['campaignId'] and revision == 1 and observe.closed_json(raw)['goalId'] == goal)
            [(attempt, owner, status, evidence)] = observe.rows(db, 'SELECT id,campaign,status,evidence FROM attempts', 1)
            posting, = observe.closed_json(evidence)['postings']
            require(owner == campaign and status == 'completed' and attempt == decision['binding']['operationId']
                    and posting['id'] == source['verificationId'] and posting['observation']['identity'] == identity
                    and posting['observation']['sourceUrl'] == source['sourceUrl'])
        else:
            require(not observe.rows(db, 'SELECT id FROM campaigns', 0) and not observe.rows(db, 'SELECT id FROM attempts', 0))
            require(len(requests) == 9 and decision['binding']['contextId'] == context['pantaContextId'])
            adoption, = [value for value in requests.values() if value.get('kind') == 'panta_local_adoption']
            require(adoption['assessmentId'] == context['assessmentId'] and adoption['selection'] == context['selection']
                    and adoption['eligibility']['observationRevision'] == source)
            occurrence = requests[decision['binding']['operationId']]
            anchor = occurrence['anchor']
            require(anchor['sourceUrl'] == source['sourceUrl'])
    if route == 'panta':
        with observe.reader(root / PENDING, 0x4b505352) as db:
            [(pending_id, owner, state, raw, digest)] = observe.rows(db, 'SELECT id,goal_id,state,record,digest FROM pending_sources', 1)
            pending = observe.closed_json(raw)
            require(state == 0 and owner == goal and pending_id == anchor['reference']['pendingId']
                    and observe.digest(raw.encode()) == digest and pending['lead']['sources'][0]['sourceUrl'] == source['sourceUrl'])


def check_profile(root, facts):
    expected = {(fact['id'], fact['kind'], fact['contribution'], fact['source'], fact['revision']) for fact in facts}
    require(len(expected) == 3 and all(fact['kind'] == 'employment' and fact['source'] == 'Synthetic work log' for fact in facts))
    with observe.reader(root / 'career-profile.sqlite3', 0) as db:
        require(set(observe.rows(db, 'SELECT id,kind,contribution,source,revision FROM profile_facts', 3)) == expected)
        confirmations = observe.rows(db, 'SELECT request_id,fact_id,base_revision,result_revision FROM profile_receipts', 3)
        require(len(confirmations) == 3 and len({row[0] for row in confirmations}) == 3
                and all(observe.canonical_uuid(row[0]) and row[2] is None for row in confirmations)
                and {(row[1], row[3]) for row in confirmations} == {(fact['id'], fact['revision']) for fact in facts})


def verify(case, baseline, current, route, *, sample='short'):
    require(type(sample) is str and sample in ('short', 'multipage') and (sample == 'short' or route == 'campaign'))
    try:
        case.base_current(current)
        for name, previous in baseline.items():
            actual = current[name]
            require(publication.identity(actual) == publication.identity(previous))
            if not previous.directory and name != observe.MATERIALS:
                require(actual == previous)
        require(current[observe.MATERIALS] != baseline[observe.MATERIALS])
        case.check_records(current, publication.STAGES['after-release'])
        raw_origin = case.read(publication.SETTLED, records.MAX_MATERIAL_RECORD)
        workspace = records.decode(raw_origin, records.MAX_MATERIAL_RECORD)['workspace']
        proof = certificates(current, lambda leaf: case.read(leaf, records.MAX_MATERIAL_RECORD), workspace)
        expected = COMMON_NEW | ({PENDING} if route == 'panta' else set())
        extras = {observe.WORKSPACE + '/' + name for name in expected}
        for operation in proof:
            directory = publication.MATERIALS + '/' + operation
            extras.add(directory)
            extras.update(directory + '/' + phase for phase in observe.PHASES)
        require(set(current) == set(baseline) | extras)
        journey = observe.journey(case.root, current, case.args.uid, route, certificates=proof)
        documents, _ = observe.documents_on_disk(case.root, current)
        with observe.reader(case.root / observe.DOCUMENTS, 0x4b444f43) as db:
            exact_schema(db, 2, DOCUMENTS_SCHEMA)
        with observe.reader(case.root / observe.MATERIALS, 0x4b434d54) as db:
            exact_schema(db, 2, MATERIALS_SCHEMA)
            [(scope_raw,)] = observe.rows(db, 'SELECT scope FROM cv_drafts', 1)
            scope = observe.closed_json(scope_raw)
            revisions = [observe.closed_json(raw) for raw, in observe.rows(db, 'SELECT record FROM cv_draft_revisions ORDER BY ordinal', 4)]
            orders = observe.rows(db, 'SELECT admission,request,draft,payload_digest,record,outcome FROM cv_order_saves ORDER BY admission', 3)
            materials = dict(observe.rows(db, 'SELECT operation,record FROM material_reviews', 4))
        root_order = revisions[0]['order']
        require(len(root_order) == 3 and len({fact['id'] for fact in root_order}) == 3)
        fact_words = sample_facts(sample)
        root_facts = observe.closed_json(materials[documents[0].operation])['facts']
        check_profile(case.root / observe.WORKSPACE, root_facts)
        for index, (revision, doc) in enumerate(zip(revisions, documents)):
            order = root_order if index % 2 == 0 else root_order[::-1]
            require(revision['order'] == order and set(revision) == {'operation', 'parent', 'ordinal', 'author', 'savedAt', 'order'})
            material = observe.closed_json(materials[doc.operation])
            require(set(material) == {'request', 'eligibility', 'source', 'facts', 'paragraphs'}
                    and material['eligibility']['observationRevision'] == scope['publication'])
            facts = material['facts']
            expected_words = fact_words if index % 2 == 0 else fact_words[::-1]
            require([(fact['id'], fact['revision'], fact['contribution']) for fact in facts] ==
                    [(fact['id'], fact['revision'], words) for fact, words in zip(order, expected_words)])
            require(facts == (root_facts if index % 2 == 0 else root_facts[::-1]))
            request = material['request']
            context = scope['context']
            route_key = 'campaignId' if route == 'campaign' else 'pantaContextId'
            require(request == {'operationId': doc.operation, route_key: context[route_key], 'assessmentId': context['assessmentId'],
                                'selection': context['selection'], 'kind': 'cv', 'language': 'en',
                                'facts': [{**fact, 'wording': words} for fact, words in zip(order, expected_words)], 'narrative': None})
            words = sample_words(sample, reverse=index % 2 != 0)
            require(tuple(paragraph['text'] for paragraph in material['paragraphs']) == words)
            expected_provenance = [{'kind': 'opportunity'}]
            for fact in facts:
                expected_provenance.extend([{'kind': 'fact', 'id': fact['id'], 'revision': fact['revision']}] * len(fact['contribution'].splitlines()))
            require([paragraph['provenance'] for paragraph in material['paragraphs']] == expected_provenance)
            docx_words(doc.content, words)
            if index < 3:
                require(proof[doc.operation]['file']['savedLineage'] == observe.digest(records.canonical(saved_lineage(scope, journey.draft, revisions, index, doc, route))))
        require(len(orders) == 3 and len({row[1] for row in orders}) == 3)
        for index, (ordinal, request_id, draft, digest, raw, outcome) in enumerate(orders, 1):
            request = observe.closed_json(raw)
            intent = {'kind': 'reorder'} if index == 1 else {'kind': 'restore', 'revision': revisions[index - 2]['operation']}
            require(ordinal == index and draft == journey.draft and observe.canonical_uuid(request_id)
                    and observe.digest(raw.encode()) == digest
                    and request == {'binding': {'scope': scope, 'draftId': draft}, 'requestId': request_id,
                                    'parent': revisions[index - 1]['operation'], 'order': revisions[index]['order'], 'intent': intent}
                    and observe.closed_json(outcome) == {'state': 'committed', 'revision': revisions[index]})
        check_source(case.root / observe.WORKSPACE, scope, route)
        return journey
    except (OSError, ValueError, TypeError, KeyError, IndexError, AttributeError, ET.ParseError, zipfile.BadZipFile, observe.sqlite3.Error):
        raise observe.Refusal('PUBLISHED_SAVE_RECORDS') from None
