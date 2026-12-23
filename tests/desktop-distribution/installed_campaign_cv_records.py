"""Independent read-only source and saved-file evidence for an installed Campaign."""

from dataclasses import dataclass
from datetime import datetime, timezone
import hashlib
import os
from pathlib import Path
import sys
import time

from installed_workspace_records import observe, publication, records, workspace_inventory, verify_original

_sources = Path(__file__).resolve().parent
if _sources.name in ('desktop-distribution', 'driver'):
    sys.path.insert(0, str(_sources.parent / 'linux-saved-cv'))
try:
    import published_save_records as saved
finally:
    if _sources.name in ('desktop-distribution', 'driver'):
        sys.path.pop(0)

GOAL = 'Synthetic warehouse goal'
ROLE = 'Synthetic warehouse role'
FACTS = (('I checked 12 deliveries on 8 March 2024.', 'Warehouse shift note A'),
         ('I recorded 7 stock counts on 9 March 2024.', 'Warehouse shift note B'))
SOURCE_URL = 'https://boards.greenhouse.io/synthetic/jobs/42'
API_URL = 'https://boards-api.greenhouse.io/v1/boards/synthetic/jobs/42'
SOURCE_HTML = ('<h2>Requirements</h2><p>No requirements.</p><h2>How to apply</h2>'
               '<p>To apply, send your CV to hiring@example.invalid.</p>')
SOURCE_TEXT = 'Requirements\nNo requirements.\nHow to apply\nTo apply, send your CV to [contact omitted]'
GOAL_DB = 'goals.sqlite3'
FACT_DB = 'career-profile.sqlite3'
SOURCE_DBS = ('campaigns.sqlite3', 'goal-vacancies.sqlite3')
GOAL_SCHEMA = {'goals': 'CREATE TABLE goals (id TEXT PRIMARY KEY NOT NULL, title TEXT NOT NULL, aim TEXT, created_at TEXT NOT NULL)'}
FACT_SCHEMA = {
    'profile_facts': 'CREATE TABLE profile_facts (id TEXT PRIMARY KEY NOT NULL, kind TEXT NOT NULL, contribution TEXT NOT NULL, source TEXT NOT NULL, revision TEXT NOT NULL, confirmed_at TEXT NOT NULL)',
    'profile_receipts': 'CREATE TABLE profile_receipts (request_id TEXT PRIMARY KEY NOT NULL, fact_id TEXT NOT NULL, base_revision TEXT, result_revision TEXT NOT NULL, confirmed_at TEXT NOT NULL, payload_digest BLOB NOT NULL)',
}
CAMPAIGN_SCHEMA = {
    'campaigns': 'CREATE TABLE campaigns(id TEXT PRIMARY KEY, revision INTEGER NOT NULL, plan TEXT NOT NULL, next_due INTEGER NOT NULL, used INTEGER NOT NULL CHECK(used >= 0)) STRICT',
    'reviews': 'CREATE TABLE reviews(digest TEXT PRIMARY KEY, campaign TEXT NOT NULL, revision INTEGER NOT NULL, plan TEXT NOT NULL) STRICT',
    'requests': 'CREATE TABLE requests(id TEXT PRIMARY KEY, digest TEXT NOT NULL, receipt TEXT NOT NULL) STRICT',
    'attempts': "CREATE TABLE attempts(id TEXT PRIMARY KEY, campaign TEXT NOT NULL REFERENCES campaigns(id), revision INTEGER NOT NULL, due INTEGER NOT NULL, started INTEGER NOT NULL, status TEXT NOT NULL CHECK(status IN ('claimed', 'completed', 'unavailable', 'invalid_response', 'uncertain')), evidence TEXT NOT NULL, UNIQUE(campaign, revision, due)) STRICT",
    'open_attempts': "CREATE INDEX open_attempts ON attempts(campaign) WHERE status IN ('claimed', 'uncertain')",
}
VACANCY_SCHEMA = {
    'vacancies': ('CREATE TABLE vacancies(\n    goal_id TEXT NOT NULL,\n    provider TEXT NOT NULL,\n'
                  '    listing_id TEXT NOT NULL,\n    vacancy_id TEXT NOT NULL UNIQUE,\n    checked_ns INTEGER NOT NULL,\n'
                  '    record TEXT NOT NULL,\n    PRIMARY KEY(goal_id,provider,listing_id)\n) STRICT'),
    'goal_vacancies_by_check': 'CREATE INDEX goal_vacancies_by_check ON vacancies(goal_id, checked_ns DESC, vacancy_id)',
}


def require(condition, reason='CAMPAIGN_RECORDS'):
    observe.require(condition, reason)


def fields(value, expected):
    return type(value) is dict and set(value) == set(expected)


def exact(value, expected):
    if type(value) is not type(expected):
        return False
    if type(expected) is dict:
        return set(value) == set(expected) and all(exact(value[key], item) for key, item in expected.items())
    if type(expected) is list:
        return len(value) == len(expected) and all(exact(actual, item) for actual, item in zip(value, expected))
    return value == expected


def digest_text(value):
    return isinstance(value, str) and observe.DIGEST.fullmatch(value) is not None


def source_scope(receipt, goal, now):
    reason = 'CAMPAIGN_SOURCE'
    require(fields(receipt, ('schema', 'goalId', 'campaignId', 'assessmentId', 'selection', 'observation', 'validUntil')), reason)
    require(receipt['schema'] == 'installed-campaign-source-input-v1' and receipt['goalId'] == goal, reason)
    ids = (goal, receipt['campaignId'], receipt['assessmentId'])
    require(all(observe.canonical_uuid(item) for item in ids) and len(set(ids)) == 3, reason)
    selection, observation = receipt['selection'], receipt['observation']
    require(fields(selection, ('goalId', 'vacancyId', 'postingIndex', 'revision')) and selection['goalId'] == goal
            and type(selection['postingIndex']) is int and selection['postingIndex'] == 0
            and digest_text(selection['vacancyId']) and digest_text(selection['revision']), reason)
    require(fields(observation, ('identity', 'verificationId', 'sourceUrl', 'apiUrl', 'observedAt', 'responseSha256',
                                  'contentSha256', 'textSha256', 'title', 'organization', 'location')), reason)
    require(observation['identity'] == {'authority': 'greenhouse', 'tenant': 'synthetic', 'postingId': '42'}
            and observe.canonical_uuid(observation['verificationId']) and observation['verificationId'] not in ids
            and observation['sourceUrl'] == SOURCE_URL and observation['apiUrl'] == API_URL
            and observation['title'] == ROLE and observation['organization'] is None and observation['location'] is None
            and observation['responseSha256'] == 'd' * 64
            and all(digest_text(observation[key]) for key in ('contentSha256', 'textSha256')), reason)
    valid, observed = receipt['validUntil'], observation['observedAt']
    require(type(valid) is int and type(observed) is int and 0 < observed <= now < valid <= now + 600
            and valid - observed == 659, reason)
    return {'context': {'campaignId': receipt['campaignId'], 'assessmentId': receipt['assessmentId'],
                        'selection': selection}, 'publication': observation}


def source_effects(before, after):
    reason = 'CAMPAIGN_SOURCE'
    allowed = {observe.WORKSPACE + '/' + name for name in SOURCE_DBS}
    require(not allowed.intersection(before) and set(after) == set(before) | allowed, reason)
    require(all(after[name] == prior for name, prior in before.items()), reason)
    physical = {(entry.device, entry.inode) for entry in before.values()}
    for name in allowed:
        entry = after[name]
        require(not entry.directory and entry.mode == 0o600 and entry.links == 1 and entry.size > 0
                and digest_text(entry.sha256) and (entry.device, entry.inode) not in physical, reason)
        physical.add((entry.device, entry.inode))


def payload_digest(*fields):
    hasher = hashlib.sha256(b'kareero-profile-fact-v1\0')
    for value in fields:
        encoded = value.encode()
        hasher.update(len(encoded).to_bytes(8, 'big'))
        hasher.update(encoded)
    return hasher.digest()


@dataclass(frozen=True)
class Inputs:
    goal: str
    facts: tuple


def read_inputs(root):
    reason = 'CAMPAIGN_INPUTS'
    with observe.reader(root / GOAL_DB, 0) as db:
        saved.exact_schema(db, 1, GOAL_SCHEMA)
        [(goal, title, aim)] = observe.rows(db, 'SELECT id,title,aim FROM goals', 1)
    require(observe.canonical_uuid(goal) and title == GOAL and aim is None, reason)
    with observe.reader(root / FACT_DB, 0) as db:
        saved.exact_schema(db, 1, FACT_SCHEMA)
        rows = observe.rows(db, 'SELECT id,kind,contribution,source,revision,confirmed_at FROM profile_facts', 2)
        receipts = observe.rows(db, 'SELECT request_id,fact_id,base_revision,result_revision,confirmed_at,payload_digest FROM profile_receipts', 2)
    require(len(rows) == len(receipts) == 2, reason)
    by_words = {}
    for fact_id, kind, contribution, source, revision, confirmed in rows:
        require(observe.canonical_uuid(fact_id) and revision == fact_id and kind == 'employment'
                and (contribution, source) in FACTS and (contribution, source) not in by_words
                and isinstance(confirmed, str) and confirmed.endswith('Z'), reason)
        require((revision, fact_id, None, revision, confirmed, payload_digest(kind, contribution, source)) in receipts, reason)
        by_words[contribution, source] = {'id': fact_id, 'kind': kind, 'contribution': contribution, 'source': source,
                                         'revision': revision, 'confirmedAt': confirmed}
    require(set(by_words) == set(FACTS), reason)
    return Inputs(goal, tuple(by_words[key] for key in FACTS))


def length_digest(*parts):
    data = b''.join(len(part.encode()).to_bytes(8, 'big') + part.encode() for part in parts)
    return observe.digest(data)


def verify_campaign_schema(db):
    require(db.execute('PRAGMA application_id').fetchone() == (1263752014,), 'CAMPAIGN_SOURCE')
    saved.exact_schema(db, 1, CAMPAIGN_SCHEMA)


def matching_plan():
    return {'criteria': [{'key': 'title', 'label': 'Position', 'mode': 'required',
                          'rule': {'kind': 'metadata', 'field': 'title', 'accepted': ROLE,
                                   'values': {'kind': 'choice', 'terms': [ROLE], 'alternativeSeparator': None}}}],
            'selectedFacts': [], 'unknownEvidence': 'ask', 'coverage': {'headings': ['Requirements'],
            'obligationMarkers': ['required'], 'contextSentences': [], 'noRequirementsSentences': ['No requirements.']}}


def expected_plan(receipt, actual):
    reason = 'CAMPAIGN_SOURCE'
    require(type(actual) is dict and all(observe.canonical_uuid(actual.get(key))
                                        for key in ('connectionId', 'connectionGeneration')), reason)
    return {'goalId': receipt['goalId'], 'connectionId': actual['connectionId'],
            'connectionGeneration': actual['connectionGeneration'], 'query': 'warehouse',
            'allowedDomains': ['boards.greenhouse.io'], 'maxCandidates': 2, 'intervalMinutes': 15,
            'maxRuns': 1, 'expiresAt': receipt['validUntil'], 'matching': matching_plan()}


def hash_json(value):
    return observe.digest(records.canonical(value))


def verify_requests(rows, receipt, plan, operation, due):
    reason = 'CAMPAIGN_SOURCE'
    source = receipt['observation']
    campaign, assessment, goal, verification = (receipt['campaignId'], receipt['assessmentId'], receipt['goalId'], source['verificationId'])
    prescribed_plan = expected_plan(receipt, plan)
    require(exact(plan, prescribed_plan) and type(due) is int and due + 1 == source['observedAt'], reason)
    require(len(rows) == 4 and len({row[0] for row in rows}) == 4, reason)
    requests = {key: (digest, observe.closed_json(raw)) for key, digest, raw in rows}
    require(all(digest_text(digest) and type(item) is dict for digest, item in requests.values()), reason)
    review_keys = [key for key, (_, item) in requests.items() if item.get('status') == 'review']
    authorization_keys = [key for key, (_, item) in requests.items() if item.get('status') == 'authorized']
    require(len(review_keys) == len(authorization_keys) == 1, reason)
    review, authorization = review_keys[0], authorization_keys[0]
    producer = f'campaign-publication-producer:{operation}:0'
    require(set(requests) == {review, authorization, assessment, producer}, reason)
    ids = (review, authorization, assessment, campaign, goal, verification, operation,
           prescribed_plan['connectionId'], prescribed_plan['connectionGeneration'])
    require(all(observe.canonical_uuid(item) for item in ids) and len(set(ids)) == len(ids), reason)

    review_digest = hash_json(['review', campaign, 0, prescribed_plan])
    approval = hash_json([SOURCE_URL, ['boards.greenhouse.io', 'boards-api.greenhouse.io']])
    admission = hash_json(['campaign-publication-producer-v1', campaign, operation, verification, SOURCE_URL, approval, 'greenhouse'])
    assess_input = {'version': 1, 'requestId': assessment, 'campaignId': campaign, 'expectedRevision': 1,
                    'operationId': operation, 'verificationId': verification, 'proposedQuotes': []}
    finding = {'criterion': 'Position', 'expected': ROLE, 'observed': ROLE, 'origin': 'Verified official observation',
               'quote': ROLE, 'outcome': 'match', 'reason': 'The confirmed evidence satisfies the criterion.', 'followUp': None}
    citation = {'kind': 'source_field', 'verificationId': verification, 'textSha256': source['textSha256'],
                'field': 'title', 'quote': ROLE}
    decision = {'assessmentId': assessment, 'binding': {'campaignId': campaign, 'revision': 1, 'goalId': goal,
                 'operationId': operation, 'verificationId': verification}, 'observation': source,
                'plan': prescribed_plan['matching'], 'status': 'eligible', 'rank': 0, 'findings': [
                    {'key': 'title', 'mode': 'required', 'reason': 'match', 'finding': finding, 'citations': [citation]}],
                'holds': [], 'unresolvedCitations': []}
    expected = {
        review: (review_digest, {'version': 1, 'status': 'review', 'campaignId': campaign, 'revision': 0,
                                'reviewDigest': review_digest, 'plan': prescribed_plan,
                                'effectiveSearchBudget': {'maxWebCalls': 1, 'maxOutputTokens': 2048}}),
        authorization: (hash_json(['authorize', campaign, 0, review_digest]),
                        {'version': 1, 'status': 'authorized', 'campaignId': campaign, 'revision': 1, 'nextDue': due}),
        assessment: (hash_json(['assess_vacancy', assess_input]), {'version': 1, 'kind': 'vacancy_assessment', 'assessment': decision}),
        producer: (admission, {'verificationId': verification, 'sourceUrl': SOURCE_URL, 'approval': approval,
                               'route': 'greenhouse', 'admissionDigest': admission}),
    }
    for key, (digest, item) in expected.items():
        actual_digest, actual = requests[key]
        require(actual_digest == digest and exact(actual, item), reason)
    return approval


def expected_diagnostic():
    counts = dict.fromkeys(('items', 'reasoning', 'otherItems', 'webCalls', 'webCompleted', 'webCompletedSearch',
                            'webIncomplete', 'webInProgress', 'webSearching', 'webFailed', 'webMissingStatus', 'webOtherStatus',
                            'webActionSearch', 'webActionOpenPage', 'webActionFindInPage', 'webActionMissing', 'webActionOther',
                            'assistantMessages', 'otherMessages', 'messageCompleted', 'messageOtherStatus', 'outputText',
                            'refusals', 'otherContent', 'citation', 'otherAnnotations', 'missingAnnotations', 'malformedCitations',
                            'malformedUrls', 'outsideScope', 'offsetScalarValid', 'offsetUtf16Valid', 'offsetBytesValid', 'offsetInvalid'), 0)
    counts.update(webCalls=1, webCompleted=1)
    return {'reason': None, 'providerStatus': 'completed', 'incompleteReason': 'missing', 'modelRelation': 'exact',
            'tier': 'missing', 'usageState': 'missing', 'usage': None, 'webSearchBillingState': 'missing',
            'webSearchBillableRequests': None, 'partialReason': None, 'partialValidation': None, 'counts': counts,
            'providerErrorPresent': False, 'envelopeState': 'consistent'}


def verify_attempt(evidence, source, approval):
    reason = 'CAMPAIGN_SOURCE'
    require(type(evidence) is dict and type(evidence.get('postings')) is list and len(evidence['postings']) == 1, reason)
    posting = evidence['postings'][0]
    require(type(posting) is dict and type(posting.get('observation')) is dict, reason)
    observed = posting['observation']
    email = observed.get('applicationEmail')
    require(fields(email, ('mailbox', 'excerpt', 'element', 'kind', 'cvLayout')) and
            type(email['element']) is int and 0 < email['element'] <= 16, reason)
    expected_email = {'mailbox': 'hiring@example.invalid', 'excerpt': 'To apply, send your CV to hiring@example.invalid.',
                      'element': email['element'], 'kind': 'instruction',
                      'cvLayout': {'kind': 'active_plain', 'line': SOURCE_TEXT.splitlines()[-1]}}
    headings = [{'start': SOURCE_TEXT.index(heading), 'end': SOURCE_TEXT.index(heading) + len(heading)}
                for heading in ('Requirements', 'How to apply')]
    expected_posting = {'apiUrl': API_URL, 'tenant': 'synthetic', 'postingId': '42', 'title': ROLE,
                        'companyName': None, 'location': None, 'responseSha256': source['responseSha256'],
                        'contentSha256': source['contentSha256'], 'observedAt': source['observedAt']}
    expected_observation = {'version': 1, **source, 'textComplete': True, 'text': SOURCE_TEXT,
                            'headingSpans': headings, 'applicationEmail': expected_email}
    expected = {'leads': [{'sourceUrl': SOURCE_URL, 'title': ROLE}], 'model': 'synthetic-model',
                'usage': {'inputTokens': 7, 'outputTokens': 3, 'totalTokens': 10}, 'rejection': None,
                'discoveryDiagnostic': expected_diagnostic(), 'postings': [
                    {'id': source['verificationId'], 'approval': approval, 'sourceUrl': SOURCE_URL,
                     'state': 'verified', 'posting': expected_posting, 'observation': expected_observation}]}
    require(exact(evidence, expected), reason)


def verify_source(root, receipt, inputs):
    reason = 'CAMPAIGN_SOURCE'
    scope = source_scope(receipt, inputs.goal, int(time.time()))
    source = scope['publication']
    require(source['contentSha256'] == observe.digest(SOURCE_HTML.encode()) and source['textSha256'] == observe.digest(SOURCE_TEXT.encode()), reason)
    saved.check_source(root, scope, 'campaign')
    with observe.reader(root / SOURCE_DBS[0], 1263752014) as db:
        verify_campaign_schema(db)
        [(campaign, revision, raw, used, next_due)] = observe.rows(db, 'SELECT id,revision,plan,used,next_due FROM campaigns', 1)
        plan = observe.closed_json(raw)
        [(operation, owner, attempt_revision, due, started, status, evidence)] = observe.rows(db, 'SELECT id,campaign,revision,due,started,status,evidence FROM attempts', 1)
        require(campaign == receipt['campaignId'] and revision == used == 1 and plan['maxRuns'] == 1
                and plan['expiresAt'] == receipt['validUntil'] and not observe.rows(db, 'SELECT * FROM reviews', 0)
                and owner == campaign and attempt_revision == revision and due == started == source['observedAt'] - 1
                and next_due == due + 900 and status == 'completed', reason)
        approval = verify_requests(observe.rows(db, 'SELECT id,digest,receipt FROM requests', 4), receipt, plan, operation, due)
        verify_attempt(observe.closed_json(evidence), source, approval)
    with observe.reader(root / SOURCE_DBS[1], 0x4b565343) as db:
        saved.exact_schema(db, 1, VACANCY_SCHEMA)
        [(goal, provider, listing_id, vacancy, checked, raw)] = observe.rows(db, 'SELECT goal_id,provider,listing_id,vacancy_id,checked_ns,record FROM vacancies', 1)
        vacancy_record = observe.closed_json(raw)
    listing = observe.digest(records.canonical(['greenhouse', 'synthetic', '42']))
    require(goal == inputs.goal and provider == 'official_campaign' and listing_id == listing
            and vacancy == length_digest(goal, provider, listing) == receipt['selection']['vacancyId']
            and checked == source['observedAt'] * 1_000_000_000 and vacancy_record['state'] == 'observed'
            and vacancy_record['observedAt'] == vacancy_record['lastCheckedAt']
            and vacancy_record['lastCheckErrorCode'] is None and vacancy_record['previousObservation'] is None, reason)
    lead = vacancy_record['lead']
    [posting] = lead['sources']
    timestamp = datetime.fromtimestamp(source['observedAt'], timezone.utc).strftime('%Y-%m-%dT%H:%M:%SZ')
    official = {**source['identity'], **{field: source[field] for field in ('verificationId', 'responseSha256', 'contentSha256', 'textSha256')}}
    expected_posting = {'postingId': '42', 'sourceId': 'synthetic', 'sourceName': 'greenhouse', 'sourceKind': 'official',
                        'sourceUrl': SOURCE_URL, 'openKey': None, 'linkStatus': 'verified', 'availability': 'open',
                        'freshness': None, 'observedOpenAt': timestamp, 'verifiedOpenAt': timestamp, 'lastSeenAt': timestamp,
                        'publishedAt': None, 'active': None, 'sourceEnabled': None}
    expected_lead = {'listingId': listing, 'title': ROLE, 'employer': None, 'locationClass': 'unknown', 'locationText': None,
                     'employmentType': None, 'jobUrl': SOURCE_URL, 'jobOpenKey': None, 'activeInIndex': None,
                     'sources': [expected_posting], 'matchedLocation': None, 'countries': []}
    require(exact(vacancy_record, {'goalId': goal, 'vacancyId': vacancy, 'provider': provider, 'lead': expected_lead,
                                  'observedAt': timestamp, 'lastCheckedAt': timestamp, 'state': 'observed',
                                  'lastCheckErrorCode': None, 'previousObservation': None, 'officialSource': official}), reason)
    # Rust serializes EvidenceSource in declaration order. Preserve the native
    # typed Source object order read from the verified stored vacancy.
    evidence = {'goalId': goal, 'goalTitle': GOAL, 'vacancyId': vacancy,
                'listingId': listing, 'listingTitle': ROLE, 'provider': provider,
                'postingIndex': 0, 'source': posting, 'observedAt': vacancy_record['observedAt'],
                'lastCheckedAt': vacancy_record['lastCheckedAt'], 'referenceState': 'observed',
                'advertisedType': lead['employmentType'], 'officialSource': vacancy_record['officialSource']}
    require(receipt['selection']['revision'] == observe.digest(records.canonical(evidence)), reason)
    require(read_inputs(root) == inputs, reason)
    return scope, evidence


def single_document(document, version, byte_length):
    reason = 'CAMPAIGN_FILE'
    require(all(observe.canonical_uuid(value) for value in (document.operation, document.token, document.version))
            and document.version == version and type(byte_length) is int and 0 < byte_length <= 512 * 1024
            and document.size == byte_length == len(document.content) and observe.digest(document.content) == document.digest
            and document.filename == 'CV variant.docx' and document.format == 'docx' and document.interpretation == 'document'
            and document.duplicate_of is None and document.parent is None, reason)


@dataclass(frozen=True)
class FileEvidence:
    document: observe.Document
    lineage: dict
    original_revision: dict
    later_revision: dict | None


class Workspace:
    def __init__(self, home):
        self.home = home
        self.uid = os.getuid()
        self.config = home / 'config' / publication.FINAL
        self.data = home / '.local/share'
        self.root = self.data / publication.FINAL

    def path(self, key):
        for prefix, root in ((publication.CONFIG, self.config), (observe.WORKSPACE, self.root)):
            if key == prefix:
                return root
            if key.startswith(prefix + '/'):
                return root / key[len(prefix) + 1:]
        raise observe.Refusal('CAMPAIGN_RECORDS')

    def snapshot(self):
        inventory = {}
        for prefix, root in ((publication.CONFIG, self.config), (observe.WORKSPACE, self.root)):
            for name, entry in observe.snapshot(root, self.uid, physical=True).items():
                inventory[prefix + '/' + name if name else prefix] = entry
        return inventory

    def read(self, key, limit):
        return observe.read_private(self.path(key), self.uid, limit)

    def birth(self):
        inventory = self.snapshot()
        settings = observe.snapshot(self.config, self.uid, physical=True)
        workspace = observe.snapshot(self.root, self.uid, physical=True)
        workspace_inventory(self.root, workspace, self.uid, True)
        verify_original(self.config, self.data, settings, workspace, self.uid)
        publication.closed_catalogue(self.root / publication.DATABASE)
        require(self.snapshot() == inventory)
        return inventory

    def setup(self, before, file):
        current = self.snapshot()
        previous_chain = self.read(publication.CHAIN, records.MAX_LOG)
        previous_terminal = self.read(publication.TERMINAL, records.MAX_LOG)
        # The original three-frame prefixes are derived from independently
        # saved exact before-setup digests and complete current frames.
        chain = b''.join(frame for _, frame in records.split_frames(previous_chain, 5)[:3])
        terminal = b''.join(frame for _, frame in records.split_frames(previous_terminal, 5)[:3])
        require(observe.digest(chain) == before[publication.CHAIN].sha256
                and observe.digest(terminal) == before[publication.TERMINAL].sha256, 'CAMPAIGN_SETUP')
        generation = publication.verify_inspection(self, before, current, chain, terminal,
                                                   observe.digest(records.canonical(file.lineage)),
                                                   ledger_path=self.path(publication.INSPECTION_LEDGER))
        require(self.snapshot() == current, 'CAMPAIGN_SETUP')
        return generation, current


def read_file(workspace, inputs, scope, source, version, byte_length, *, later=False):
    reason = 'CAMPAIGN_FILE'
    root = workspace.root
    inventory = workspace.snapshot()
    origin = records.decode(workspace.read(publication.SETTLED, records.MAX_MATERIAL_RECORD), records.MAX_MATERIAL_RECORD)
    certificates = saved.certificates(inventory, lambda name: workspace.read(name, records.MAX_MATERIAL_RECORD),
                                       origin['workspace'], expected_operations=1)
    with observe.reader(root / 'career-documents.sqlite3', 0x4b444f43) as db:
        saved.exact_schema(db, 2, saved.DOCUMENTS_SCHEMA)
        [document] = [observe.Document(*row) for row in observe.rows(db, 'SELECT operation,token,version_id,filename,format,interpretation,digest,byte_length,bytes,duplicate_of,parent_version_id FROM document_versions', 1)]
        origins = observe.rows(db, 'SELECT version_id,kind,review_operation,review_digest FROM document_origins', 1)
    single_document(document, version, byte_length)
    count = 2 if later else 1
    with observe.reader(root / publication.DATABASE, 0x4b434d54) as db:
        saved.exact_schema(db, 2, saved.MATERIALS_SCHEMA)
        [(draft, scope_raw, first, head)] = observe.rows(db, 'SELECT id,scope,root,head FROM cv_drafts', 1)
        rows = observe.rows(db, 'SELECT operation,draft,ordinal,record FROM cv_draft_revisions ORDER BY ordinal', count)
        reviews = observe.rows(db, 'SELECT operation,goal,review_digest,draft_digest,token,record,docx,content_digest,save_attempted FROM material_reviews', count)
        claims = observe.rows(db, 'SELECT operation,draft,review_digest FROM cv_draft_file_claims', 1)
        orders = observe.rows(db, 'SELECT admission,request,draft,payload_digest,record,outcome FROM cv_order_saves ORDER BY admission', count - 1)
    require(observe.canonical_uuid(draft) and observe.closed_json(scope_raw) == scope and len(rows) == len(reviews) == count
            and first == rows[0][0] == document.operation and head == rows[-1][0]
            and set(certificates) == {first}, reason)
    review_map = {row[0]: row for row in reviews}
    revisions = []
    for index, (operation, owner, ordinal, raw) in enumerate(rows):
        review = review_map[operation]
        _, goal, review_digest, draft_digest, token, material_raw, content, content_digest, attempted = review
        require(owner == draft and ordinal == index + 1 and goal == inputs.goal and observe.canonical_uuid(operation)
                and observe.canonical_uuid(token) and attempted == (1 if index == 0 else 0)
                and observe.digest(material_raw.encode()) == draft_digest and observe.digest(content) == content_digest
                and observe.digest(b'[' + material_raw.encode() + b',' + records.canonical(content_digest) + b']') == review_digest, reason)
        original_facts = list(inputs.facts if index == 0 else reversed(inputs.facts))
        order = [{'id': fact['id'], 'revision': fact['revision']} for fact in original_facts]
        revision = observe.closed_json(raw)
        key = {'operationId': operation, 'reviewDigest': review_digest}
        require(fields(revision, ('operation', 'parent', 'ordinal', 'author', 'savedAt', 'order'))
                and revision['operation'] == key and revision['ordinal'] == ordinal and revision['author'] == 'Local editor'
                and revision['order'] == order and revision['parent'] == (None if not index else revisions[-1]['operation']), reason)
        material = observe.closed_json(material_raw)
        request = {'operationId': operation, **scope['context'], 'kind': 'cv', 'language': 'en',
                   'facts': [{**ref, 'wording': fact['contribution']} for ref, fact in zip(order, original_facts)], 'narrative': None}
        eligibility = {'goalId': inputs.goal, 'assessmentId': scope['context']['assessmentId'],
                       'vacancySourceIdentity': scope['publication']['identity'], 'observationRevision': scope['publication'], 'selectedFacts': []}
        paragraphs = [{'text': ROLE, 'provenance': {'kind': 'opportunity'}}] + [
            {'text': fact['contribution'], 'provenance': {'kind': 'fact', **ref}} for ref, fact in zip(order, original_facts)]
        require(material == {'request': request, 'eligibility': eligibility, 'source': source,
                              'facts': original_facts, 'paragraphs': paragraphs}, reason)
        saved.docx_words(content, tuple(row['text'] for row in paragraphs))
        revisions.append(revision)
    review = review_map[first]
    key = revisions[0]['operation']
    require(claims == [(first, draft, key['reviewDigest'])] and origins == [(version, 'generated', first, key['reviewDigest'])], reason)
    certificate = certificates[first]
    observe.verify_claim_binding(certificate['binding']['claim'], first, draft, scope_raw, review, document)
    lineage = saved.saved_lineage(scope, draft, revisions, 0, document, 'campaign')
    require(certificate['file'] == {'operation': first, 'document': document.receipt(),
                                    'savedLineage': observe.digest(records.canonical(lineage))}, reason)
    if later:
        [(ordinal, request_id, owner, digest, raw, outcome)] = orders
        require(ordinal == 1 and owner == draft and observe.canonical_uuid(request_id) and observe.digest(raw.encode()) == digest
                and observe.closed_json(raw) == {'binding': {'scope': scope, 'draftId': draft}, 'requestId': request_id,
                                                  'parent': revisions[0]['operation'], 'order': revisions[1]['order'], 'intent': {'kind': 'reorder'}}
                and observe.closed_json(outcome) == {'state': 'committed', 'revision': revisions[1]}, reason)
    else:
        require(not orders, reason)
    require(workspace.snapshot() == inventory, reason)
    return FileEvidence(document, lineage, revisions[0], revisions[1] if later else None)
