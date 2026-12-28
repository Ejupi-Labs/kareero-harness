"""Controls for the staged reorder and its independently observed settlement."""

from copy import deepcopy
from io import BytesIO
import unittest
from unittest.mock import Mock, patch
import uuid
from zipfile import ZipFile

import observe
import ordinary_publication_records as records
import published_save_records as saved


def identifier():
    return str(uuid.uuid4())


def raw(value):
    return records.canonical(value).decode()


def fixture(route):
    route_key = 'campaignId' if route == 'campaign' else 'pantaContextId'
    draft, head, operation, goal, source, assessment, request, token = (identifier() for _ in range(8))
    context = {route_key: source, 'assessmentId': assessment,
               'selection': {'goalId': goal, 'vacancyId': '2' * 64, 'postingIndex': 0, 'revision': '3' * 64}}
    scope = {'context': context, 'publication': {'title': saved.WORDS[0]}}
    facts = [{'id': identifier(), 'revision': identifier(), 'contribution': contribution}
             for contribution in saved.WORDS[2:]]
    facts[0]['contribution'] = '\n'.join(saved.WORDS[1:3])
    order = [{key: fact[key] for key in ('id', 'revision')} for fact in facts]
    current = {'operationId': head, 'reviewDigest': 'a' * 64}
    prior = {'operation': current, 'parent': None, 'ordinal': 1, 'author': 'Local editor',
             'savedAt': '2026-01-01T10:00:00Z', 'order': order}
    initial_request = {'operationId': head, **context, 'kind': 'cv', 'language': 'en', 'facts': facts}
    initial_value = {'request': initial_request, 'eligibility': {}, 'source': {}, 'facts': facts, 'paragraphs': []}
    before = {'cv_drafts': [(draft, 'b' * 64, 'c' * 64, raw(scope), head, head)],
              'cv_draft_revisions': [(head, draft, 1, raw(prior))], 'cv_order_saves': [],
              'material_reviews': [(head, goal, current['reviewDigest'], 'd' * 64, identifier(), raw(initial_value),
                                    b'old document', 'e' * 64, 1)], 'cv_draft_file_claims': [(head, draft, current['reviewDigest'])]}
    stage_request = {'binding': {'scope': scope, 'draftId': draft}, 'requestId': request,
                     'parent': current, 'order': order[::-1], 'intent': {'kind': 'reorder'}}
    stage_raw = raw(stage_request)
    staged = (1, request, draft, observe.digest(stage_raw.encode()), stage_raw, raw({'state': 'pending'}))
    prepared = {**before, 'cv_order_saves': [staged]}
    provenance = [{'kind': 'opportunity'}]
    for fact in facts[::-1]:
        provenance.extend([{'kind': 'fact', 'id': fact['id'], 'revision': fact['revision']}] *
                          len(fact['contribution'].splitlines()))
    words = saved.REVERSED
    body = ''.join(f'<w:p><w:pPr><w:pStyle w:val="{style}"/></w:pPr><w:r><w:t>{word}</w:t></w:r></w:p>'
                   for word, style in zip(words, ('Title', 'Normal', 'Normal', 'Normal', 'Normal'), strict=True))
    content = BytesIO()
    with ZipFile(content, 'w') as archive:
        for name in ('[Content_Types].xml', '_rels/.rels', 'word/styles.xml', 'word/_rels/document.xml.rels'):
            archive.writestr(name, '<synthetic/>')
        archive.writestr('word/document.xml', '<w:document xmlns:w="http://schemas.openxmlformats.org/'
                         'wordprocessingml/2006/main"><w:body>' + body + '<w:sectPr/></w:body></w:document>')
    bytes_ = content.getvalue()
    digest = observe.digest(bytes_)
    value = {**initial_value, 'request': {**initial_request, 'operationId': operation, 'facts': facts[::-1]},
             'facts': facts[::-1], 'paragraphs': [{'text': word, 'provenance': item} for word, item in
                                                 zip(words, provenance, strict=True)]}
    review_digest = observe.digest(records.canonical([value, digest]))
    review = (operation, goal, review_digest, observe.digest(records.canonical(value)), token, raw(value), bytes_, digest, 0)
    revision = {**prior, 'operation': {'operationId': operation, 'reviewDigest': review_digest},
                'parent': current, 'ordinal': 2, 'savedAt': '2026-01-01T10:00:01Z', 'order': order[::-1]}
    after = {**prepared, 'cv_drafts': [before['cv_drafts'][0][:-1] + (operation,)],
             'cv_draft_revisions': before['cv_draft_revisions'] + [(operation, draft, 2, raw(revision))],
             'material_reviews': before['material_reviews'] + [review],
             'cv_order_saves': [staged[:-1] + (raw({'state': 'committed', 'revision': revision}),)]}
    return before, prepared, after, draft, stage_request, revision


class ReorderDuringInspectionControls(unittest.TestCase):
    def test_only_the_exact_pending_request_may_be_admitted(self):
        from reorder_during_inspection_records import verify_stage

        for route in ('campaign', 'panta'):
            before, prepared, _, draft, request, _ = fixture(route)
            [staged] = prepared['cv_order_saves']
            self.assertEqual(verify_stage(before, prepared, draft, route), staged)
            for change in ({'order': request['order'][::-1]}, {'parent': dict(request['parent'], operationId=identifier())},
                           {'binding': dict(request['binding'], draftId=identifier())}, {'intent': {'kind': 'restore'}}):
                with self.subTest(route=route, change=set(change)), self.assertRaises(observe.Refusal):
                    payload = raw(request | change)
                    verify_stage(before, {**prepared, 'cv_order_saves': [staged[:3] +
                                 (observe.digest(payload.encode()), payload, staged[-1])]}, draft, route)
            for replacement in (staged[:-1] + (raw({'state': 'committed'}),), staged[:3] + ('f' * 64,) + staged[4:]):
                with self.assertRaises(observe.Refusal):
                    verify_stage(before, {**prepared, 'cv_order_saves': [replacement]}, draft, route)
            with self.assertRaises(observe.Refusal):
                verify_stage(before, {**prepared, 'cv_draft_file_claims': []}, draft, route)

    def test_commit_settles_one_exact_stage_with_new_review_and_no_export(self):
        from reorder_during_inspection_records import verify_commit, verify_stage

        for route in ('campaign', 'panta'):
            before, prepared, after, draft, _, revision = fixture(route)
            stage = verify_stage(before, prepared, draft, route)
            self.assertEqual(verify_commit(before, after, stage, draft, route), revision)
            for table, rows in (('cv_order_saves', prepared['cv_order_saves']), ('cv_draft_revisions', before['cv_draft_revisions']),
                                ('material_reviews', before['material_reviews']), ('cv_drafts', before['cv_drafts']),
                                ('cv_draft_file_claims', [])):
                with self.subTest(route=route, table=table), self.assertRaises(observe.Refusal):
                    verify_commit(before, after | {table: rows}, stage, draft, route)
            changed = deepcopy(after)
            [committed] = changed['cv_order_saves']
            changed['cv_order_saves'] = [committed[:1] + (identifier(),) + committed[2:]]
            with self.assertRaises(observe.Refusal):
                verify_commit(before, changed, stage, draft, route)

    def test_writer_requires_the_real_first_schema_boundary_and_edit_pause(self):
        from reorder_during_inspection import ReorderActor

        def actor(trace):
            writer = object.__new__(ReorderActor)
            writer.phase = 'staged'
            writer.order = 'guard-first'
            writer.send = Mock()
            writer.attest = Mock()
            writer.nonempty = Mock(side_effect=trace)
            return writer

        good = ('REORDER SCHEMA BEGIN', 'REORDER SCHEMA BUSY')
        writer = actor([*good, 'REORDER SCHEMA BEGIN', 'REORDER EDIT HELD'])
        writer.begin(blocked=True)
        writer.begin()
        self.assertEqual([call.args for call in writer.send.call_args_list], [(b'save\n',), (b'save\n',)])
        self.assertEqual(writer.phase, 'held')
        for trace in (('REORDER SCHEMA BUSY',), ('REORDER EDIT BEGIN', 'REORDER SCHEMA BUSY'),
                      ('REORDER SCHEMA BEGIN', 'REORDER EDIT HELD'), ('REORDER SCHEMA BEGIN', 'REORDER SAVED')):
            with self.subTest(trace=trace), self.assertRaises(observe.Refusal):
                actor(trace).begin(blocked=True)
        with patch.object(writer, 'send') as send, self.assertRaises(observe.Refusal):
            writer.begin()
        send.assert_not_called()


if __name__ == '__main__':
    unittest.main()
