"""Controls for the later actual Word Save on the held original Materials object."""

import unittest
import uuid
from unittest.mock import patch

import observe
import ordinary_publication_records as records


def identity():
    return str(uuid.uuid4())


class LaterWordSaveControls(unittest.TestCase):
    def test_only_the_actual_route_and_sql_transaction_authorize_retry(self):
        from later_word_save import FileWriterActor

        actor = object.__new__(FileWriterActor)
        actor.attest = lambda: None
        actor.reply = lambda: None
        actor.requested = 'published-file'
        correct = ['WRITER ROUTE published-fallback', 'WRITER BEFORE store-open',
                   'WRITER BEFORE store-begin', 'WRITER BLOCKED StoreUnavailable']
        with patch.object(actor, 'nonempty', side_effect=correct):
            actor.begin('published-fallback', blocked=True)
        for changed in (['WRITER ROUTE published-owner', *correct[1:]],
                        [correct[0], correct[2]], [*correct[:3], 'WRITER BLOCKED ReviewUnavailable'],
                        [*correct[:3], 'WRITER HELD store-begin'],
                        [correct[0], 'WRITER BEFORE draft-file-begin', correct[-1]],
                        ['WRITER ROUTE direct-draft', *correct[1:]]):
            with self.subTest(changed=changed), patch.object(actor, 'nonempty', side_effect=changed):
                with self.assertRaises(observe.Refusal):
                    actor.begin('published-fallback', blocked=True)

    def test_published_owner_uses_its_bound_handle_but_a_direct_save_checks_the_store_first(self):
        from later_word_save import FileWriterActor

        actor = object.__new__(FileWriterActor)
        actor.attest = lambda: None
        actor.reply = lambda: None
        for requested, actual, prefix in (
                ('published-file', 'published-owner', []),
                ('draft-file', 'direct-draft', ['WRITER BEFORE store-open', 'WRITER BEFORE store-begin',
                                               'WRITER HELD store-begin'])):
            actor.requested = requested
            trace = ['WRITER ROUTE ' + actual, *prefix,
                     'WRITER BEFORE draft-file-begin', 'WRITER HELD draft-file-begin']
            with patch.object(actor, 'nonempty', side_effect=trace) as read:
                actor.begin(actual)
                self.assertEqual(read.call_count, len(trace))
        actor.requested = 'draft-file'
        with patch.object(actor, 'nonempty', side_effect=[
                'WRITER ROUTE direct-draft', 'WRITER BEFORE store-open', 'WRITER BEFORE store-begin',
                'WRITER BLOCKED StoreUnavailable']):
            actor.begin('direct-draft', blocked=True)

    def test_publication_adds_one_link_to_the_original_materials_directory_only(self):
        import ordinary_publication as publication
        from later_word_save import with_new_operation

        entry = observe.Entry(True, 5, 29, 0o700, 5, 0, '', (4, 'original'))
        prior = {publication.MATERIALS: entry}
        self.assertEqual(with_new_operation(prior), {publication.MATERIALS: entry._replace(links=6)})
        self.assertEqual(prior[publication.MATERIALS], entry)
        for change in (entry, entry._replace(links=7), entry._replace(links=6, inode=31),
                       entry._replace(links=6, handle=(4, 'replacement'))):
            with self.assertRaises(observe.Refusal):
                from first_reservation import unchanged_files
                unchanged_files(with_new_operation(prior), {publication.MATERIALS: change})

    def test_provenance_directory_must_be_created_once_before_the_record_watch(self):
        import ordinary_publication as publication
        from later_word_save import watch_events
        from pathlib import Path
        from types import SimpleNamespace

        folder = publication.MATERIALS + '/operation'
        made = (5, publication.IN_CREATE | publication.IN_ISDIR, 0, b'operation')
        mode = (5, publication.IN_ATTRIB | publication.IN_ISDIR, 0, b'operation')
        def check(events):
            movement = SimpleNamespace(add=lambda *args: 5, drain=lambda: events)
            watch_events(movement, SimpleNamespace(root=Path('fixture')),
                         {folder: {made[1], mode[1]}}, created_directory=folder)
        check([made, mode])
        check([made])
        for trace in ([], [mode], [made, made], [mode, made], [(5, made[1], 91, b'operation')]):
            with self.assertRaises(observe.Refusal):
                check(trace)

    def test_each_published_record_moves_only_its_own_temporary_file(self):
        import ordinary_publication as publication
        from later_word_save import watch_events
        from types import SimpleNamespace

        events = []
        for cookie, phase in enumerate(observe.PHASES, 101):
            name = phase.encode()
            temporary = name + b'.pending'
            events.extend([(8, publication.IN_CREATE, 0, temporary),
                           (8, publication.IN_MODIFY, 0, temporary),
                           (8, publication.IN_CLOSE_WRITE, 0, temporary),
                           (8, publication.IN_MOVED_FROM, cookie, temporary),
                           (8, publication.IN_MOVED_TO, cookie, name)])
        def check(items):
            watch_events(SimpleNamespace(drain=lambda: items), None, {}, 8)
        check(events)
        for index, wrong in ((4, (8, publication.IN_MOVED_TO, 102, events[4][3])),
                             (3, (8, publication.IN_MOVED_FROM, 101, b'other.pending')),
                             (1, (8, publication.IN_MODIFY, 1, events[1][3]))):
            with self.assertRaises(observe.Refusal):
                check([*events[:index], wrong, *events[index+1:]])

    def test_only_proven_refusal_allows_a_second_save_attempt(self):
        from later_word_save import permit_retry

        permit_retry('StoreUnavailable', 'published-fallback', True, True)
        permit_retry('StoreUnavailable', 'direct-draft', True, True)
        for outcome, route, began, unchanged in (
                ('WriteOutcomeUnknown', 'direct-draft', True, True),
                ('ReviewUnavailable', 'direct-draft', True, True),
                ('StoreUnavailable', 'published-owner', True, True),
                ('StoreUnavailable', 'published-fallback', False, True),
                ('StoreUnavailable', 'direct-draft', True, False)):
            with self.assertRaises(observe.Refusal):
                permit_retry(outcome, route, began, unchanged)

    def test_later_claim_changes_only_its_review_and_document(self):
        from later_word_save import verify_file_claim

        draft, goal, original, operation, old_token, token, old_version, version = (identity() for _ in range(8))
        content = b'PK synthetic equal Word bytes'
        digest = observe.digest(content)

        def review(key, import_token, attempted):
            raw = records.canonical({'request': {'operationId': key, 'selection': {'goalId': goal}}}).decode()
            return (key, goal, observe.digest(records.canonical([observe.closed_json(raw), digest])),
                    observe.digest(raw.encode()), import_token, raw, content, digest, attempted)

        old, pending = review(original, old_token, 1), review(operation, token, 0)
        before = {'material_reviews': [old, pending], 'cv_drafts': [('existing',)],
                  'cv_draft_revisions': [('existing',)], 'cv_order_saves': [('existing',)],
                  'cv_draft_file_claims': [(original, draft, old[2])]}
        after = {**before, 'material_reviews': [old, pending[:-1] + (1,)],
                 'cv_draft_file_claims': before['cv_draft_file_claims'] + [(operation, draft, pending[2])]}
        prior = observe.Document(original, old_token, old_version, 'CV variant.docx', 'docx', 'document',
                                 digest, len(content), content, None, None)
        doc = prior._replace(operation=operation, token=token, version=version, duplicate_of=old_version)
        old_origins = [(old_version, 'generated', original, old[2])]
        origins = old_origins + [(version, 'generated', operation, pending[2])]
        self.assertEqual(verify_file_claim(before, after, [prior], [prior, doc], old_origins, origins,
                                          draft, operation), doc)
        for altered, docs, changed_origins in (
                ({**after, 'material_reviews': [old[:-1] + (0,), pending[:-1] + (1,)]}, [prior, doc], origins),
                ({**after, 'cv_draft_file_claims': [(original, draft, pending[2]), (operation, draft, pending[2])]}, [prior, doc], origins),
                (after, [prior, doc._replace(token=old_token)], origins),
                (after, [prior, doc._replace(version=old_version)], origins),
                (after, [prior, doc._replace(duplicate_of=version)], origins),
                (after, [prior._replace(content=b'changed'), doc], origins),
                (after, [prior, doc], old_origins + [(version, 'generated', original, pending[2])])):
            with self.assertRaises(observe.Refusal):
                verify_file_claim(before, altered, [prior], docs, old_origins, changed_origins, draft, operation)

    def test_only_the_exact_successful_published_winner_has_extra_provenance(self):
        from later_word_save import verify_certificate_append

        operation = identity()
        original = {identity(): {'old': 'unchanged'}}
        extra = {'binding': {'claim': {'review': {'operationId': operation}}}, 'file': {'operation': operation}}
        verify_certificate_append(original, original, operation, 'direct-draft')
        verify_certificate_append(original, {**original, operation: extra}, operation, 'published-owner')
        for after, route in (({**original, operation: extra}, 'direct-draft'),
                             (original, 'published-owner'), ({**original, identity(): extra}, 'published-owner'),
                             ({**original, operation: extra, identity(): extra}, 'published-owner'),
                             ({**original, operation: extra}, 'published-fallback')):
            with self.assertRaises(observe.Refusal):
                verify_certificate_append(original, after, operation, route)


if __name__ == '__main__':
    unittest.main()
