"""Independent short and flowing publication expectations; no actor is launched."""

from copy import deepcopy
from io import BytesIO
from xml.sax.saxutils import escape
from zipfile import ZipFile
import unittest
from unittest.mock import patch

import observe
import published_save_records as saved
from bound_recorded_snapshot import verify_draft_updates
from test_bound_recorded_snapshot import draft_history, identity, canonical, digest


def docx(words):
    body = ''.join('<w:p><w:pPr><w:pStyle w:val="%s"/></w:pPr><w:r><w:t>%s</w:t></w:r></w:p>'
                   % ('Title' if index == 0 else 'Normal', escape(word)) for index, word in enumerate(words))
    output = BytesIO()
    with ZipFile(output, 'w') as archive:
        for name in ('[Content_Types].xml', '_rels/.rels', 'word/styles.xml', 'word/_rels/document.xml.rels'):
            archive.writestr(name, '<synthetic/>')
        archive.writestr('word/document.xml', '<w:document xmlns:w="http://schemas.openxmlformats.org/'
                         'wordprocessingml/2006/main"><w:body>' + body + '<w:sectPr/></w:body></w:document>')
    return output.getvalue()


def flowing_history():
    """Six independently linked revisions with a distinct real DOCX for each ordering."""
    docs = {odd: docx(saved.sample_words('multipage', reverse=not odd)) for odd in (False, True)}
    goal, draft = identity(80), identity(81)
    context = {'campaignId': identity(82), 'assessmentId': identity(83),
               'selection': {'goalId': goal, 'vacancyId': '2' * 64, 'postingIndex': 0, 'revision': '3' * 64}}
    scope = {'context': context, 'publication': {'title': saved.WORDS[0]}}
    facts = [{'id': identity(90 + index), 'revision': identity(100 + index), 'contribution': wording}
             for index, wording in enumerate(saved.sample_facts('multipage'))]
    order = [{key: fact[key] for key in ('id', 'revision')} for fact in facts]
    before = {'cv_drafts': [], 'cv_draft_revisions': [], 'cv_order_saves': [],
              'material_reviews': [], 'cv_draft_file_claims': []}
    prior, snapshots = None, []
    for ordinal in range(1, 7):
        operation = identity(110 + ordinal)
        selected = facts if ordinal % 2 else facts[::-1]
        arrangement = order if ordinal % 2 else order[::-1]
        words = saved.sample_words('multipage', reverse=ordinal % 2 == 0)
        provenance = [{'kind': 'opportunity'}]
        for fact in selected:
            provenance.extend([{'kind': 'fact', 'id': fact['id'], 'revision': fact['revision']}] * 10)
        value = {'request': {'operationId': operation, **context, 'kind': 'cv', 'language': 'en', 'facts': selected},
                 'eligibility': {}, 'source': {}, 'facts': selected,
                 'paragraphs': [{'text': word, 'provenance': origin} for word, origin in zip(words, provenance, strict=True)]}
        content = docs[bool(ordinal % 2)]
        content_digest = observe.digest(content)
        review_digest = digest([value, content_digest])
        key = {'operationId': operation, 'reviewDigest': review_digest}
        revision = {'operation': key, 'parent': prior, 'ordinal': ordinal, 'author': 'Local editor',
                    'savedAt': f'2027-01-15T08:00:0{ordinal}Z', 'order': arrangement}
        stage_rows = before['cv_order_saves']
        committed_rows = stage_rows
        if prior is not None:
            request = identity(120 + ordinal)
            command = {'binding': {'scope': scope, 'draftId': draft}, 'requestId': request,
                       'parent': prior, 'order': arrangement, 'intent': {'kind': 'reorder'}}
            entry = (ordinal - 1, request, draft, digest(command), canonical(command).decode())
            stage_rows = [*stage_rows, (*entry, canonical({'state': 'pending'}).decode())]
            committed_rows = [*committed_rows, (*entry, canonical({'state': 'committed', 'revision': revision}).decode())]
        staged = {**before, 'cv_order_saves': stage_rows}
        claims = before['cv_draft_file_claims']
        if ordinal <= 4:
            claims = [*claims, (operation, draft, review_digest)]
        after = {**staged, 'cv_drafts': [(draft, 'a' * 64, 'b' * 64, canonical(scope).decode(), identity(111), operation)],
                 'cv_draft_revisions': [*before['cv_draft_revisions'], (operation, draft, ordinal, canonical(revision).decode())],
                 'material_reviews': [*before['material_reviews'], (operation, goal, review_digest, digest(value),
                                      identity(130 + ordinal), canonical(value).decode(), content, content_digest, int(ordinal <= 4))],
                 'cv_order_saves': committed_rows, 'cv_draft_file_claims': claims}
        snapshots.append((staged, after))
        prior, before = key, after
    return snapshots[3][1], tuple(snapshots[4:]), observe.digest(docs[True])


class FlowingOriginal(unittest.TestCase):
    def test_schedules_and_contributions_are_closed_and_ordered(self):
        self.assertEqual(saved.sample_words('short'), saved.WORDS)
        self.assertEqual(saved.sample_words('short', reverse=True), saved.REVERSED)
        facts = saved.sample_facts('multipage')
        self.assertEqual(tuple(len(fact.split('\n')) for fact in facts), (10, 10, 10))
        self.assertEqual(saved.sample_facts('multipage', reverse=True), facts[::-1])
        self.assertEqual(len(saved.sample_words('multipage')), 31)
        self.assertIn('team 1 on shift 1.', facts[0].splitlines()[0])
        self.assertIn('team 3 on shift 10.', facts[2].splitlines()[-1])
        self.assertIn('café', facts[0])
        for invalid in ('', 'flowing', 'MULTIPAGE', None, True, 1):
            with self.subTest(sample=invalid), self.assertRaises(observe.Refusal):
                saved.sample_words(invalid)

    def test_exact_docx_checks_both_orders_and_rejects_crossed_or_damaged_content(self):
        for sample in ('short', 'multipage'):
            normal = saved.sample_words(sample)
            reverse = saved.sample_words(sample, reverse=True)
            original, reordered = docx(normal), docx(reverse)
            saved.docx_words(original, normal)
            saved.docx_words(reordered, reverse)
            for content, expected in ((original, reverse), (reordered, normal),
                                      (docx(normal[:-1]), normal), (docx((*normal[:2], *normal[3:], normal[2])), normal)):
                with self.subTest(sample=sample), self.assertRaises(observe.Refusal):
                    saved.docx_words(content, expected)

    def test_existing_short_cold_schedule_stays_closed_and_cannot_be_relabelled(self):
        before, steps, original = draft_history('campaign')
        verify_draft_updates(before, steps, original, 'campaign')
        for sample in ('multipage', 'unknown', None):
            with self.subTest(sample=sample), self.assertRaises(observe.Refusal):
                verify_draft_updates(before, steps, original, 'campaign', sample=sample)
        with self.assertRaises(observe.Refusal):
            verify_draft_updates(before, steps, original, 'panta', sample='multipage')

    def test_flowing_cold_updates_refuse_crossed_schedule_and_changed_provenance(self):
        before, steps, original = flowing_history()
        self.assertEqual(verify_draft_updates(before, steps, original, 'campaign', sample='multipage'),
                         (identity(115), identity(116)))
        with self.assertRaises(observe.Refusal):
            verify_draft_updates(before, steps, original, 'campaign')
        with self.assertRaises(observe.Refusal):
            verify_draft_updates(before, (steps[1], steps[0]), original, 'campaign', sample='multipage')
        altered = deepcopy(steps)
        rows = altered[0][1]['material_reviews']
        old = rows[-1]
        value = observe.closed_json(old[5])
        value['paragraphs'][1]['provenance'] = {'kind': 'opportunity'}
        rows[-1] = (*old[:5], canonical(value).decode(), *old[6:])
        with self.assertRaises(observe.Refusal):
            verify_draft_updates(before, altered, original, 'campaign', sample='multipage')
