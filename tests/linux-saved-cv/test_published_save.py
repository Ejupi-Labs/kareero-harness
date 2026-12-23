"""Independent tests for the actual published Save and recovery observations."""

import copy
import unittest

import observe
import ordinary_publication as publication
import published_save_records as saved
from test_ordinary_publication_records import specimen, UID, PATH


OPERATIONS = [f'00000000-0000-4000-8000-0000000000{i:02d}' for i in range(1, 5)]


class PublishedActivity(unittest.TestCase):
    def test_requires_exact_ready_complete_sequence_and_positive_retirement(self):
        state = publication.PublishedActivity()
        with self.assertRaises(observe.Refusal):
            state.accept(publication.PUBLISHED_COMPLETE)
        state.accept(publication.PUBLISHED_READY)
        with self.assertRaises(observe.Refusal):
            state.finish(True)
        with self.assertRaises(observe.Refusal):
            state.accept(publication.PUBLISHED_READY)
        state.accept(publication.PUBLISHED_COMPLETE)
        with self.assertRaises(observe.Refusal):
            state.finish(False)
        state.finish(True)
        with self.assertRaises(observe.Refusal):
            state.accept(publication.PUBLISHED_COMPLETE)

    def test_two_positive_cases_leave_prior_case_counts_distinct(self):
        self.assertEqual(publication.PUBLISHED_SAVE_COUNTS, {
            'publishedSaveCases': 2, 'publishedSaveActors': 8, 'publishedSavePreparations': 2,
            'publishedSavePublications': 2, 'publishedSavePublicationColdReads': 2,
            'publishedSaveIssues': 2, 'publishedSaveColdReads': 2, 'publishedSaveQualifiedClaims': 6,
            'publishedSaveOrdinaryClaims': 2,
        })


class PublishedCertificates(unittest.TestCase):
    def fixture(self):
        import ordinary_publication_records as records
        entries, chain, terminal, origin, material = specimen()
        binding = records.decode(material[1], records.MAX_MATERIAL_RECORD)['workspace']
        names = {'config': publication.CONFIG, 'control': publication.CONTROL, 'data': publication.DATA,
                 'chain': publication.CHAIN, 'terminal': publication.TERMINAL, 'origin': publication.ORIGIN,
                 'workspace': observe.WORKSPACE, 'materials_control': publication.MATERIALS,
                 'materials_reserved': publication.RESERVED, 'materials_settled': publication.SETTLED,
                 'store': observe.MATERIALS}
        inventory = {names[name]: value for name, value in entries.items()}
        raw = {publication.RESERVED: material[0], publication.SETTLED: material[1]}
        predecessor = observe.digest(material[1])
        for index, operation in enumerate(OPERATIONS[:3]):
            leaf = publication.MATERIALS + '/' + operation
            child = entries['workspace']._replace(inode=100 + index * 10, handle=(3, bytes((100 + index * 10, 0))))
            inventory[leaf] = child
            claim = {'goal': OPERATIONS[0], 'draft': OPERATIONS[3], 'review': {'operationId': operation,
                     'reviewDigest': 'a' * 64}, 'frozenSource': 'b' * 64, 'importToken': 'c' * 64,
                     'content': 'd' * 64, 'bytes': 20}
            export = {'store': records.witness(entries['store']), 'directory': records.witness(child, True), 'claim': claim}
            for ordinal, phase in enumerate(('reserved', 'claimed', 'completed'), 1):
                path = leaf + '/' + phase + '.json'
                file = entries['store']._replace(inode=child.inode + ordinal, handle=(3, bytes((child.inode + ordinal, 0))))
                inventory[path] = file
                fields = {'phase': 'export_' + phase, 'binding': export}
                if phase == 'completed':
                    fields['file'] = {'operation': operation, 'document': {}, 'savedLineage': 'e' * 64}
                body = records.canonical({'version': 1, 'purpose': records.MATERIAL_PURPOSE, 'workspace': binding,
                                          'control': records.witness(entries['materials_control'], True),
                                          'witness': records.witness(file), 'predecessor': predecessor, 'phase': fields})
                raw[path] = body
                predecessor = observe.digest(body)
        return inventory, raw, binding

    def test_certificates_follow_one_exact_original_predecessor_chain(self):
        inventory, files, binding = self.fixture()
        def verify():
            return saved.certificates(inventory, files.__getitem__, binding)
        result = verify()
        self.assertEqual(list(result), OPERATIONS[:3])
        for leaf in [publication.MATERIALS + '/' + OPERATIONS[0] + '/claimed.json',
                     publication.MATERIALS + '/' + OPERATIONS[2] + '/completed.json']:
            before = files[leaf]
            files[leaf] = before.replace(b'"predecessor":"', b'"predecessor":"a', 1)
            with self.assertRaises(observe.Refusal):
                verify()
            files[leaf] = before
        extra = publication.MATERIALS + '/' + OPERATIONS[3]
        inventory[extra] = inventory[publication.MATERIALS + '/' + OPERATIONS[0]]
        with self.assertRaises(observe.Refusal):
            verify()

    def test_original_store_and_witness_are_not_substitutable(self):
        inventory, files, binding = self.fixture()
        inventory[observe.MATERIALS] = inventory[observe.MATERIALS]._replace(inode=999)
        with self.assertRaises(observe.Refusal):
            saved.certificates(inventory, files.__getitem__, binding)
        inventory, files, binding = self.fixture()
        wrong_scope = {**binding, 'scope': OPERATIONS[3]}
        with self.assertRaises(observe.Refusal):
            saved.certificates(inventory, files.__getitem__, wrong_scope)
