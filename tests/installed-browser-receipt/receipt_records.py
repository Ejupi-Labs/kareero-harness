"""Read the retired bakery fixture and bind its one unresolved portal claim."""

from contextlib import closing
from hashlib import sha256
from itertools import islice
import json
import os
from pathlib import Path
import re
import sqlite3
import stat
import time
from uuid import UUID


INVENTORY = 'receipt-record-inventory'
CAMPAIGN = 'receipt-record-campaign'
PACKET = 'receipt-record-packet'
ATTEMPT = 'receipt-record-attempt'
FAILURES = (INVENTORY, CAMPAIGN, PACKET, ATTEMPT)

POSTING = '3e4be417-5d1b-4797-a7fe-48ef6c20f5aa'
IDENTITY = {'authority': 'lever', 'tenant': 'fixture', 'postingId': POSTING}
TITLE = 'Synthetic bakery'
GOAL = TITLE + ' goal'
SOURCE = 'https://jobs.lever.co/fixture/' + POSTING
API = 'https://api.lever.co/v0/postings/fixture/' + POSTING
POST = SOURCE + '/apply'
APPLY = POST + '?source=official#form'
CONTENT = '<p>Weekly hours: 20 hours</p><h2>Requirements</h2><p>None</p>'
FORM = {'action': POST, 'fields': [{'kind': kind, 'required': True} for kind in ('email', 'file')]}
INSPECTION = 'official_application_form_inspection'
PDF = b'%PDF-1.7\nSynthetic CV for the observed form'
FILENAME = 'synthetic.pdf'

# Database identity, schema version and exact cardinality for the producer's cold stores.
# The provided PDF predates generated origins. Only the portal claim enables History.
STORES = {
    'goals': (0, 1, {'goals': 1}),
    'campaigns': (1263752014, 1, {'campaigns': 1, 'reviews': 0, 'attempts': 1, 'requests': 5}),
    'goal-vacancies': (0x4b565343, 1, {'vacancies': 1}),
    'career-documents': (0x4b444f43, 1, {'document_versions': 1}),
    'campaign-document-packets': (0x4b434450, 1, {'packet_selections': 1}),
    'goal-agent': (0x4b474153, 2, {'sessions': 1, 'requests': 3, 'delivery_claims': 0,
                                  'submission_sources': 1, 'history_reviews': 0,
                                  'history_requests': 0, 'history_rows': 0}),
}
OPTIONAL = {'application-actions', 'application-followup', 'prior-application-reports',
            'campaign-reviewed-materials', 'browser-listings', 'manual-listings', 'career-profile',
            'provider-connections', 'provider-connection-action-marker', 'provider-connection-action-lock'}


class RecordFailure(Exception):
    def __init__(self, label):
        self.reason = label if label in FAILURES else INVENTORY
        super().__init__(self.reason)


def need(ok):
    if not ok:
        raise ValueError()


def wire(value):
    # Rust serializes structs in declaration order. Preserve this order for all digests.
    return json.dumps(value, separators=(',', ':'), ensure_ascii=False, allow_nan=False).encode()


def hashed(value):
    return sha256(wire(value)).hexdigest()


def decode(raw):
    need(type(raw) is str and len(raw) <= 256 * 1024)
    value = json.loads(raw)
    # Reject duplicate fields, noncanonical encodings and trailing data.
    need(type(value) is dict and wire(value) == raw.encode())
    return value


def exact(value, expected):
    def canonical(item):
        return json.dumps(item, sort_keys=True, allow_nan=False)
    need(canonical(value) == canonical(expected))


def ids(*values):
    need(len(set(values)) == len(values))
    for value in values:
        item = UUID(value)
        need(item.version == 4 and str(item) == value)


def inventory(root):
    need(root.is_absolute() and root.resolve(strict=True) == root)
    info = root.lstat()
    need(stat.S_ISDIR(info.st_mode) and info.st_uid == os.geteuid() and stat.S_IMODE(info.st_mode) == 0o700)
    entries = list(islice(root.iterdir(), 65))
    need(len(entries) <= 64)
    files = {}
    for entry in entries:
        need(not entry.is_symlink() and not entry.name.endswith(('-wal', '-journal', '-shm'))
             and not entry.name.startswith('goal-agent-turn-')
             and entry.name not in ('application-exports', 'application-history-recovery', 'swiss-listing-access'))
        if entry.suffix == '.sqlite3':
            need(entry.stem in STORES or entry.stem in OPTIONAL)
            saved = entry.lstat()
            need(stat.S_ISREG(saved.st_mode) and saved.st_uid == info.st_uid and saved.st_nlink == 1
                 and stat.S_IMODE(saved.st_mode) == 0o600 and 0 < saved.st_size <= 4 * 1024 * 1024)
            files[entry.stem] = (saved.st_dev, saved.st_ino, saved.st_size, saved.st_ctime_ns, saved.st_mtime_ns)
    need(STORES.keys() <= files.keys())
    return (info.st_dev, info.st_ino), files


def read_tables(root, name, stamp):
    # No SQLite connection to the writable profile, including during initialization.
    with os.fdopen(os.open(root / (name + '.sqlite3'), os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK), 'rb') as source:
        info = os.fstat(source.fileno())
        need((info.st_dev, info.st_ino, info.st_size, info.st_ctime_ns, info.st_mtime_ns) == stamp)
        raw = source.read(info.st_size + 1)
        need(len(raw) == info.st_size)
    with closing(sqlite3.connect(':memory:')) as db:
        db.deserialize(raw)
        db.execute('PRAGMA trusted_schema=OFF')
        db.execute('PRAGMA query_only=ON')
        need(db.execute('PRAGMA quick_check(1)').fetchmany(2) == [('ok',)])
        tables = db.execute("SELECT name,sql FROM sqlite_schema WHERE type='table'").fetchmany(17)
        need(len(tables) <= 16 and all(re.fullmatch('[a-z_]+', key) and sql.startswith('CREATE TABLE ')
                                       for key, sql in tables))
        need(not db.execute("SELECT 1 FROM sqlite_schema WHERE type IN ('trigger','view')").fetchone())
        if name not in STORES:
            for key, _ in tables:
                need(not db.execute(f'SELECT 1 FROM "{key}" LIMIT 1').fetchone())
            return {}
        app, version, counts = STORES[name]
        need(db.execute('PRAGMA application_id').fetchone() == (app,)
             and db.execute('PRAGMA user_version').fetchone() == (version,)
             and {key for key, _ in tables} == counts.keys())
        result = {}
        for key, count in counts.items():
            rows = db.execute(f'SELECT * FROM "{key}" ORDER BY 1').fetchmany(count + 1)
            need(len(rows) == count)
            result[key] = rows
        return result


def campaign(tables, now):
    goal, title, aim, created = tables['goals']['goals'][0]
    need(title == GOAL and aim is None and re.fullmatch(r'\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z', created))
    db = tables['campaigns']
    company, revision, raw, due, used = db['campaigns'][0]
    plan = decode(raw)
    run, owner, current, scheduled, started, status, evidence = db['attempts'][0]
    need(revision == current == used == 1 and owner == company and due == scheduled == started <= now
         and status == 'completed' and type(plan['expiresAt']) is int and now < plan['expiresAt'] <= due + 900)
    need(plan['goalId'] == goal and plan['query'] == 'synthetic bakery' and plan['allowedDomains'] == ['jobs.lever.co']
         and plan['intervalMinutes'] == 15 and plan['maxCandidates'] == plan['maxRuns'] == 1)
    matching = plan['matching']
    need(matching['selectedFacts'] == [] and matching['unknownEvidence'] == 'ask'
         and matching['coverage']['headings'] == ['Requirements'])
    criterion, = matching['criteria']
    need(criterion['key'] == 'hours' and criterion['mode'] == 'required'
         and criterion['rule']['accepted'] == '18 to 22 hours')
    evidence = decode(evidence)
    exact(evidence['leads'], [{'sourceUrl': SOURCE, 'title': TITLE}])
    html, official = evidence['postings']
    ref = dict(goalId=goal, campaignId=company, operationId=run, verificationId=html['id'])
    first = hashed(['job_posting', SOURCE, 'jobs.lever.co'])
    second = hashed(['retained-official-api-v1', ref, 1, first, SOURCE, API, 'lever', 'fixture', POSTING])
    need(html['state'] == 'needs_review' and html['posting'] is None and official['state'] == 'verified')
    exact(official['officialApi'], dict(reference=ref, authority='lever', applyUrl=APPLY))
    requests = {key: (digest, decode(record)) for key, digest, record in db['requests']}
    need(len(requests) == 5)
    for i, (entry, approval, route) in enumerate(((html, first, 'job_posting'), (official, second, 'official_api'))):
        need(entry['approval'] == approval and entry['sourceUrl'] == SOURCE)
        proof = hashed(['campaign-publication-producer-v1', company, run, entry['id'], SOURCE, approval, route])
        token, producer = requests.pop(f'campaign-publication-producer:{run}:{i}')
        need(token == proof)
        exact(producer, dict(verificationId=entry['id'], sourceUrl=SOURCE, approval=approval,
                             route=route, admissionDigest=proof))
    ref = dict(ref, verificationId=official['id'])
    observation = official['observation']
    observed = observation['observedAt']
    need(type(observed) is int and due <= observed <= now and observation['textComplete'] is True
         and observation['version'] == 1)
    body = sha256(CONTENT.encode()).hexdigest()
    text = sha256(observation['text'].encode()).hexdigest()
    version = dict(identity=IDENTITY, verificationId=official['id'], sourceUrl=SOURCE, apiUrl=API,
                   observedAt=observed, responseSha256='d' * 64, contentSha256=body, textSha256=text,
                   title=TITLE, organization=None, location=None)
    exact({k: observation[k] for k in version}, version)
    exact(official['posting'], dict(apiUrl=API, tenant='fixture', postingId=POSTING, title=TITLE,
                                   companyName=None, location=None, responseSha256='d' * 64,
                                   contentSha256=body, observedAt=observed))
    assessment, = (key for key, (_, item) in requests.items() if item['kind'] == 'vacancy_assessment')
    token, receipt = requests.pop(assessment)
    query = dict(version=1, requestId=assessment, campaignId=company, expectedRevision=1,
                 operationId=run, verificationId=official['id'], proposedQuotes=[])
    need(token == hashed(['assess_vacancy', query]) and receipt['version'] == 1)
    decision = receipt['assessment']
    exact(decision['binding'], dict(ref, revision=1))
    exact(decision['observation'], version)
    exact(decision['plan'], matching)
    need(decision['assessmentId'] == assessment and decision['status'] == 'eligible' and decision['holds'] == [])
    finding, = decision['findings']
    need(finding['key'] == 'hours' and finding['mode'] == 'required' and finding['reason'] == 'match'
         and decision['rank'] == 0 and decision['unresolvedCitations'] == [] and 'interpretation' not in decision)
    eligibility = dict(goalId=goal, assessmentId=assessment, vacancySourceIdentity=IDENTITY,
                       observationRevision=version, selectedFacts=[])
    inspection_digest = hashed([INSPECTION, ref, assessment, 1, second, 'd' * 64, body, text, [], None, APPLY])
    inspections = {}
    for key, (digest, row) in requests.items():
        outcome = row['status']
        need(outcome in ('ambiguous', 'observed') and digest == inspection_digest
             and type(row['expiresAt']) is int and observed <= row['expiresAt'] - 60 <= now)
        exact(row, dict(version=1, kind=INSPECTION, reference=ref, assessmentId=assessment, requestId=key,
                        sourceUrl=SOURCE, destination=POST, revision=1, expiresAt=row['expiresAt'],
                        dispatched=True, status=outcome, form=FORM if outcome == 'observed' else None,
                        authorizesSend=False))
        inspections[outcome] = (key, hashed(['official-application-inspection-v1', digest, row]))
    need(set(inspections) == {'ambiguous', 'observed'})
    ids(goal, company, run, html['id'], official['id'], assessment, *requests, plan['connectionId'],
        plan['connectionGeneration'])
    return ref, eligibility, inspections['observed']


def packet(tables, ref, eligibility):
    goal = ref['goalId']
    observation = eligibility['observationRevision']
    at = observation['observedAt']
    timestamp = time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime(at))
    listing = hashed(['lever', 'fixture', POSTING])
    vacancy = sha256(b''.join(len(field).to_bytes(8, 'big') + field.encode()
                              for field in (goal, 'official_campaign', listing))).hexdigest()
    *identity, raw = tables['goal-vacancies']['vacancies'][0]
    need(identity == [goal, 'official_campaign', listing, vacancy, at * 1_000_000_000])
    retained = decode(raw)
    official = dict(IDENTITY, verificationId=ref['verificationId'],
                    responseSha256=observation['responseSha256'], contentSha256=observation['contentSha256'],
                    textSha256=observation['textSha256'])
    source = dict(postingId=POSTING, sourceId='fixture', sourceName='lever', sourceKind='official',
                  sourceUrl=SOURCE, openKey=None, linkStatus='verified', availability='open', freshness=None,
                  observedOpenAt=timestamp, verifiedOpenAt=timestamp, lastSeenAt=timestamp, publishedAt=None,
                  active=None, sourceEnabled=None)
    lead = dict(listingId=listing, title=TITLE, employer=None, locationClass='unknown', locationText=None,
                employmentType=None, jobUrl=SOURCE, jobOpenKey=None, activeInIndex=None, sources=[source],
                matchedLocation=None, countries=[])
    exact(retained, dict(goalId=goal, vacancyId=vacancy, provider='official_campaign', lead=lead,
                         observedAt=timestamp, lastCheckedAt=timestamp, state='observed',
                         lastCheckErrorCode=None, previousObservation=None, officialSource=official))
    evidence = dict(goalId=goal, goalTitle=GOAL, vacancyId=vacancy, listingId=listing, listingTitle=TITLE,
                    provider='official_campaign', postingIndex=0, source=source, observedAt=timestamp,
                    lastCheckedAt=timestamp, referenceState='observed', advertisedType=None, officialSource=official)
    selection = dict(goalId=goal, vacancyId=vacancy, postingIndex=0, revision=hashed(evidence))
    operation, token, version, *data = tables['career-documents']['document_versions'][0]
    digest = sha256(PDF).hexdigest()
    need(data == [FILENAME, 'pdf', 'document', digest, len(PDF), PDF, None, None])
    member = dict(role='cv', fileVersionId=version, filename=FILENAME, contentDigest=digest)
    key, owner, review, state, raw = tables['campaign-document-packets']['packet_selections'][0]
    ids(*ref.values(), eligibility['assessmentId'], operation, token, version, key)
    need(owner == goal and state == 'saved' and review == sha256(raw.encode()).hexdigest())
    exact(decode(raw), dict(campaignId=ref['campaignId'], assessmentId=eligibility['assessmentId'],
                            eligibility=eligibility, selection=selection, source=evidence, members=[member]))
    return dict(packetVersionId=key, reviewDigest=review), member


def request_digest(command, revision, request_id, receipt):
    # RequestBinding uses snake_case, unlike the stored receipt. Each approval
    # covers its own revision. The placement checkpoint has no request row.
    request = dict(request_id=request_id, attempt_id=receipt['attemptId'],
                   expected_revision=revision, review_digest=receipt['reviewDigest'])
    if revision == 0:
        payload = [request, receipt['binding'], receipt['documents']]
    elif revision == 2:
        payload = [request, receipt['binding']]
    else:
        payload = request
    return sha256(wire([command, payload])).digest()


def attempt(db, ref, assessment, inspection, operation, member, observed, now):
    goal, revision, raw = db['sessions'][0]
    need(goal == ref['goalId'] and revision == 4)
    state = decode(raw)
    receipt, = state['companionApplications']
    exact(state, dict(goalId=goal, revision=4, context=dict(note='', selectedVacancyId=None, selectedVacancy=None),
                      plan=[], events=[], vacancies=[], assessment=None, packet=None, applications=[],
                      companionApplications=[receipt], batches=[], turns=[]))
    identifier = receipt['attemptId']
    binding = receipt['binding']
    browser = hashed(['companion-application-v1', binding])
    need(browser != operation['reviewDigest'])
    exact(receipt, dict(attemptId=identifier, reviewDigest=browser, binding=binding,
                        state='uncertain', confirmation=None, documents=[dict(controlId='cv', **member)]))
    disclosures = [
        dict(kind='answer', controlId='email', label='Contact email', value='candidate@example.invalid'),
        dict(kind='document', controlId='cv', label='Resume', fileVersionId=member['fileVersionId'],
             role='cv', filename=FILENAME, mediaType='application/pdf', size=len(PDF), sha256=member['contentDigest']),
    ]
    inspection_id, passive = inspection
    # The short-lived live form may expire during the visit. It never grants
    # another action. Only the original campaign must still be current.
    expires = binding['expiresAt']
    witness = binding['formWitnessDigest']
    need(type(expires) is int and observed <= expires - 90 <= now and re.fullmatch('[0-9a-f]{64}', witness))
    exact(binding, dict(reference=ref, assessmentId=assessment, inspectionId=inspection_id, passiveDigest=passive,
                        campaignRevision=1, controlRevision=0, packet=operation,
                        destinationDigest=sha256(POST.encode()).hexdigest(), formDigest='0' * 64,
                        formWitnessDigest=witness, placementDigest=hashed(['companion-form-placement-v1', disclosures]),
                        expiresAt=expires))
    claim, = db['submission_sources']
    need(tuple(claim) == (hashed(['lever:fixture', POSTING]), sha256(SOURCE.encode()).hexdigest(),
                          identifier, goal, 'portal', 0))
    requests = db['requests']
    ids(*ref.values(), assessment, inspection_id, operation['packetVersionId'], member['fileVersionId'],
        identifier, *(row[0] for row in requests))
    stages = {'reserve_companion_placement': 0, 'approve_companion_application': 2, 'claim_companion_application': 3}
    for key, owner, digest in requests:
        need(owner == goal and type(digest) is bytes)
        command, = (name for name, number in stages.items() if request_digest(name, number, key, receipt) == digest)
        del stages[command]
    need(not stages)
    return identifier, browser


def logical_digest(tables):
    # Bind every loaded row, including the PDF bytes and binary request digests.
    # No SQLite page metadata or incidental preferences enter this comparison.
    def encode_blob(value):
        need(type(value) is bytes)
        return {'blob': value.hex()}
    return sha256(json.dumps(tables, default=encode_blob, sort_keys=True, separators=(',', ':')).encode()).hexdigest()


def read_snapshot(root: Path):
    phase = INVENTORY
    try:
        witness = inventory(root)
        tables = {}
        for name, stamp in witness[1].items():
            records = read_tables(root, name, stamp)
            if name in STORES:
                tables[name] = records
        need(inventory(root) == witness)
        now = int(time.time())
        phase = CAMPAIGN
        ref, eligibility, inspection = campaign(tables, now)
        phase = PACKET
        operation, member = packet(tables, ref, eligibility)
        phase = ATTEMPT
        identifier, browser = attempt(tables['goal-agent'], ref, eligibility['assessmentId'], inspection,
                                      operation, member, eligibility['observationRevision']['observedAt'], now)
        expected = dict(goalId=ref['goalId'], campaignId=ref['campaignId'], assessmentId=eligibility['assessmentId'],
                        publicationId=POSTING, packetVersionId=operation['packetVersionId'],
                        operationId=ref['operationId'], attemptId=identifier, fileVersionId=member['fileVersionId'],
                        fileSha256=member['contentDigest'], browserDigest=browser, packetDigest=operation['reviewDigest'])
        return expected, logical_digest(tables)
    except (OSError, sqlite3.Error, ValueError, TypeError, IndexError, KeyError, AttributeError,
            OverflowError, RuntimeError):
        raise RecordFailure(phase) from None
