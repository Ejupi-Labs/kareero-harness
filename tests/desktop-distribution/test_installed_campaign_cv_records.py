"""Independent input and custody refusals for the installed Campaign journey."""

import sys
import unittest

if sys.platform == "linux":
    import installed_campaign_cv_records as cv


GOAL = "84f51923-b705-4b1f-adc2-a608d8746509"
CAMPAIGN = "9140e722-d78f-4f20-bc61-7fb30d882f39"
ASSESSMENT = "260e7144-fd16-4f72-9d26-e90865ad5c55"
VERIFICATION = "b10b4c85-1442-4c75-b93f-11fcb867492b"


def source():
    return {"schema": "installed-campaign-source-input-v1", "goalId": GOAL,
            "campaignId": CAMPAIGN, "assessmentId": ASSESSMENT, "validUntil": 1200,
            "selection": {"goalId": GOAL, "vacancyId": "1" * 64, "postingIndex": 0, "revision": "2" * 64},
            "observation": {"identity": {"authority": "greenhouse", "tenant": "synthetic", "postingId": "42"},
                            "verificationId": VERIFICATION, "sourceUrl": "https://boards.greenhouse.io/synthetic/jobs/42",
                            "apiUrl": "https://boards-api.greenhouse.io/v1/boards/synthetic/jobs/42", "observedAt": 541,
                            "responseSha256": "d" * 64, "contentSha256": "3" * 64, "textSha256": "4" * 64,
                            "title": "Synthetic warehouse role", "organization": None, "location": None}}


@unittest.skipUnless(sys.platform == "linux", "The installed observer uses native Linux witnesses.")
class SourceInputs(unittest.TestCase):
    def test_validate_the_closed_source_receipt(self):
        value = source()
        scope = cv.source_scope(value, GOAL, 600)
        self.assertEqual(scope, {"context": {"campaignId": CAMPAIGN, "assessmentId": ASSESSMENT,
                                              "selection": value["selection"]}, "publication": value["observation"]})

    def test_refuse_substituted_or_extended_source_receipts(self):
        cases = []
        for field in source():
            candidate = source()
            del candidate[field]
            cases.append(candidate)
        for path, replacement in ((('goalId',), CAMPAIGN), (('campaignId',), GOAL),
                                  (('selection', 'goalId'), CAMPAIGN), (('selection', 'postingIndex'), False),
                                  (('observation', 'identity', 'postingId'), '43'),
                                  (('observation', 'sourceUrl'), 'https://boards.greenhouse.io/synthetic/jobs/43'),
                                  (('observation', 'responseSha256'), 'x' * 64), (('validUntil',), 600)):
            candidate = source()
            parent = candidate
            for name in path[:-1]:
                parent = parent[name]
            parent[path[-1]] = replacement
            cases.append(candidate)
        for path in ((), ('selection',), ('observation',), ('observation', 'identity')):
            candidate = source()
            parent = candidate
            for name in path:
                parent = parent[name]
            parent['unexpected'] = True
            cases.append(candidate)
        for candidate in cases:
            with self.subTest(candidate=candidate), self.assertRaises(cv.observe.Refusal):
                cv.source_scope(candidate, GOAL, 600)

    def test_only_the_two_native_source_leaves_may_appear(self):
        root = cv.observe.Entry(True, 1, 1, 0o700, 2, 0, '', (1, b'root'))
        material = cv.observe.Entry(False, 1, 2, 0o600, 1, 1, 'a' * 64, (1, b'materials'))
        campaign = material._replace(inode=3, handle=(1, b'campaign'))
        vacancy = material._replace(inode=4, handle=(1, b'vacancy'))
        before = {cv.observe.WORKSPACE: root, cv.observe.MATERIALS: material}
        after = dict(before, **{cv.observe.WORKSPACE + '/campaigns.sqlite3': campaign,
                                cv.observe.WORKSPACE + '/goal-vacancies.sqlite3': vacancy})
        cv.source_effects(before, after)
        for changed in (dict(after, **{cv.observe.MATERIALS: material._replace(sha256='b' * 64)}),
                        dict(after, **{cv.observe.WORKSPACE + '/injected': vacancy}),
                        dict(after, **{cv.observe.WORKSPACE: root._replace(inode=20)})):
            with self.assertRaises(cv.observe.Refusal):
                cv.source_effects(before, changed)
        missing = dict(after)
        del missing[cv.observe.WORKSPACE + '/goal-vacancies.sqlite3']
        with self.assertRaises(cv.observe.Refusal):
            cv.source_effects(before, missing)

    def test_exact_saved_document_relationship(self):
        payload = b'synthetic Word fixture'
        document = cv.observe.Document(CAMPAIGN, ASSESSMENT, VERIFICATION, 'CV variant.docx', 'docx', 'document',
                                       cv.observe.digest(payload), len(payload), payload, None, None)
        cv.single_document(document, VERIFICATION, len(payload))
        for changed in (document._replace(version=GOAL), document._replace(content=b'forged'),
                        document._replace(duplicate_of=GOAL), document._replace(filename='Cover letter.docx')):
            with self.assertRaises(cv.observe.Refusal):
                cv.single_document(changed, VERIFICATION, len(payload))


if __name__ == '__main__':
    unittest.main()
