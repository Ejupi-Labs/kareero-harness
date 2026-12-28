"""Small private SQLite fixtures. No installed profile, native calls or browser."""

from contextlib import closing
from hashlib import sha256
import json
from pathlib import Path
import sqlite3
import tempfile
import time
import unittest
from unittest.mock import patch

import receipt_records as reader


NOW = 1770000000
GOAL, CAMPAIGN, OP, FIRST, VERIFIED, ASSESSMENT, PROBE, INSPECTION, FILE, PACKET, ATTEMPT, IMPORT, TOKEN, \
    LINK, GENERATION, PLACE, APPROVE, CLAIM = [f'887edd37-bdee-4171-9847-{n:012d}' for n in range(18)]
TITLE = 'Synthetic bakery'
POSTING = '3e4be417-5d1b-4797-a7fe-48ef6c20f5aa'
SOURCE = 'https://jobs.lever.co/fixture/' + POSTING
POST = SOURCE + '/apply'
APPLY = POST + '?source=official#form'
API = 'https://api.lever.co/v0/postings/fixture/' + POSTING
ID = dict(authority='lever', tenant='fixture', postingId=POSTING)
REF = dict(goalId=GOAL, campaignId=CAMPAIGN, operationId=OP, verificationId=VERIFIED)
PDF = b'%PDF-1.7\nSynthetic CV for the observed form'
DIGEST = sha256(PDF).hexdigest()
MEMBER = dict(role='cv', fileVersionId=FILE, filename='synthetic.pdf', contentDigest=DIGEST)


def encode(value):
    return json.dumps(value, separators=(',', ':'))


def digest(value):
    return sha256(encode(value).encode()).hexdigest()


def fixture():
    # Keep the publisher, assessment and two different form inspection results distinct.
    rows = {name: {table: [] for table in counts} for name, (_, _, counts) in reader.STORES.items()}
    at = time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime(NOW))
    rows['goals']['goals'] = [[GOAL, TITLE + ' goal', None, at[:-1] + '.000Z']]
    db = rows['campaigns']
    matching = dict(criteria=[dict(key='hours', mode='required', rule=dict(accepted='18 to 22 hours'))],
                    selectedFacts=[], unknownEvidence='ask', coverage=dict(headings=['Requirements']))
    plan = dict(goalId=GOAL, connectionId=LINK, connectionGeneration=GENERATION, query='synthetic bakery',
                allowedDomains=['jobs.lever.co'], maxCandidates=1, intervalMinutes=15, maxRuns=1,
                expiresAt=NOW+900, matching=matching)
    db['campaigns'] = [[CAMPAIGN, 1, encode(plan), NOW, 1]]
    parent = dict(REF, verificationId=FIRST)
    first = digest(['job_posting', SOURCE, 'jobs.lever.co'])
    second = digest(['retained-official-api-v1', parent, 1, first, SOURCE, API, 'lever', 'fixture', POSTING])
    body = sha256(b'<p>Weekly hours: 20 hours</p><h2>Requirements</h2><p>None</p>').hexdigest()
    words = 'Weekly hours: 20 hours\nRequirements\nNone'
    text = sha256(words.encode()).hexdigest()
    version = dict(identity=ID, verificationId=VERIFIED, sourceUrl=SOURCE, apiUrl=API, observedAt=NOW,
                   responseSha256='d'*64, contentSha256=body, textSha256=text, title=TITLE,
                   organization=None, location=None)
    posting = dict(apiUrl=API, tenant='fixture', postingId=POSTING, title=TITLE, companyName=None,
                   location=None, responseSha256='d'*64, contentSha256=body, observedAt=NOW)
    evidence = dict(leads=[dict(sourceUrl=SOURCE, title=TITLE)], postings=[
        dict(id=FIRST, approval=first, sourceUrl=SOURCE, state='needs_review', posting=None),
        dict(id=VERIFIED, approval=second, sourceUrl=SOURCE, state='verified', posting=posting,
             observation=dict(version, textComplete=True, version=1, text=words),
             officialApi=dict(reference=parent, authority='lever', applyUrl=APPLY))])
    db['attempts'] = [[OP, CAMPAIGN, 1, NOW, NOW, 'completed', encode(evidence)]]
    for i, (key, approval, route) in enumerate(((FIRST, first, 'job_posting'), (VERIFIED, second, 'official_api'))):
        proof = digest(['campaign-publication-producer-v1', CAMPAIGN, OP, key, SOURCE, approval, route])
        producer = dict(verificationId=key, sourceUrl=SOURCE, approval=approval, route=route, admissionDigest=proof)
        db['requests'].append([f'campaign-publication-producer:{OP}:{i}', proof, encode(producer)])
    query = dict(version=1, requestId=ASSESSMENT, campaignId=CAMPAIGN, expectedRevision=1,
                 operationId=OP, verificationId=VERIFIED, proposedQuotes=[])
    decision = dict(assessmentId=ASSESSMENT, binding=dict(REF, revision=1), observation=version,
                    plan=matching, status='eligible', rank=0, holds=[], unresolvedCitations=[],
                    findings=[dict(key='hours', mode='required', reason='match')])
    db['requests'].append([ASSESSMENT, digest(['assess_vacancy', query]),
                           encode(dict(version=1, kind='vacancy_assessment', assessment=decision))])
    kind = 'official_application_form_inspection'
    target = digest([kind, REF, ASSESSMENT, 1, second, 'd'*64, body, text, [], None, APPLY])
    form = dict(action=POST, fields=[dict(kind='email', required=True), dict(kind='file', required=True)])
    for key, status, controls in ((PROBE, 'ambiguous', None), (INSPECTION, 'observed', form)):
        inspection = dict(version=1, kind=kind, reference=REF, assessmentId=ASSESSMENT, requestId=key,
                          sourceUrl=SOURCE, destination=POST, revision=1, expiresAt=NOW+60,
                          dispatched=True, status=status, form=controls, authorizesSend=False)
        db['requests'].append([key, target, encode(inspection)])
    passive = digest(['official-application-inspection-v1', target, inspection])

    listing = digest(['lever', 'fixture', POSTING])
    h = sha256()
    for part in (GOAL, 'official_campaign', listing):
        h.update(len(part).to_bytes(8, 'big'))
        h.update(part.encode())
    vacancy = h.hexdigest()
    official = dict(ID, verificationId=VERIFIED, responseSha256='d'*64, contentSha256=body, textSha256=text)
    source = dict(postingId=POSTING, sourceId='fixture', sourceName='lever', sourceKind='official', sourceUrl=SOURCE,
                  openKey=None, linkStatus='verified', availability='open', freshness=None, observedOpenAt=at,
                  verifiedOpenAt=at, lastSeenAt=at, publishedAt=None, active=None, sourceEnabled=None)
    lead = dict(listingId=listing, title=TITLE, employer=None, locationClass='unknown', locationText=None,
                employmentType=None, jobUrl=SOURCE, jobOpenKey=None, activeInIndex=None, sources=[source],
                matchedLocation=None, countries=[])
    adopted = dict(goalId=GOAL, vacancyId=vacancy, provider='official_campaign', lead=lead, observedAt=at,
                   lastCheckedAt=at, state='observed', lastCheckErrorCode=None, previousObservation=None,
                   officialSource=official)
    rows['goal-vacancies']['vacancies'] = [[GOAL, 'official_campaign', listing, vacancy, NOW*10**9, encode(adopted)]]
    rows['career-documents']['document_versions'] = [
        [IMPORT, TOKEN, FILE, 'synthetic.pdf', 'pdf', 'document', DIGEST, len(PDF), PDF, None, None]]
    evidence = dict(goalId=GOAL, goalTitle=TITLE+' goal', vacancyId=vacancy, listingId=listing, listingTitle=TITLE,
                    provider='official_campaign', postingIndex=0, source=source, observedAt=at, lastCheckedAt=at,
                    referenceState='observed', advertisedType=None, officialSource=official)
    eligibility = dict(goalId=GOAL, assessmentId=ASSESSMENT, vacancySourceIdentity=ID,
                       observationRevision=version, selectedFacts=[])
    selection = dict(goalId=GOAL, vacancyId=vacancy, postingIndex=0, revision=digest(evidence))
    packet = dict(campaignId=CAMPAIGN, assessmentId=ASSESSMENT, eligibility=eligibility, selection=selection,
                  source=evidence, members=[MEMBER])
    rows['campaign-document-packets']['packet_selections'] = [[PACKET, GOAL, digest(packet), 'saved', encode(packet)]]

    agent = rows['goal-agent']
    disclosures = [dict(kind='answer', controlId='email', label='Contact email', value='candidate@example.invalid'),
                   dict(kind='document', controlId='cv', label='Resume', fileVersionId=FILE, role='cv',
                        filename='synthetic.pdf', mediaType='application/pdf', size=len(PDF), sha256=DIGEST)]
    binding = dict(reference=REF, assessmentId=ASSESSMENT, inspectionId=INSPECTION, passiveDigest=passive,
                   campaignRevision=1, controlRevision=0, packet=dict(packetVersionId=PACKET, reviewDigest=digest(packet)),
                   destinationDigest=sha256(POST.encode()).hexdigest(), formDigest='0'*64, formWitnessDigest='b'*64,
                   placementDigest=digest(['companion-form-placement-v1', disclosures]), expiresAt=NOW+90)
    browser = digest(['companion-application-v1', binding])
    files = [dict(controlId='cv', **MEMBER)]
    receipt = dict(attemptId=ATTEMPT, reviewDigest=browser, binding=binding, state='uncertain',
                   confirmation=None, documents=files)
    state = dict(goalId=GOAL, revision=4, context=dict(note='', selectedVacancyId=None, selectedVacancy=None),
                 plan=[], events=[], vacancies=[], assessment=None, packet=None, applications=[],
                 companionApplications=[receipt], batches=[], turns=[])
    agent['sessions'] = [[GOAL, 4, encode(state)]]
    agent['submission_sources'] = [[digest(['lever:fixture', POSTING]), sha256(SOURCE.encode()).hexdigest(),
                                    ATTEMPT, GOAL, 'portal', 0]]
    for key, command, revision in ((PLACE, 'reserve_companion_placement', 0),
                                   (APPROVE, 'approve_companion_application', 2),
                                   (CLAIM, 'claim_companion_application', 3)):
        request = dict(request_id=key, attempt_id=ATTEMPT, expected_revision=revision, review_digest=browser)
        payload = {0: [request, binding, files], 2: [request, binding], 3: request}[revision]
        agent['requests'].append([key, GOAL, bytes.fromhex(digest([command, payload]))])
    return rows


def write_fixture(root, rows):
    for name, tables in rows.items():
        path = root / (name + '.sqlite3')
        with closing(sqlite3.connect(path)) as db:
            app, version, _ = reader.STORES[name]
            db.execute(f'PRAGMA application_id={app}')
            db.execute(f'PRAGMA user_version={version}')
            for table, records in tables.items():
                fields = ','.join(f'c{i}' for i in range(len(records[0]) if records else 1))
                db.execute(f'CREATE TABLE {table}({fields})')
                for row in records:
                    db.execute(f'INSERT INTO {table} VALUES ({",".join("?" for _ in row)})', row)
            db.commit()
        path.chmod(0o600)


class SnapshotTests(unittest.TestCase):
    def read(self, root, now=NOW):
        with patch.object(reader.time, 'time', return_value=now):
            return reader.read_snapshot(root)

    def rejected(self, rows, label):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder).resolve()
            write_fixture(root, rows)
            with self.assertRaises(reader.RecordFailure) as raised:
                self.read(root)
            self.assertEqual(str(raised.exception), label)

    def test_exact_cold_receipt_remains_readable_after_form_expires(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder).resolve()
            write_fixture(root, fixture())
            before = {path: path.read_bytes() for path in root.iterdir()}
            result = self.read(root)
            expected, fingerprint = result
            self.assertEqual(set(expected), {'goalId','campaignId','assessmentId','publicationId','packetVersionId',
                                            'operationId','attemptId','fileVersionId','fileSha256','browserDigest','packetDigest'})
            self.assertEqual((expected['publicationId'], expected['attemptId'], expected['fileSha256']),
                             (POSTING, ATTEMPT, DIGEST))
            self.assertNotEqual(expected['browserDigest'], expected['packetDigest'])
            self.assertRegex(fingerprint, '^[a-f0-9]{64}$')
            self.assertEqual(self.read(root, NOW+899), result)
            self.assertEqual({path: path.read_bytes() for path in root.iterdir()}, before)
            with self.assertRaisesRegex(reader.RecordFailure, reader.CAMPAIGN):
                self.read(root, NOW+900)

    def test_rejects_duplicate_rows_and_extra_effects(self):
        for db, table in [('goal-agent', 'submission_sources'), ('career-documents', 'document_versions'),
                          ('campaigns', 'requests'), ('campaign-document-packets', 'packet_selections')]:
            rows = fixture()
            entries = rows[db][table]
            entries.append(entries[0])
            self.rejected(rows, reader.INVENTORY)
        rows = fixture()
        rows['goal-agent']['history_rows'] = [['other']]
        self.rejected(rows, reader.INVENTORY)

    def test_wrong_assessment_publication_or_plan(self):
        for token in ('vacancy_assessment', 'eligible', 'observed', VERIFIED):
            rows = fixture()
            for item in rows['campaigns']['requests']:
                item[2] = item[2].replace(token, 'wrong')
            self.rejected(rows, reader.CAMPAIGN)
        rows = fixture()
        rows['campaigns']['campaigns'][0][1] = 2
        self.rejected(rows, reader.CAMPAIGN)

    def test_cannot_substitute_document_packet_or_adoption(self):
        for db, table, column, value in [('career-documents', 'document_versions', 8, PDF[:-1]+b'!'),
                                         ('career-documents', 'document_versions', 2, LINK),
                                         ('goal-vacancies', 'vacancies', 3, '0'*64),
                                         ('campaign-document-packets', 'packet_selections', 2, '0'*64),
                                         ('campaign-document-packets', 'packet_selections', 3, 'reviewed')]:
            rows = fixture()
            rows[db][table][0][column] = value
            self.rejected(rows, reader.PACKET)

    def test_changed_claim_or_request_does_not_count(self):
        for index, value in enumerate(('f'*64, None, LINK, GENERATION, 'mail', 1)):
            rows = fixture()
            rows['goal-agent']['submission_sources'][0][index] = value
            self.rejected(rows, reader.ATTEMPT)
        for i in range(3):
            rows = fixture()
            rows['goal-agent']['requests'][i][2] = bytes(32)
            self.rejected(rows, reader.ATTEMPT)

    def test_no_confirmation_duplicate_or_crossed_attempt(self):
        for label in ('confirmation', 'attempt', 'extra', 'state', 'file', 'binding', 'repeated-key'):
            rows = fixture()
            session = rows['goal-agent']['sessions'][0]
            state = json.loads(session[2])
            receipt = state['companionApplications'][0]
            if label == 'confirmation':
                receipt['confirmation'] = {'providerReference':'hidden'}
            elif label == 'attempt':
                receipt['attemptId'] = LINK
            elif label == 'extra':
                state['companionApplications'].append(receipt)
            elif label == 'state':
                receipt['state'] = 'confirmed'
            elif label == 'file':
                receipt['documents'][0]['fileVersionId'] = TOKEN
            elif label == 'binding':
                receipt['binding']['packet']['packetVersionId'] = LINK
                receipt['reviewDigest'] = digest(['companion-application-v1', receipt['binding']])
            session[2] = encode(state)
            if label == 'repeated-key':
                session[2] = '{"revision":4,' + session[2][1:]
            self.rejected(rows, reader.ATTEMPT)

    def test_logical_digest_detects_record_and_raw_document_drift(self):
        rows = fixture()
        original = reader.logical_digest(rows)
        rows['career-documents']['document_versions'][0][8] = PDF+b'x'
        self.assertNotEqual(reader.logical_digest(rows), original)
        rows = fixture()
        rows['goals']['goals'][0][3] += 'x'
        self.assertNotEqual(reader.logical_digest(rows), original)

    def test_inventory_refuses_link_or_live_sidecar(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder).resolve()
            write_fixture(root, fixture())
            extra = root/'goals.sqlite3-wal'
            extra.touch()
            with self.assertRaisesRegex(reader.RecordFailure, reader.INVENTORY):
                self.read(root)
            extra.unlink()
            extra.symlink_to(root/'goals.sqlite3')
            with self.assertRaisesRegex(reader.RecordFailure, reader.INVENTORY):
                self.read(root)
