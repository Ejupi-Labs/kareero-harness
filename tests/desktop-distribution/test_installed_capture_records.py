"""Synthetic controls for the closed Browser application record and Word pair."""

import sqlite3
from contextlib import closing
import unittest

import installed_capture_records as capture_records
from installed_capture_records import (CONTRIBUTION, MOTIVATION, SOURCE, confirm_export, confirm_selection,
                                       export_receipts, snapshot, verified_exports)
from installed_inbox_receipts import SEARCH, VerificationError, decode, encoded, sha
from test_installed_inbox_receipts import (ASSESSMENT_ID, CHECK, FIRST, GOAL_ID, OTHER_ID, SECOND,
                                          TIME, assessment, vacancy)
import test_installed_inbox_receipts as inbox_fixture
from test_installed_packet_records import Fixture as WordFixture, database, identifier


FACT, PACKET, SEARCH_ID, CHOICE_ID, SEARCH_EVENT, CHOICE_EVENT = map(identifier, range(1, 7))
PACKET_CHOICE, PACKET_EVENT = map(identifier, range(9, 11))
LATER_SEARCH, LATER_EVENT = map(identifier, range(20, 22))


class CaptureControls(unittest.TestCase):
    def setUp(self):
        fixture = inbox_fixture.ColdStoreControls()
        fixture.setUp()
        self.addCleanup(fixture.doCleanups)
        self.root = fixture.root
        (self.root / 'goal-agent.sqlite3').unlink()
        fact = {'id': FACT, 'kind': 'project', 'contribution': CONTRIBUTION, 'source': SOURCE,
                'revision': FACT, 'confirmedAt': TIME}
        payload = b'kareero-profile-fact-v1\0' + b''.join(len(field.encode()).to_bytes(8, 'big') + field.encode()
                                                          for field in ('project', CONTRIBUTION, SOURCE))
        database(self.root / 'career-profile.sqlite3', 0, 1, [
            ('CREATE TABLE profile_facts(id,kind,contribution,source,revision,confirmed_at)', ()),
            ('CREATE TABLE profile_receipts(request_id,fact_id,base_revision,result_revision,confirmed_at,payload_digest)', ()),
            ('INSERT INTO profile_facts VALUES(?,?,?,?,?,?)', tuple(fact.values())),
            ('INSERT INTO profile_receipts VALUES(?,?,?,?,?,?)', (FACT, FACT, None, FACT, TIME, bytes.fromhex(sha(payload)))),
        ])
        reviewed_assessment = assessment()
        self.documents = {
            'cv': [{'style': style, 'text': text} for style, text in (
                ('title', 'Curriculum vitae'), ('heading', SECOND.title), ('heading', 'Project'), ('body', CONTRIBUTION))],
            'letter': [{'style': 'title', 'text': 'Application for ' + SECOND.title}] + [
                {'style': 'body', 'text': text} for text in ('Dear hiring team,', MOTIVATION, CONTRIBUTION,
                                                           'Thank you for considering my application.')],
        }
        reviewed = {'draft': {'selection': reviewed_assessment['request']['draft']['selection'], 'baseVersion': 0,
                             'name': '', 'contact': '', 'narrative': MOTIVATION, 'narrativeApproved': True,
                             'facts': [{'id': FACT, 'revision': FACT, 'cv': CONTRIBUTION, 'letter': CONTRIBUTION,
                                        'wordingApproved': True}]}, 'source': reviewed_assessment['preview']['source'],
                    'facts': [fact], 'reviewedAt': TIME, 'documents': self.documents}
        self.packet = {'operation': {'goalId': GOAL_ID, 'vacancyId': SECOND.vacancy_id, 'operationId': PACKET,
                                     'digest': sha(encoded(reviewed))}, 'version': 1, 'savedAt': TIME, 'reviewed': reviewed}
        database(self.root / 'application-packets.sqlite3', 0x4B504B54, 1, [
            ('CREATE TABLE packet_versions(operation,goal,vacancy,version,record)', ()),
            ('INSERT INTO packet_versions VALUES(?,?,?,?,?)', (PACKET, GOAL_ID, SECOND.vacancy_id, 1, encoded(self.packet).decode())),
        ])

    def change(self, name, query, values=()):
        with closing(sqlite3.connect(self.root / name)) as db, db:
            db.execute(query, values)

    def initial(self):
        return snapshot(self.root, FIRST, SECOND, checks=(CHECK,), assessment_saved_at=TIME, packet_saved_at=TIME)

    def finish(self, original):
        confirm_export(self.root, FIRST, SECOND, original, checks=(CHECK,), assessment_saved_at=TIME, packet_saved_at=TIME)

    def finish_selection(self, original, receipts):
        confirm_selection(self.root, FIRST, SECOND, original, receipts, checks=(CHECK,),
                          assessment_saved_at=TIME, packet_saved_at=TIME)

    def agent(self, selected=SECOND):
        events = [{'id': event, 'kind': kind, 'detail': detail, 'createdAt': TIME} for event, kind, detail in (
            (SEARCH_EVENT, 'vacancies_searched', 'The search covered saved vacancies for this goal.'),
            (CHOICE_EVENT, 'vacancy_selected', 'Kareero joined a saved vacancy and its source to this goal.'))]
        state = {'goalId': GOAL_ID, 'revision': 2, 'context': {'note': '', 'selectedVacancyId': selected.vacancy_id,
                 'selectedVacancy': vacancy(selected)}, 'plan': [], 'events': events,
                 'vacancies': [vacancy(FIRST), vacancy(SECOND)], 'assessment': None, 'packet': None,
                 'applications': [], 'batches': [], 'turns': []}
        database(self.root / 'goal-agent.sqlite3', 0x4b474153, 1, [
            ('CREATE TABLE sessions(goal_id,revision,state)', ()), ('CREATE TABLE requests(id,goal_id,digest)', ()),
            ('CREATE TABLE delivery_claims(delivery_key,attempt_id,goal_id)', ()),
            ('INSERT INTO sessions VALUES(?,?,?)', (GOAL_ID, 2, encoded(state).decode())),
        ])
        for number, request, action in ((0, SEARCH_ID, {'kind': 'search_saved_vacancies', 'terms': SEARCH}),
                                         (1, CHOICE_ID, {'kind': 'record_vacancy_search', 'vacancyId': selected.vacancy_id})):
            value = {'goalId': GOAL_ID, 'requestId': request, 'expectedRevision': number, 'action': action}
            self.change('goal-agent.sqlite3', 'INSERT INTO requests VALUES(?,?,?)',
                        (request, GOAL_ID, bytes.fromhex(sha(encoded(['update', value])))))

    def select_packet(self, operation=PACKET, fact_revision=FACT):
        with closing(sqlite3.connect(self.root / 'goal-agent.sqlite3')) as db, db:
            state = decode(db.execute('SELECT state FROM sessions').fetchone()[0])
            state['revision'] = 3
            state['packet'] = {'vacancyId': SECOND.vacancy_id, 'operationId': operation, 'version': 1,
                               'facts': [{'id': FACT, 'revision': fact_revision}], 'draft': None}
            state['events'].append({'id': PACKET_EVENT, 'kind': 'packet_selected',
                                    'detail': 'Kareero bound the exact saved packet version.', 'createdAt': TIME})
            db.execute('UPDATE sessions SET revision=3,state=?', (encoded(state).decode(),))
            action = {'kind': 'use_reviewed_packet', 'vacancyId': SECOND.vacancy_id, 'packetOperationId': operation}
            value = {'goalId': GOAL_ID, 'requestId': PACKET_CHOICE, 'expectedRevision': 2, 'action': action}
            db.execute('INSERT INTO requests VALUES(?,?,?)',
                       (PACKET_CHOICE, GOAL_ID, bytes.fromhex(sha(encoded(['update', value])))))

    def exports(self, swap=False):
        parent = self.root / 'application-exports' / 'packet-synthetic' / 'Version 1'
        parent.mkdir(parents=True, mode=0o700)
        parent.parent.chmod(0o700)
        parent.parent.parent.chmod(0o700)
        for kind, filename in (('cv', 'CV.docx'), ('letter', 'Cover letter.docx')):
            selected = ('letter' if kind == 'cv' else 'cv') if swap else kind
            WordFixture.word(parent / filename, self.documents[selected])
        return parent

    def first_fact_original(self):
        reviewed = self.packet['reviewed']
        reviewed['draft'].update(name='Synthetic Applicant', contact='Practice contact')
        self.documents['cv'][:1] = [{'style': 'title', 'text': 'Synthetic Applicant'},
                                   {'style': 'body', 'text': 'Practice contact'}]
        self.documents['letter'] += [{'style': 'body', 'text': value} for value in ('Synthetic Applicant', 'Practice contact')]
        self.packet['operation']['digest'] = sha(encoded(reviewed))
        self.change('application-packets.sqlite3', 'UPDATE packet_versions SET record=?', (encoded(self.packet).decode(),))
        self.agent()
        return snapshot(self.root, FIRST, SECOND, checks=(CHECK,), first_fact=True)

    def test_first_fact_capture_binds_original_agent_requests_and_new_documents_across_cold_returns(self):
        with self.assertRaises(VerificationError):
            snapshot(self.root, FIRST, SECOND, checks=(CHECK,), first_fact=True)
        original = self.first_fact_original()
        self.assertEqual(original.cv[:2], (('title', 'Synthetic Applicant'), ('body', 'Practice contact')))
        self.assertEqual(original.letter[-2:], (('body', 'Synthetic Applicant'), ('body', 'Practice contact')))
        self.exports()
        confirm_export(self.root, FIRST, SECOND, original, checks=(CHECK,), first_fact=True)
        receipts, identity = verified_exports(self.root, original)
        self.select_packet()
        confirm_selection(self.root, FIRST, SECOND, original, receipts, checks=(CHECK,), export_identity=identity,
                          first_fact=True)
        replacement = identifier(99)
        request = {'goalId': GOAL_ID, 'requestId': replacement, 'expectedRevision': 0,
                   'action': {'kind': 'search_saved_vacancies', 'terms': SEARCH}}
        self.change('goal-agent.sqlite3', 'UPDATE requests SET id=?,digest=? WHERE id=?',
                    (replacement, bytes.fromhex(sha(encoded(['update', request]))), SEARCH_ID))
        with self.assertRaises(VerificationError):
            confirm_selection(self.root, FIRST, SECOND, original, receipts, checks=(CHECK,), first_fact=True)

    def search_after_selection(self, *, terms='laboratoire', revision=3):
        with closing(sqlite3.connect(self.root / 'goal-agent.sqlite3')) as db, db:
            state = decode(db.execute('SELECT state FROM sessions').fetchone()[0])
            state['revision'] = 4
            state['events'].append({'id': LATER_EVENT, 'kind': 'vacancies_searched',
                                    'detail': 'The search covered saved vacancies for this goal.', 'createdAt': TIME})
            db.execute('UPDATE sessions SET revision=4,state=?', (encoded(state).decode(),))
            value = {'goalId': GOAL_ID, 'requestId': LATER_SEARCH, 'expectedRevision': revision,
                     'action': {'kind': 'search_saved_vacancies', 'terms': terms}}
            db.execute('INSERT INTO requests VALUES(?,?,?)', (LATER_SEARCH, GOAL_ID, bytes.fromhex(sha(encoded(['update', value])))))

    def search_fixture(self):
        original = self.first_fact_original()
        self.exports()
        confirm_export(self.root, FIRST, SECOND, original, checks=(CHECK,), first_fact=True)
        receipts, identity = verified_exports(self.root, original)
        self.select_packet()
        before = confirm_selection(self.root, FIRST, SECOND, original, receipts, checks=(CHECK,),
                                   export_identity=identity, first_fact=True)
        return original, receipts, identity, before

    def reviewed_export(self, first, session='packet-reviewed'):
        second = first.parent.parent / session / 'Version 1'
        second.parent.mkdir(mode=0o700)
        second.mkdir(mode=0o700)
        for original in first.iterdir():
            copy = second / original.name
            copy.write_bytes(original.read_bytes())
            copy.chmod(0o600)
        return second

    def reviewed_visit(self):
        original, receipts, identity, before = self.search_fixture()
        self.search_after_selection()
        first = self.root / 'application-exports' / 'packet-synthetic' / 'Version 1'

        def verify(**kwargs):
            capture_records.confirm_after_search(self.root, FIRST, SECOND, original, receipts,
                                                 checks=(CHECK,), export_identity=identity,
                                                 before_search=before, **kwargs)
        return first, verify

    def test_explicit_reviewed_copy_matches_the_fresh_folder_without_using_it_to_select(self):
        first, verify = self.reviewed_visit()
        verify()
        with self.assertRaises(VerificationError):
            verify(reviewed_folder=None)
        second = self.reviewed_export(first)
        before = {p.relative_to(self.root): p.read_bytes() for p in self.root.rglob('*') if p.is_file()}
        verify(reviewed_folder=str(second))
        for wrong in (None, '', second, str(first), str(second.parent), second.name,
                      str(second.parent) + '/./Version 1', str(second) + '/',
                      str(second) + '\n' + str(first)):
            with self.subTest(kind=type(wrong).__name__), self.assertRaises(VerificationError) as error:
                verify(reviewed_folder=wrong)
            self.assertEqual(str(error.exception), 'capture-or-word-pair-unconfirmed')
        with self.assertRaises(VerificationError):
            verify()
        self.assertEqual(before, {p.relative_to(self.root): p.read_bytes() for p in self.root.rglob('*') if p.is_file()})

    def test_reviewed_export_refuses_partial_nonprivate_or_additional_entries(self):
        first, verify = self.reviewed_visit()
        second = self.reviewed_export(first)
        verify(reviewed_folder=str(second))
        document = second / 'CV.docx'
        valid = document.read_bytes()
        document.unlink()
        with self.assertRaises(VerificationError):
            verify(reviewed_folder=str(second))
        document.write_bytes(valid + b'mismatched saved bytes')
        document.chmod(0o600)
        with self.assertRaises(VerificationError):
            verify(reviewed_folder=str(second))
        WordFixture.word(document, [{'style': 'title', 'text': 'CV from the same-title neighbour'}])
        with self.assertRaises(VerificationError):
            verify(reviewed_folder=str(second))
        document.unlink()
        document.hardlink_to(first / 'CV.docx')
        with self.assertRaises(VerificationError):
            verify(reviewed_folder=str(second))
        document.unlink()
        document.symlink_to(first / 'CV.docx')
        with self.assertRaises(VerificationError):
            verify(reviewed_folder=str(second))
        document.unlink()
        document.write_bytes(valid)
        document.chmod(0o600)
        second.chmod(0o755)
        with self.assertRaises(VerificationError):
            verify(reviewed_folder=str(second))
        second.chmod(0o700)
        stage = second.parent / '.writing'
        stage.mkdir(mode=0o700)
        with self.assertRaises(VerificationError):
            verify(reviewed_folder=str(second))
        stage.rmdir()
        verify(reviewed_folder=str(second))
        self.reviewed_export(first, 'packet-additional')
        with self.assertRaises(VerificationError):
            verify(reviewed_folder=str(second))

    def test_reviewed_export_keeps_the_original_directory_and_both_files(self):
        first, verify = self.reviewed_visit()
        second = self.reviewed_export(first)
        verify(reviewed_folder=str(second))
        changed = first / 'Cover letter.docx'
        original_bytes = changed.read_bytes()
        changed.write_bytes(original_bytes + b'changed')
        with self.assertRaises(VerificationError):
            verify(reviewed_folder=str(second))
        changed.write_bytes(original_bytes)
        verify(reviewed_folder=str(second))
        held = first.rename(first.with_name('before-replacement'))
        first.mkdir(mode=0o700)
        for file in held.iterdir():
            file.rename(first / file.name)
        held.rmdir()
        with self.assertRaises(VerificationError):
            verify(reviewed_folder=str(second))

    def test_new_search_requires_exact_prior_three_events_and_only_one_distinct_query(self):
        original, receipts, identity, before = self.search_fixture()
        def verify(**kwargs):
            capture_records.confirm_after_search(self.root, FIRST, SECOND, original, receipts, checks=(CHECK,),
                                 export_identity=identity, before_search=before, **kwargs)
        with self.assertRaises(VerificationError):
            verify()
        agent = self.root / 'goal-agent.sqlite3'
        three = agent.read_bytes()
        for options in ({'terms': SEARCH}, {'terms': 'unrelated'}, {'revision': 2}):
            self.search_after_selection(**options)
            with self.assertRaises(VerificationError):
                verify()
            agent.write_bytes(three)
        self.search_after_selection()
        four = agent.read_bytes()
        all_files = {p.relative_to(self.root): p.read_bytes() for p in self.root.rglob('*') if p.is_file()}
        verify()
        self.assertEqual(all_files, {p.relative_to(self.root): p.read_bytes() for p in self.root.rglob('*') if p.is_file()})
        with self.assertRaises(VerificationError):
            confirm_selection(self.root, FIRST, SECOND, original, receipts, checks=(CHECK,), first_fact=True)
        with self.assertRaises(VerificationError):
            capture_records.confirm_after_search(self.root, FIRST, SECOND, original, receipts, checks=(CHECK,), export_identity=identity)

        # A substitute prior event or request may look individually genuine.
        # The closed three-event witness must still identify the originals.
        with closing(sqlite3.connect(agent)) as db, db:
            state = decode(db.execute('SELECT state FROM sessions').fetchone()[0])
            state['events'][2]['id'] = identifier(33)
            db.execute('UPDATE sessions SET state=?', (encoded(state).decode(),))
        with self.assertRaises(VerificationError):
            verify()
        agent.write_bytes(four)
        replacement = identifier(34)
        value = {'goalId': GOAL_ID, 'requestId': replacement, 'expectedRevision': 2,
                 'action': {'kind': 'use_reviewed_packet', 'vacancyId': SECOND.vacancy_id, 'packetOperationId': PACKET}}
        self.change('goal-agent.sqlite3', 'UPDATE requests SET id=?,digest=? WHERE id=?',
                    (replacement, bytes.fromhex(sha(encoded(['update', value]))), PACKET_CHOICE))
        with self.assertRaises(VerificationError):
            verify()
        agent.write_bytes(four)
        self.change('goal-agent.sqlite3', 'INSERT INTO requests VALUES(?,?,?)', (identifier(35), GOAL_ID, bytes(32)))
        with self.assertRaises(VerificationError):
            verify()
        agent.write_bytes(four)
        with closing(sqlite3.connect(agent)) as db, db:
            state = decode(db.execute('SELECT state FROM sessions').fetchone()[0])
            state['context']['selectedVacancyId'] = FIRST.vacancy_id
            db.execute('UPDATE sessions SET state=?', (encoded(state).decode(),))
        with self.assertRaises(VerificationError):
            verify()
        agent.write_bytes(four)
        with next(self.root.glob('application-exports/*/Version 1/CV.docx')).open('ab') as stream:
            stream.write(b'changed original')
        with self.assertRaises(VerificationError):
            verify()

    def test_exact_capture_and_restarted_word_pair(self):
        before = {p.name: p.read_bytes() for p in self.root.iterdir()}
        original = self.initial()
        self.assertEqual(original.assessment_operation, ASSESSMENT_ID)
        self.assertEqual(original.packet_operation, PACKET)
        self.assertEqual(original.packet_version, 1)
        self.assertEqual(original.selected_vacancy, SECOND.vacancy_id)
        self.assertEqual(before, {p.name: p.read_bytes() for p in self.root.iterdir()})
        self.agent()
        self.exports()
        self.finish(original)

    def test_recomputed_packet_for_changed_source_or_wording_is_refused(self):
        self.packet['reviewed']['source']['browserObservation']['payload'] = FIRST.posting.payload
        self.packet['operation']['digest'] = sha(encoded(self.packet['reviewed']))
        self.change('application-packets.sqlite3', 'UPDATE packet_versions SET record=?', (encoded(self.packet).decode(),))
        with self.assertRaises(VerificationError):
            self.initial()

    def test_second_save_or_other_goal_is_refused(self):
        self.change('application-packets.sqlite3', 'INSERT INTO packet_versions VALUES(?,?,?,?,?)',
                    (identifier(7), OTHER_ID, FIRST.vacancy_id, 1, encoded(self.packet).decode()))
        with self.assertRaises(VerificationError):
            self.initial()

    def test_agent_choice_cannot_cross_same_title(self):
        original = self.initial()
        self.agent(FIRST)
        self.exports()
        with self.assertRaises(VerificationError):
            self.finish(original)

    def test_wrong_document_and_missing_export_are_refused(self):
        original = self.initial()
        self.agent()
        with self.assertRaises(VerificationError):
            self.finish(original)
        self.exports(swap=True)
        with self.assertRaises(VerificationError):
            self.finish(original)

    def test_changed_operation_after_restart_is_refused(self):
        original = self.initial()
        self.packet['operation']['operationId'] = identifier(8)
        self.change('application-packets.sqlite3', 'UPDATE packet_versions SET record=?,operation=?',
                    (encoded(self.packet).decode(), identifier(8)))
        self.agent()
        self.exports()
        with self.assertRaises(VerificationError):
            self.finish(original)

    def test_recorded_dates_must_match_visible_result(self):
        with self.assertRaises(VerificationError):
            snapshot(self.root, FIRST, SECOND, checks=(CHECK,), packet_saved_at='2026-04-20T08:32:45Z')

    def test_exact_exports_and_third_request_are_verified_without_writes(self):
        original = self.initial()
        self.agent()
        parent = self.exports()
        self.finish(original)
        receipts = export_receipts(self.root, original)
        self.assertEqual(receipts, tuple((name, (parent / name).stat().st_size, sha((parent / name).read_bytes()))
                                         for name in ('CV.docx', 'Cover letter.docx')))
        with self.assertRaises(VerificationError):
            self.finish_selection(original, receipts)
        self.select_packet()
        before = {p.relative_to(self.root): p.read_bytes() for p in self.root.rglob('*') if p.is_file()}
        self.finish_selection(original, receipts)
        self.assertEqual(before, {p.relative_to(self.root): p.read_bytes() for p in self.root.rglob('*') if p.is_file()})
        with self.assertRaises(VerificationError):
            self.finish(original)

    def test_original_exports_must_be_the_same_files_in_the_same_directory(self):
        from installed_capture_records import verified_exports
        original = self.initial()
        self.agent()
        parent = self.exports()
        self.finish(original)
        receipts, identity = verified_exports(self.root, original)
        self.select_packet()

        def confirm():
            confirm_selection(self.root, FIRST, SECOND, original, receipts, export_identity=identity,
                              checks=(CHECK,), assessment_saved_at=TIME, packet_saved_at=TIME)

        confirm()
        old = parent.parent
        replacement = old.with_name('packet-same-contents')
        old.rename(replacement)
        self.assertEqual(export_receipts(self.root, original), receipts)
        with self.assertRaises(VerificationError):
            confirm()
        replacement.rename(old)
        other = self.root / 'another-copy'
        other.write_bytes((parent / 'CV.docx').read_bytes())
        other.chmod(0o600)
        other.replace(parent / 'CV.docx')
        self.assertEqual(export_receipts(self.root, original), receipts)
        with self.assertRaises(VerificationError):
            confirm()

    def test_wrong_packet_selection_is_refused(self):
        original = self.initial()
        self.agent()
        self.exports()
        receipts = export_receipts(self.root, original)
        self.select_packet(operation=identifier(11))
        with self.assertRaises(VerificationError):
            self.finish_selection(original, receipts)

    def test_wrong_fact_selection_is_refused(self):
        original = self.initial()
        self.agent()
        self.exports()
        receipts = export_receipts(self.root, original)
        self.select_packet(fact_revision=identifier(12))
        with self.assertRaises(VerificationError):
            self.finish_selection(original, receipts)

    def test_wrong_third_request_digest_and_extra_request_are_refused(self):
        original = self.initial()
        self.agent()
        self.exports()
        receipts = export_receipts(self.root, original)
        self.select_packet()
        self.change('goal-agent.sqlite3', 'UPDATE requests SET digest=? WHERE id=?', (bytes(32), PACKET_CHOICE))
        with self.assertRaises(VerificationError):
            self.finish_selection(original, receipts)
        action = {'kind': 'use_reviewed_packet', 'vacancyId': SECOND.vacancy_id, 'packetOperationId': PACKET}
        value = {'goalId': GOAL_ID, 'requestId': PACKET_CHOICE, 'expectedRevision': 2, 'action': action}
        self.change('goal-agent.sqlite3', 'UPDATE requests SET digest=? WHERE id=?',
                    (bytes.fromhex(sha(encoded(['update', value]))), PACKET_CHOICE))
        self.change('goal-agent.sqlite3', 'INSERT INTO requests VALUES(?,?,?)', (identifier(13), GOAL_ID, bytes(32)))
        with self.assertRaises(VerificationError):
            self.finish_selection(original, receipts)

    def test_receipt_requires_same_order_and_same_exported_bytes(self):
        original = self.initial()
        self.agent()
        parent = self.exports()
        receipts = export_receipts(self.root, original)
        self.select_packet()
        with self.assertRaises(VerificationError):
            self.finish_selection(original, receipts[::-1])
        with (parent / 'CV.docx').open('ab') as stream:
            stream.write(b'changed export bytes')
        with self.assertRaises(VerificationError):
            self.finish_selection(original, receipts)

    def test_receipts_require_verified_words_and_regular_export_files(self):
        original = self.initial()
        self.agent()
        parent = self.exports(swap=True)
        with self.assertRaises(VerificationError):
            export_receipts(self.root, original)
        cv, letter = parent / 'CV.docx', parent / 'Cover letter.docx'
        cv.unlink()
        cv.symlink_to(letter)
        with self.assertRaises(VerificationError):
            export_receipts(self.root, original)


if __name__ == '__main__':
    unittest.main()
