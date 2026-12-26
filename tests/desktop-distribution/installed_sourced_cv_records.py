"""Read and compare the closed native records of the installed sourced CV journey."""

from contextlib import contextmanager, closing
from dataclasses import dataclass
from datetime import datetime, timezone
import copy
import hashlib
import io
import json
import os
from pathlib import Path
import re
import sqlite3
import stat
import time
import uuid
import xml.etree.ElementTree as ET
import zipfile
import zlib


SENTENCE = 'I checked 12 deliveries on 8 March 2024.'
CONTRIBUTION = SENTENCE + '\n\n' + SENTENCE
PROPOSAL = 'On 8 March 2024, I checked 12 deliveries.'
SOURCES = ('Warehouse shift note A', 'Warehouse shift note B')
TITLE = 'Synthetic warehouse role'
GOAL = 'Synthetic warehouse goal'
MATERIALS = 'campaign-reviewed-materials.sqlite3'
STORES = ('goals.sqlite3', 'campaigns.sqlite3', 'goal-vacancies.sqlite3', 'career-profile.sqlite3',
          MATERIALS, 'career-documents.sqlite3')
WEBKIT_DIRS = {'mediakeys', 'WebKitCache', 'storage', 'CacheStorage'}
MAX_FILE = 32 * 1024 * 1024
MAX_RECORD = 256 * 1024
RECORD_FAILURES = {
    'sourced-cv-inventory', 'sourced-cv-cold', 'sourced-cv-schema', 'sourced-cv-seed', 'sourced-cv-grants',
    'sourced-cv-publication', 'sourced-cv-facts', 'sourced-cv-material', 'sourced-cv-letter',
    'sourced-cv-revision', 'sourced-cv-wording-receipt', 'sourced-cv-order-receipt', 'sourced-cv-drift',
    'sourced-cv-docx', 'sourced-cv-record',
}


class RecordsFailure(Exception):
    def __init__(self, reason):
        super().__init__(reason)
        self.reason = reason


def require(condition, reason='sourced-cv-record'):
    if not condition:
        raise RecordsFailure(reason)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def compact(value):
    return json.dumps(value, ensure_ascii=False, allow_nan=False, separators=(',', ':'))


def digest_json(value):
    return sha(compact(value).encode('utf-8'))


def unique(pairs):
    value = {}
    for key, item in pairs:
        require(key not in value)
        value[key] = item
    return value


def decode(raw):
    try:
        require(type(raw) is str and 0 < len(raw.encode('utf-8')) <= MAX_RECORD)
        value = json.loads(raw, object_pairs_hook=unique)
        require(compact(value) == raw)
        return value
    except (ValueError, TypeError, RecursionError, UnicodeError):
        raise RecordsFailure('sourced-cv-record') from None


def native_record(raw, expected):
    actual = decode(raw)
    require(raw == compact(expected))
    return actual


def fields(value, keys, reason='sourced-cv-record'):
    require(type(value) is dict and value.keys() == set(keys), reason)
    return {key: value[key] for key in keys}


def valid_id(value):
    try:
        return type(value) is str and str(uuid.UUID(value)) == value and uuid.UUID(value).version == 4
    except ValueError:
        return False


def valid_hash(value):
    return type(value) is str and re.fullmatch(r'[0-9a-f]{64}', value) is not None


def instant(value):
    require(type(value) is str and len(value) <= 40, 'sourced-cv-record')
    try:
        result = datetime.fromisoformat(value.replace('Z', '+00:00'))
        require(result.utcoffset() is not None and result.utcoffset().total_seconds() == 0)
        return result
    except ValueError:
        raise RecordsFailure('sourced-cv-record') from None


def ordered_operation(value):
    value = fields(value, ('operationId', 'reviewDigest'))
    require(valid_id(value['operationId']) and valid_hash(value['reviewDigest']))
    return value


def ordered_fact(value):
    value = fields(value, ('id', 'kind', 'contribution', 'source', 'revision', 'confirmedAt'))
    # These are fresh first confirmations. Native uses the same request ID
    # for the new fact and its initial revision.
    require(valid_id(value['id']) and value['revision'] == value['id'], 'sourced-cv-facts')
    instant(value['confirmedAt'])
    return value


def ordered_selection(value):
    value = fields(value, ('goalId', 'vacancyId', 'postingIndex', 'revision'))
    require(valid_id(value['goalId']) and valid_hash(value['vacancyId']) and valid_hash(value['revision'])
            and type(value['postingIndex']) is int and value['postingIndex'] == 0)
    return value


def ordered_observation(value):
    keys = ('identity', 'verificationId', 'sourceUrl', 'apiUrl', 'observedAt', 'responseSha256', 'contentSha256',
            'textSha256', 'title', 'organization', 'location')
    value = fields(value, keys)
    value['identity'] = fields(value['identity'], ('authority', 'tenant', 'postingId'))
    require(valid_id(value['verificationId']) and all(valid_hash(value[key]) for key in keys[5:8])
            and type(value['observedAt']) is int and value['observedAt'] > 0)
    return value


def ordered_binding(value):
    value = fields(value, ('scope', 'draftId'))
    require(valid_id(value['draftId']))
    scope = fields(value['scope'], ('context', 'publication'))
    context = fields(scope['context'], ('campaignId', 'assessmentId', 'selection'))
    require(valid_id(context['campaignId']) and valid_id(context['assessmentId']))
    context['selection'] = ordered_selection(context['selection'])
    scope['context'] = context
    scope['publication'] = ordered_observation(scope['publication'])
    value['scope'] = scope
    return value


def fact_order(facts):
    return [{'id': fact['id'], 'revision': fact['revision']} for fact in facts]


def wording_anchor(seed):
    source = seed['facts'][0]
    return {'factId': source['id'], 'factRevision': source['revision'], 'emittedOrdinal': 2}


def expected_overlay(seed):
    return {'version': '1', 'draftId': seed['binding']['draftId'], 'root': ordered_operation(seed['root']),
            'edits': [{'anchor': wording_anchor(seed), 'confirmedSourceDigest': digest_json(ordered_fact(seed['facts'][0])),
                       'originalTextSha256': sha(SENTENCE.encode()), 'text': PROPOSAL}]}


def ordered_revision(value):
    keys = ('operation', 'parent', 'ordinal', 'author', 'savedAt', 'order')
    if 'authoredWordingDigest' in value:
        keys += ('authoredWordingDigest',)
    value = fields(value, keys, 'sourced-cv-revision')
    value['operation'] = ordered_operation(value['operation'])
    if value['parent'] is not None:
        value['parent'] = ordered_operation(value['parent'])
    require(type(value['ordinal']) is int and value['author'] == 'Local editor', 'sourced-cv-revision')
    instant(value['savedAt'])
    value['order'] = [fields(ref, ('id', 'revision')) for ref in value['order']]
    if 'authoredWordingDigest' in value:
        require(valid_hash(value['authoredWordingDigest']), 'sourced-cv-revision')
    return value


def check_wording_receipt(raw, digest, outcome, seed, first, second, content):
    try:
        expected = {'request': {'binding': ordered_binding(seed['binding']),
                                'requestId': second['operation']['operationId'],
                                'parent': ordered_operation(first['operation']), 'target': wording_anchor(seed),
                                'proposed': PROPOSAL},
                    'root': ordered_operation(seed['root']),
                    'source': {'fact': ordered_fact(seed['facts'][0]), 'originalSourceLine': 3,
                               'originalText': SENTENCE, 'effectiveText': SENTENCE},
                    'actor': 'Local editor', 'candidate': ordered_operation(second['operation']),
                    'contentDigest': content}
        native_record(raw, expected)
        require(digest == digest_json(expected), 'sourced-cv-wording-receipt')
        native_record(outcome, {'state': 'committed', 'revision': ordered_operation(second['operation'])})
    except (RecordsFailure, KeyError, TypeError, ValueError):
        raise RecordsFailure('sourced-cv-wording-receipt') from None


def check_order_receipt(raw, digest, outcome, seed, second, third, request_id):
    try:
        require(valid_id(request_id) and request_id not in {seed['root']['operationId'],
                second['operation']['operationId'], third['operation']['operationId']}, 'sourced-cv-order-receipt')
        expected = {'binding': ordered_binding(seed['binding']), 'requestId': request_id,
                    'parent': ordered_operation(second['operation']), 'order': fact_order(seed['facts'][::-1]),
                    'intent': {'kind': 'reorder'}}
        native_record(raw, expected)
        require(digest == digest_json(expected), 'sourced-cv-order-receipt')
        native_record(outcome, {'state': 'committed', 'revision': ordered_revision(third)})
    except (RecordsFailure, KeyError, TypeError, ValueError):
        raise RecordsFailure('sourced-cv-order-receipt') from None


def file_identity(info):
    return (info.st_dev, info.st_ino, info.st_mode, info.st_uid, info.st_nlink, info.st_size,
            info.st_mtime_ns, info.st_ctime_ns)


@dataclass(frozen=True, repr=False)
class ClosedFile:
    identity: tuple
    data: bytes


def private_directory(path):
    info = path.lstat()
    require(path.is_absolute() and path.resolve(strict=True) == path and stat.S_ISDIR(info.st_mode)
            and info.st_uid == os.geteuid() and not info.st_mode & 0o022, 'sourced-cv-inventory')


def root_identity(path):
    private_directory(path)
    return file_identity(path.lstat())[:4]


def read_file(path):
    with os.fdopen(os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK), 'rb') as stream:
        info = os.fstat(stream.fileno())
        require(stat.S_ISREG(info.st_mode) and info.st_uid == os.geteuid() and info.st_nlink == 1
                and stat.S_IMODE(info.st_mode) == 0o600 and 0 < info.st_size <= MAX_FILE, 'sourced-cv-inventory')
        data = stream.read(MAX_FILE + 1)
        require(len(data) == info.st_size and file_identity(info) == file_identity(os.fstat(stream.fileno()))
                == file_identity(path.lstat()), 'sourced-cv-cold')
    return ClosedFile(file_identity(info), data)


def webkit_inventory(root, names):
    pending = [(root / name, 0) for name in names]
    count = 0
    while pending:
        path, depth = pending.pop()
        count += 1
        info = path.lstat()
        require(count <= 512 and depth <= 12 and info.st_uid == os.geteuid() and not info.st_mode & 0o022,
                'sourced-cv-inventory')
        if stat.S_ISDIR(info.st_mode):
            require(path.name != 'hsts-storage.sqlite' and path.resolve(strict=True) == path, 'sourced-cv-inventory')
            pending.extend((child, depth + 1) for child in path.iterdir())
        else:
            require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1 and info.st_size <= MAX_FILE,
                    'sourced-cv-inventory')
            require(depth > 0 or path.name == 'hsts-storage.sqlite', 'sourced-cv-inventory')


def collect_snapshot(root, seed=False):
    try:
        private_directory(root)
        names = {path.name for path in root.iterdir()}
        extras = names - set(STORES)
        require(set(STORES) <= names and not (seed and extras)
                and extras <= WEBKIT_DIRS | {'hsts-storage.sqlite'}, 'sourced-cv-inventory')
        webkit_inventory(root, extras)
        files = {name: read_file(root / name) for name in STORES}
        require(names == {path.name for path in root.iterdir()} and all(
            file.identity == file_identity((root / name).lstat()) for name, file in files.items()), 'sourced-cv-cold')
        return files
    except (OSError, RuntimeError):
        raise RecordsFailure('sourced-cv-inventory') from None


@contextmanager
def cold_db(file):
    try:
        with closing(sqlite3.connect(':memory:')) as db:
            db.deserialize(file.data)
            db.execute('PRAGMA trusted_schema=OFF')
            db.execute('PRAGMA query_only=ON')
            require(db.execute('PRAGMA quick_check(1)').fetchone() == ('ok',), 'sourced-cv-cold')
            yield db
    except (sqlite3.Error, AttributeError):
        raise RecordsFailure('sourced-cv-cold') from None


def rows(db, sql, maximum=20, args=()):
    result = db.execute(sql, args).fetchmany(maximum + 1)
    require(len(result) <= maximum, 'sourced-cv-schema')
    return result


def exactly_one(db, sql, args=()):
    found = rows(db, sql, 1, args)
    require(len(found) == 1, 'sourced-cv-schema')
    return found[0]


def header(db, app, versions):
    actual = exactly_one(db, 'SELECT application_id,user_version FROM pragma_application_id,pragma_user_version')
    require(actual[0] == app and actual[1] in versions, 'sourced-cv-schema')
    return actual[1]


def tables(db, expected):
    actual = {name for name, in rows(db, "SELECT name FROM sqlite_schema WHERE type='table' AND name NOT LIKE 'sqlite_%'")}
    require(actual == set(expected), 'sourced-cv-schema')


def empty(db, name):
    require(not rows(db, f'SELECT 1 FROM {name} LIMIT 1', 1), 'sourced-cv-schema')


def docx_text(raw):
    try:
        require(type(raw) is bytes and 0 < len(raw) <= MAX_FILE, 'sourced-cv-docx')
        with zipfile.ZipFile(io.BytesIO(raw)) as archive:
            entries = archive.infolist()
            require(0 < len(entries) <= 128 and len({part.filename for part in entries}) == len(entries)
                    and sum(part.file_size for part in entries) <= MAX_FILE, 'sourced-cv-docx')
            xml = archive.read('word/document.xml')
            require(len(xml) <= MAX_RECORD and b'<!DOCTYPE' not in xml.upper(), 'sourced-cv-docx')
        namespace = '{http://schemas.openxmlformats.org/wordprocessingml/2006/main}'
        root = ET.fromstring(xml)
        require(root.tag == namespace + 'document', 'sourced-cv-docx')
        body = root.find(namespace + 'body')
        require(body is not None, 'sourced-cv-docx')
        result = [''.join(child.text or '' for child in paragraph.iter(namespace + 't'))
                  for paragraph in body.findall(namespace + 'p')]
        require(0 < len(result) <= 64, 'sourced-cv-docx')
        return result
    except (zipfile.BadZipFile, ET.ParseError, KeyError, RuntimeError, EOFError, zlib.error, OSError):
        raise RecordsFailure('sourced-cv-docx') from None


def snapshot_digest(files):
    return digest_json({name: sha(file.data) for name, file in sorted(files.items())})


def checked_seed_receipt(seed):
    keys = ('schema', 'goalId', 'goalTitle', 'chosen', 'namesake', 'validUntil', 'binding', 'root',
            'rootContentDigest', 'facts', 'letter')
    fields(seed, keys, 'sourced-cv-seed')
    require(seed['schema'] == 'installed-sourced-cv-seed-v1' and seed['goalTitle'] == GOAL and valid_id(seed['goalId'])
            and valid_hash(seed['rootContentDigest']), 'sourced-cv-seed')
    ordered_operation(seed['root'])
    binding = ordered_binding(seed['binding'])
    require(len(seed['facts']) == 2, 'sourced-cv-facts')
    for fact, source in zip(seed['facts'], SOURCES):
        ordered_fact(fact)
        require((fact['kind'], fact['source'], fact['contribution']) == ('employment', source, CONTRIBUTION), 'sourced-cv-facts')
    require(len({fact['id'] for fact in seed['facts']}) == len({fact['revision'] for fact in seed['facts']}) == 2,
            'sourced-cv-facts')
    for name in ('chosen', 'namesake'):
        publication = seed[name]
        fields(publication, ('campaignId', 'assessmentId', 'assessmentReviewId', 'adoptionReviewId', 'adoptionId',
                             'assessmentExpiresAt', 'adoptionExpiresAt', 'selection', 'observation'), 'sourced-cv-seed')
        require(all(valid_id(publication[key]) for key in ('campaignId', 'assessmentId', 'assessmentReviewId',
                    'adoptionReviewId', 'adoptionId')), 'sourced-cv-seed')
        ordered_selection(publication['selection'])
        ordered_observation(publication['observation'])
        require(publication['selection']['goalId'] == seed['goalId'], 'sourced-cv-seed')
    chosen, namesake = seed['chosen'], seed['namesake']
    require(chosen['campaignId'] != namesake['campaignId'] and chosen['selection'] != namesake['selection']
            and binding['scope']['context'] == {'campaignId': chosen['campaignId'], 'assessmentId': chosen['assessmentId'],
                                                'selection': chosen['selection']}
            and binding['scope']['publication'] == chosen['observation'], 'sourced-cv-publication')
    fields(seed['letter'], ('operation', 'file'), 'sourced-cv-letter')
    ordered_operation(seed['letter']['operation'])
    require(seed['letter']['operation'] != seed['root'], 'sourced-cv-letter')


def check_goals_and_facts(files, seed):
    with cold_db(files['goals.sqlite3']) as db:
        header(db, 0, (1,))
        tables(db, ('goals',))
        owner, title, aim, saved_at = exactly_one(db, 'SELECT id,title,aim,created_at FROM goals')
        require((owner, title, aim) == (seed['goalId'], GOAL, None), 'sourced-cv-seed')
        instant(saved_at)
    facts = seed['facts']
    with cold_db(files['career-profile.sqlite3']) as db:
        header(db, 0, (1,))
        tables(db, ('profile_facts', 'profile_receipts'))
        actual = rows(db, 'SELECT id,kind,contribution,source,revision,confirmed_at FROM profile_facts', 2)
        expected = [tuple(ordered_fact(fact).values()) for fact in facts]
        require(len(actual) == 2 and set(actual) == set(expected), 'sourced-cv-facts')
        receipts = rows(db, 'SELECT request_id,fact_id,base_revision,result_revision,confirmed_at,payload_digest FROM profile_receipts', 2)
        require(len(receipts) == 2, 'sourced-cv-facts')
        for fact in facts:
            matched = [receipt for receipt in receipts if receipt[1] == fact['id']]
            framed = b'kareero-profile-fact-v1\0'
            for key in ('kind', 'contribution', 'source'):
                value = fact[key].encode()
                framed += len(value).to_bytes(8, 'big') + value
            require(len(matched) == 1 and matched[0] == (fact['id'], fact['id'], None, fact['revision'],
                    fact['confirmedAt'], hashlib.sha256(framed).digest()), 'sourced-cv-facts')


def check_saved_publication(saved, item, goal_id, listing, vacancy):
    """Rejoin the sole saved official posting to its typed EvidenceSource digest."""
    reason = 'sourced-cv-publication'
    observation = ordered_observation(item['observation'])
    selection = ordered_selection(item['selection'])
    require(selection['vacancyId'] == vacancy and selection['goalId'] == goal_id, reason)
    identity = observation['identity']
    official = {**identity, **{key: observation[key] for key in ('verificationId', 'responseSha256', 'contentSha256', 'textSha256')}}
    try:
        at = datetime.fromtimestamp(observation['observedAt'], timezone.utc).isoformat(timespec='seconds').replace('+00:00', 'Z')
    except (ValueError, OverflowError, OSError):
        raise RecordsFailure(reason) from None
    reference = {'postingId': identity['postingId'], 'sourceId': identity['tenant'], 'sourceName': identity['authority'],
                 'sourceKind': 'official', 'sourceUrl': observation['sourceUrl'], 'openKey': None,
                 'linkStatus': 'verified', 'availability': 'open', 'freshness': None, 'observedOpenAt': at,
                 'verifiedOpenAt': at, 'lastSeenAt': at, 'publishedAt': None, 'active': None, 'sourceEnabled': None}
    lead = saved['lead']
    require(saved['goalId'] == goal_id and saved['vacancyId'] == vacancy and saved['provider'] == 'official_campaign'
            and saved['officialSource'] == official and saved['state'] == 'observed'
            and saved['observedAt'] == saved['lastCheckedAt'] == at and saved['lastCheckErrorCode'] is None
            and saved['previousObservation'] is None and lead['listingId'] == listing and lead['title'] == TITLE
            and lead['jobUrl'] == observation['sourceUrl'] and lead['sources'] == [reference]
            and lead['employer'] == observation['organization'] and lead['locationText'] == observation['location']
            and lead['employmentType'] is None, reason)
    # assessment_store::choice constructs EvidenceSource, then evidence_revision
    # hashes its typed serde serialization. Keep the Rust field order, including
    # the complete sole Source and OfficialVacancySource, in this independent input.
    evidence = {'goalId': goal_id, 'goalTitle': GOAL, 'vacancyId': vacancy, 'listingId': listing,
                'listingTitle': TITLE, 'provider': 'official_campaign', 'postingIndex': 0, 'source': reference,
                'observedAt': at, 'lastCheckedAt': at, 'referenceState': 'observed', 'advertisedType': None,
                'officialSource': official}
    require(digest_json(evidence) == selection['revision'], reason)
    return evidence


def check_publications(files, seed):
    with cold_db(files['campaigns.sqlite3']) as db:
        header(db, 1263752014, (1, 2, 3))
        now = int(time.time())
        campaigns = rows(db, 'SELECT id,plan FROM campaigns', 2)
        owned = {seed[name]['campaignId'] for name in ('chosen', 'namesake')}
        require(len(campaigns) == 2 and {row[0] for row in campaigns} == owned, 'sourced-cv-publication')
        require(all(decode(plan)['goalId'] == seed['goalId'] and decode(plan)['expiresAt'] < now
                    for _, plan in campaigns), 'sourced-cv-grants')
        attempts = rows(db, 'SELECT campaign,status FROM attempts', 2)
        require(len(attempts) == 2 and set(attempts) == {(campaign, 'completed') for campaign in owned}, 'sourced-cv-publication')

        def request(key):
            raw, digest = exactly_one(db, 'SELECT receipt,digest FROM requests WHERE id=?', (key,))
            require(valid_hash(digest), 'sourced-cv-grants')
            return decode(raw)

        expiries = []
        for name, posting in (('chosen', '42'), ('namesake', '43')):
            item = seed[name]
            observation = item['observation']
            require(observation['identity'] == {'authority': 'greenhouse', 'tenant': 'synthetic', 'postingId': posting}
                    and observation['sourceUrl'] == f'https://boards.greenhouse.io/synthetic/jobs/{posting}'
                    and observation['title'] == TITLE, 'sourced-cv-publication')
            assessment = request(item['assessmentId'])
            reviewed = request(item['assessmentReviewId'])
            adoption = request(item['adoptionId'])
            ordered_selection(adoption['selection'])
            adoption_review = request(item['adoptionReviewId'])
            assessment_scope, adoption_scope = reviewed['assessmentOnly'], adoption['adoptAssessmentOnly']
            require(assessment['assessmentOnlyReviewId'] == item['assessmentReviewId']
                    and assessment['assessment']['status'] == 'eligible' and reviewed['observation'] == observation
                    and reviewed['kind'] == 'retained_assessment_review'
                    and adoption['kind'] == 'retained_vacancy_adoption' and adoption['status'] == 'adopted'
                    and adoption['reviewId'] == item['adoptionReviewId'] and adoption['selection'] == item['selection']
                    and adoption_review['kind'] == 'retained_vacancy_adoption_review'
                    and adoption_review['adoptAssessmentOnly'] == adoption_scope
                    and adoption_review['reviewDigest'] == adoption['reviewDigest']
                    and adoption['eligibility']['observationRevision'] == observation, 'sourced-cv-grants')
            for scope in (assessment_scope, adoption_scope):
                require(scope['goalId'] == seed['goalId'] and scope['campaignId'] == item['campaignId'], 'sourced-cv-grants')
            require(assessment_scope['verificationId'] == observation['verificationId']
                    and adoption_scope['assessmentId'] == item['assessmentId']
                    and assessment_scope['expiresAt'] == item['assessmentExpiresAt']
                    and adoption_scope['expiresAt'] == item['adoptionExpiresAt'], 'sourced-cv-grants')
            expiries.extend((item['assessmentExpiresAt'], item['adoptionExpiresAt']))
        require(all(type(value) is int and now < value <= now + 600 for value in expiries)
                and seed['validUntil'] == min(expiries), 'sourced-cv-grants')
        eligibility = request(seed['chosen']['adoptionId'])['eligibility']
    with cold_db(files['goal-vacancies.sqlite3']) as db:
        header(db, 0x4b565343, (1, 2, 3))
        actual = rows(db, 'SELECT goal_id,provider,listing_id,vacancy_id,record FROM vacancies', 2)
        require(len(actual) == 2, 'sourced-cv-publication')
        for name in ('chosen', 'namesake'):
            item = seed[name]
            observation = item['observation']
            identity = observation['identity']
            authority, tenant, posting = (identity[key] for key in ('authority', 'tenant', 'postingId'))
            listing = digest_json([authority, tenant, posting])
            framed = b''
            for text in (seed['goalId'], 'official_campaign', listing):
                encoded = text.encode()
                framed += len(encoded).to_bytes(8, 'big') + encoded
            vacancy = sha(framed)
            match = [row for row in actual if row[:4] == (seed['goalId'], 'official_campaign', listing, vacancy)]
            require(len(match) == 1 and item['selection']['vacancyId'] == vacancy, 'sourced-cv-publication')
            check_saved_publication(decode(match[0][4]), item, seed['goalId'], listing, vacancy)
        for table in ('vacancy_assessments', 'browser_assessments'):
            if rows(db, "SELECT name FROM sqlite_schema WHERE type='table' AND name=?", 1, (table,)):
                empty(db, table)
    return eligibility


def material_rows(db, goal, count):
    raw_rows = rows(db, 'SELECT operation,goal,review_digest,draft_digest,token,record,docx,content_digest,save_attempted FROM material_reviews', count)
    require(len(raw_rows) == count, 'sourced-cv-material')
    result = {}
    for row in raw_rows:
        op, owner, review, draft_digest, token, raw, docx, content, claimed = row
        draft = decode(raw)
        require(valid_id(op) and valid_id(token) and owner == goal and claimed in (0, 1)
                and valid_hash(content) and sha(docx) == content and digest_json(draft) == draft_digest
                and digest_json([draft, content]) == review and draft['request']['operationId'] == op
                and draft['request']['selection']['goalId'] == goal, 'sourced-cv-material')
        require(docx_text(docx) == [paragraph['text'] for paragraph in draft['paragraphs']], 'sourced-cv-docx')
        result[op] = row
    require(len(result) == count, 'sourced-cv-material')
    return result


def expected_paragraphs(facts, revised=False):
    paragraphs = [{'text': TITLE, 'provenance': {'kind': 'opportunity'}}]
    for fact in facts:
        provenance = {'kind': 'fact', 'id': fact['id'], 'revision': fact['revision']}
        paragraphs.extend([{'text': SENTENCE, 'provenance': provenance},
                           {'text': PROPOSAL if revised and fact['source'] == SOURCES[0] else SENTENCE,
                            'provenance': provenance}])
    return paragraphs


def expected_choices(facts):
    return [{'id': fact['id'], 'revision': fact['revision'], 'wording': CONTRIBUTION} for fact in facts]


def baseline_material(row, seed, eligibility, kind, expected_operation):
    draft = decode(row[5])
    require(row[0] == expected_operation['operationId'] and row[2] == expected_operation['reviewDigest'], 'sourced-cv-material')
    require(list(draft) == ['request', 'eligibility', 'source', 'facts', 'paragraphs'] and draft['facts'] == seed['facts']
            and draft['eligibility'] == eligibility and draft['paragraphs'] == expected_paragraphs(seed['facts']), 'sourced-cv-material')
    chosen = seed['chosen']
    expected_request = {'operationId': row[0], 'campaignId': chosen['campaignId'], 'assessmentId': chosen['assessmentId'],
                        'selection': ordered_selection(chosen['selection']), 'kind': kind, 'language': 'en',
                        'facts': expected_choices(seed['facts']), 'narrative': None}
    require(compact(draft['request']) == compact(expected_request), 'sourced-cv-material')
    source = draft['source']
    observation = chosen['observation']
    official = {**observation['identity'], **{key: observation[key] for key in ('verificationId', 'responseSha256', 'contentSha256', 'textSha256')}}
    require(source['goalId'] == seed['goalId'] and source['goalTitle'] == GOAL and source['listingTitle'] == TITLE
            and source['vacancyId'] == chosen['selection']['vacancyId'] and source['officialSource'] == official
            and type(source['postingIndex']) is int and source['postingIndex'] == 0
            and digest_json(source) == chosen['selection']['revision'],
            'sourced-cv-material')
    return draft


def check_letter(files, row, seed):
    operation, file = seed['letter']['operation'], seed['letter']['file']
    require(row[8] == 1 and file['filename'] == 'Cover letter.docx' and valid_id(file['fileVersionId'])
            and file['format'] == 'docx' and file['interpretation'] == 'document'
            and file['contentDigest'] == row[7] and file['byteLength'] == len(row[6]) and file['duplicateOf'] is None
            and file['parentVersionId'] is None, 'sourced-cv-letter')
    with cold_db(files['career-documents.sqlite3']) as db:
        header(db, 0x4b444f43, (2,))
        tables(db, ('document_versions', 'document_origins'))
        version = exactly_one(db, 'SELECT operation,token,version_id,filename,format,interpretation,digest,byte_length,bytes,duplicate_of,parent_version_id FROM document_versions')
        require(version == (row[0], row[4], file['fileVersionId'], file['filename'], file['format'], file['interpretation'],
                            row[7], len(row[6]), row[6], None, None), 'sourced-cv-letter')
        require(exactly_one(db, 'SELECT version_id,kind,review_operation,review_digest FROM document_origins') ==
                (file['fileVersionId'], 'generated', operation['operationId'], operation['reviewDigest']), 'sourced-cv-letter')


def check_draft(db, seed, count, head):
    binding = ordered_binding(seed['binding'])
    scope = binding['scope']
    draft_id, context_digest, scope_digest, raw, root, actual_head = exactly_one(db, 'SELECT id,context_key,scope_key,scope,root,head FROM cv_drafts')
    require((draft_id, context_digest, scope_digest, root, actual_head) == (binding['draftId'], digest_json(scope['context']),
            digest_json(scope), seed['root']['operationId'], head), 'sourced-cv-revision')
    native_record(raw, scope)
    records = rows(db, 'SELECT operation,draft,ordinal,record FROM cv_draft_revisions ORDER BY ordinal', count)
    require(len(records) == count, 'sourced-cv-revision')
    revisions = []
    for ordinal, (operation, owner, index, raw) in enumerate(records, 1):
        revision = ordered_revision(decode(raw))
        native_record(raw, revision)
        parent = revisions[-1]['operation'] if revisions else None
        expected_order = fact_order(seed['facts'] if ordinal < 3 else seed['facts'][::-1])
        require((operation, owner, index, revision['ordinal'], revision['parent'], revision['order']) ==
                (revision['operation']['operationId'], draft_id, ordinal, ordinal, parent, expected_order), 'sourced-cv-revision')
        if ordinal == 1:
            require(revision['operation'] == seed['root'] and 'authoredWordingDigest' not in revision, 'sourced-cv-revision')
        else:
            require(revision.get('authoredWordingDigest') == digest_json(expected_overlay(seed))
                    and instant(revisions[-1]['savedAt']) < instant(revision['savedAt']), 'sourced-cv-revision')
        revisions.append(revision)
    require(len({revision['operation']['operationId'] for revision in revisions}) == count
            and revisions[-1]['operation']['operationId'] == head, 'sourced-cv-revision')
    return revisions


@dataclass(frozen=True, repr=False)
class SeedSnapshot:
    receipt: dict
    files: dict
    rows: dict
    first: dict
    base: dict
    digest: str
    root_id: tuple


@dataclass(frozen=True, repr=False)
class DirectSnapshot:
    files: dict
    wording_operation: str
    current_operation: str
    digest: str
    root_id: tuple


MATERIAL_TABLES = ('material_reviews', 'cv_drafts', 'cv_draft_revisions', 'cv_order_saves', 'cv_draft_file_claims')


def materials_schema(db, version):
    expected_tables = set(MATERIAL_TABLES)
    if version == 4:
        expected_tables.update(('cv_wording_saves', 'letter_draft_revisions', 'letter_draft_saves'))
    header(db, 0x4b434d54, (version,))
    tables(db, expected_tables)
    objects = set(rows(db, "SELECT type,name FROM sqlite_schema WHERE sql IS NOT NULL AND name NOT LIKE 'sqlite_%'"))
    require(objects == {('table', name) for name in expected_tables} | {
        ('index', 'cv_drafts_by_context'), ('index', 'cv_order_saves_by_draft')}, 'sourced-cv-schema')


def read_seed(root: Path, receipt: dict) -> SeedSnapshot:
    try:
        seed = copy.deepcopy(receipt)
        checked_seed_receipt(seed)
        root_id = root_identity(root)
        files = collect_snapshot(root, seed=True)
        check_goals_and_facts(files, seed)
        eligibility = check_publications(files, seed)
        with cold_db(files[MATERIALS]) as db:
            materials_schema(db, 2)
            empty(db, 'cv_order_saves')
            empty(db, 'cv_draft_file_claims')
            records = material_rows(db, seed['goalId'], 2)
            base_row = records[seed['root']['operationId']]
            letter_row = records[seed['letter']['operation']['operationId']]
            base = baseline_material(base_row, seed, eligibility, 'cv', seed['root'])
            require(base_row[7] == seed['rootContentDigest'] and base_row[8] == 0, 'sourced-cv-material')
            baseline_material(letter_row, seed, eligibility, 'letter', seed['letter']['operation'])
            first = check_draft(db, seed, 1, seed['root']['operationId'])[0]
        check_letter(files, letter_row, seed)
        require(root_identity(root) == root_id, 'sourced-cv-drift')
        return SeedSnapshot(seed, files, records, first, base, snapshot_digest(files), root_id)
    except (KeyError, TypeError, ValueError, AttributeError, IndexError, RecursionError, OSError):
        raise RecordsFailure('sourced-cv-seed') from None


def read_direct(root: Path, seed: SeedSnapshot) -> DirectSnapshot:
    try:
        require(root_identity(root) == seed.root_id, 'sourced-cv-drift')
        files = collect_snapshot(root)
        require(all(files[name] == seed.files[name] for name in STORES if name != MATERIALS)
                and files[MATERIALS].identity[:5] == seed.files[MATERIALS].identity[:5], 'sourced-cv-drift')
        receipt = seed.receipt
        with cold_db(files[MATERIALS]) as db:
            materials_schema(db, 4)
            for table in ('cv_draft_file_claims', 'letter_draft_revisions', 'letter_draft_saves'):
                empty(db, table)
            head, = exactly_one(db, 'SELECT head FROM cv_drafts')
            first, second, third = check_draft(db, receipt, 3, head)
            require(first == seed.first, 'sourced-cv-revision')
            current = material_rows(db, receipt['goalId'], 4)
            require(all(current[op] == row for op, row in seed.rows.items()), 'sourced-cv-drift')
            second_row = current[second['operation']['operationId']]
            third_row = current[third['operation']['operationId']]
            for ordinal, row, revision in ((2, second_row, second), (3, third_row, third)):
                expected = copy.deepcopy(seed.base)
                facts = receipt['facts'] if ordinal == 2 else receipt['facts'][::-1]
                expected['request']['operationId'] = row[0]
                expected['request']['facts'] = expected_choices(facts)
                expected['facts'] = [ordered_fact(fact) for fact in facts]
                expected['paragraphs'] = expected_paragraphs(facts, revised=True)
                expected['authoredWording'] = expected_overlay(receipt)
                native_record(row[5], expected)
                require(row[2] == revision['operation']['reviewDigest'] and row[8] == 0, 'sourced-cv-material')
            wording_id, draft, digest, raw, outcome = exactly_one(db, 'SELECT request,draft,review_digest,record,outcome FROM cv_wording_saves')
            require(wording_id == second_row[0] and draft == receipt['binding']['draftId'], 'sourced-cv-wording-receipt')
            check_wording_receipt(raw, digest, outcome, receipt, first, second, second_row[7])
            _, request_id, draft, digest, raw, outcome = exactly_one(db, 'SELECT admission,request,draft,payload_digest,record,outcome FROM cv_order_saves')
            require(draft == receipt['binding']['draftId'], 'sourced-cv-order-receipt')
            check_order_receipt(raw, digest, outcome, receipt, second, third, request_id)
        require(root_identity(root) == seed.root_id, 'sourced-cv-drift')
        return DirectSnapshot(files, wording_id, head, snapshot_digest(files), seed.root_id)
    except (KeyError, TypeError, ValueError, AttributeError, IndexError, RecursionError, OSError):
        raise RecordsFailure('sourced-cv-revision') from None


def read_agent(root: Path, direct: DirectSnapshot) -> str:
    try:
        require(root_identity(root) == direct.root_id, 'sourced-cv-drift')
        files = collect_snapshot(root)
        require(files == direct.files and root_identity(root) == direct.root_id, 'sourced-cv-drift')
        return snapshot_digest(files)
    except OSError:
        raise RecordsFailure('sourced-cv-inventory') from None
