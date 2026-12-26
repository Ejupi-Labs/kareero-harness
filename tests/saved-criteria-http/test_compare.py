"""Check missing, ambiguous and incorrectly bound local search evidence."""

import runpy
import unittest
from pathlib import Path


driver = runpy.run_path(str(Path(__file__).with_name("compare.py")))
check = driver["check_report"]
name, evidence = next(case for case in driver["CASES"] if case[0] == driver["SEARCH"])
follow_up = driver["CONTROL"] + "follow_up::next_page_requests_stay_under_the_open_brief"
follow_up_receiver = driver["CONTROL"] + "follow_up::rejects_unapproved_or_unbound_follow_up_requests"
follow_up_evidence = (
    "open search HTTP stage two_pages: 2 requests",
    "open search HTTP stage detail_first: 2 requests",
    "open search HTTP stage retry_second: 3 requests",
    "open search HTTP stage first_only: 1 request",
    "open search HTTP stage cold_after_first: 0 requests",
    "open search HTTP complete: 8 requests across four fresh profiles",
)
follow_up_receiver_evidence = (
    "open search HTTP receiver rejected missing, extra, wrong-target and changed-first-debit requests",
)
summary = "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 981 filtered out; finished in 0.03s"


def output(markers=evidence, test=name, result=summary):
    return "\nrunning 1 test\ntest " + test + " ... " + "\n".join(markers) + "\nok\n\n" + result + "\n"


class CountedSearchTests(unittest.TestCase):
    def test_requires_the_three_controls_and_four_visits(self):
        cases = driver["CASES"][:4]
        self.assertEqual(len(set(n for n, _ in cases)), 4)
        self.assertEqual(len(evidence), 5)
        for test, markers in cases:
            check(test, markers, output(markers, test))

    def test_rejects_empty_or_filtered_test(self):
        for text in ("", "running 0 tests\ntest result: ok. 0 passed", output(result="")):
            with self.assertRaises(ValueError):
                check(name, evidence, text)

    def test_rejects_wrong_test_or_repeated_execution(self):
        for text in (output(test=name + "_copy"), output() + output()):
            with self.assertRaises(ValueError):
                check(name, evidence, text)

    def test_rejects_missing_repeated_or_reordered_visit(self):
        for marks in (evidence[1:], evidence + evidence[-1:], evidence[::-1], ()):
            with self.assertRaises(ValueError):
                check(name, evidence, output(marks))

    def test_rejects_unexpected_or_wrong_count(self):
        for text in (output().replace("1 request", "0 requests"), output() + "unaccounted receipt\n"):
            with self.assertRaises(ValueError):
                check(name, evidence, text)

    def test_rejects_ignored_or_failed_test(self):
        for status in ("ignored", "failed"):
            with self.assertRaises(ValueError):
                check(name, evidence, output(result=summary.replace("0 " + status, "1 " + status)))

    def test_follow_up_is_an_additional_exact_receipt(self):
        cases = driver["CASES"]
        self.assertEqual(len(cases), 6)
        self.assertEqual(len({case[0] for case in cases}), 6)
        self.assertEqual(cases[-2:], (
            (follow_up_receiver, follow_up_receiver_evidence),
            (follow_up, follow_up_evidence),
        ))
        for test, markers in cases[-2:]:
            check(test, markers, output(markers, test))

    def test_follow_up_refuses_missing_cold_or_distinct_operation_evidence(self):
        for marks in (follow_up_evidence[:-2] + follow_up_evidence[-1:],
                      follow_up_evidence[:1] + follow_up_evidence[:1] + follow_up_evidence[2:],
                      follow_up_evidence[::-1]):
            with self.assertRaises(ValueError):
                check(follow_up, follow_up_evidence, output(marks, follow_up))
        for text in (output(follow_up_evidence, follow_up).replace("8 requests", "7 requests"),
                     output(follow_up_evidence, follow_up).replace("cold_after_first: 0", "cold_after_first: 1"),
                     output(follow_up_receiver_evidence, follow_up)):
            with self.assertRaises(ValueError):
                check(follow_up, follow_up_evidence, text)

    def test_follow_up_counts_one_initial_request_and_none_after_reopening(self):
        proof = output(follow_up_evidence, follow_up)
        for previous, wrong in (
            ("first_only: 1 request", "first_only: 1 requests"),
            ("first_only: 1 request", "first_only: 2 requests"),
            ("cold_after_first: 0 requests", "cold_after_first: 1 request"),
        ):
            with self.subTest(wrong=wrong), self.assertRaises(ValueError):
                check(follow_up, follow_up_evidence, proof.replace(previous, wrong))

    def test_follow_up_failure_only_reports_bounded_allowlisted_diagnostics(self):
        details = driver["failure_details"]
        stdout = "\n".join((
            "secret-path /private/profile",
            "open search failure two_pages journey 1024",
            "open search failure two_pages journey 1024",
            "open search failure wrong_stage journey 333",
            "open search failure two_pages arbitrary-text 333",
            "open search failure two_pages journey 10000",
            "open search failure two_pages journey 22 /private/profile",
            "open search failure two_pages journey 0",
        ))
        stderr = "\n".join((
            "open search failure retry_second timed-out 0",
            "open search failure receiver invalid-ledger 0",
            "open search failure parent child-exit 0",
            "open search failure cold_after_first other 12",
            "open search failure receiver invalid-ledger 999",
        ))
        self.assertEqual(details(follow_up, stdout, stderr), (
            "two_pages/journey/1024",
            "retry_second/timed-out/0",
            "receiver/invalid-ledger/0",
            "parent/child-exit/0",
        ))
        self.assertEqual(details(name, stdout, stderr), ())
        self.assertEqual(details(follow_up, "test " + stdout.splitlines()[1], ""), ())
        self.assertEqual(details(follow_up_receiver, "", "open search failure receiver journey 1"), (
            "receiver/journey/1",
        ))

    def test_refuses_a_substituted_input(self):
        with self.assertRaises(ValueError):
            driver["require_digest"](b"other", "0" * 64)


if __name__ == "__main__":
    unittest.main()
