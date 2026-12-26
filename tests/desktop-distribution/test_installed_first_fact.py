"""Follow the confirmed fact return through the actual two packet entry drivers."""

from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

import installed_first_fact as fact
from test_installed_capture_window import FIRST, SECOND as CAPTURED_SECOND, CheckFailure as CaptureFailure, capture
from test_installed_packet_window import (
    CROSSED_LISTING, LISTING, VIEW, CheckFailure as EnteredFailure, record, window as entered,
)


SECOND = SimpleNamespace(**vars(CAPTURED_SECOND), observed_at="2026-04-20T08:31:45.123456Z")
BACK = "Back to application"
KEYS = ["shift+Tab"] * 4 + ["Tab"] * 4
STOPS = [fact.APPROVAL, fact.MOTIVATION_QUESTION, fact.CONTACT_QUESTION, fact.NAME_QUESTION,
         fact.CONTACT_QUESTION, fact.MOTIVATION_QUESTION, fact.APPROVAL]
MANUAL_EVIDENCE = (entered.GOAL, entered.TITLE, LISTING, entered.ADDRESS, entered.EMPLOYER, entered.EXCERPT,
                   "Source unverified · Entered manually")
BROWSER_EVIDENCE = (capture.GOAL + " · Browser", SECOND.title, "Captured " + SECOND.observed_at,
                    "Receipt " + SECOND.receipt_id, SECOND.url)
FAILURES = (EnteredFailure, CaptureFailure)


class ConfirmedReturn:
    def __init__(self, source):
        self.source = source
        self.labels = MANUAL_EVIDENCE if source == entered else BROWSER_EVIDENCE
        self.include = "Include " + source.CONTRIBUTION
        self.window = Mock()
        self.window._form_observation = False
        self.window._form_diagnostic = None
        self.window.listing_ref = LISTING
        self.window.client.return_value = VIEW
        self.window.read_timestamp.return_value = "2026-01-02T03:04:05Z"
        self.window.snapshot.side_effect = self.snapshot
        self.window.wait.side_effect = self.wait
        self.window.click.side_effect = self.click
        self.window.key.side_effect = self.key
        self.window.focus.side_effect = self.focus
        self.window.mark.side_effect = self.mark
        for action in ("observe", "scan", "wheel", "disclose", "toggle", "type"):
            getattr(self.window, action).side_effect = lambda *args, **kwargs: self.check_no_extra_input()
        self.keys = []
        self.observations = []
        self.back_count = 0
        self.reads = 0
        self.clock = 0
        self.mutate = lambda rows, read: None

    def check_no_extra_input(self):
        if self.back_count == 2 and "space" not in self.keys:
            raise AssertionError("Unexpected active read or input after the confirmed return")

    def mark(self, stage):
        self.observations.append((stage, len(self.keys), self.reads))

    def click(self, label, reason):
        self.check_no_extra_input()
        if label == BACK:
            self.back_count += 1

    def key(self, key, reason):
        if self.back_count == 2:
            self.keys.append(key)

    def focus(self, label, roles, reason):
        self.check_no_extra_input()
        return next(row for row in self.snapshot() if row["name"] == label)

    def wait(self, predicate, reason):
        rows = self.snapshot()
        assert predicate(rows)
        return rows

    def snapshot(self):
        returned = self.back_count == 2
        if returned:
            self.reads += 1
            assert self.window._form_observation is True
            assert self.window._form_diagnostic is None
        focused = STOPS[len(self.keys) - 1] if 1 <= len(self.keys) <= len(STOPS) else self.include
        checked = "space" in self.keys
        rows = []

        def append(name, role, parent, *, states=None, text="", rect=None):
            depth = 0 if parent is None else rows[parent]["depth"] + 1
            rows.append(dict(record(name, role, rect=rect, states=states or {"VISIBLE"}, text=text),
                             id=len(rows), parent=parent, depth=depth))
            return rows[-1]["id"]

        app = append("", "application", None)
        document = append("", "document web", app)
        packet = append("", "section", document)
        append("Application packet", "heading", packet)
        for label in self.labels:
            append(label, "heading" if label in (entered.TITLE, SECOND.title) else "paragraph", packet,
                   text=label, rect=(20, -900, 400, 40))
        experience = append("Application experience and answers", "panel", packet)
        for label, role, value in ((fact.NAME_QUESTION, "entry", fact.NAME),
                                   (fact.CONTACT_QUESTION, "text", fact.CONTACT),
                                   (fact.MOTIVATION_QUESTION, "text", self.source.MOTIVATION),
                                   (fact.APPROVAL, "check box", ""),
                                   (self.include, "check box", "")):
            states = {"VISIBLE", "SENSITIVE", "ENABLED", "FOCUSABLE"}
            if role != "check box":
                states.add("EDITABLE")
            if label == focused:
                states.update(("FOCUSED", "SHOWING"))
            if label == fact.APPROVAL or label == self.include and checked:
                states.add("CHECKED")
            append(label, role, experience, states=states, text=value, rect=(20, 200, 300, 40))
        if checked:
            append("I confirm my revised wording matches this fact", "check box", packet,
                   states={"VISIBLE", "SENSITIVE", "ENABLED", "FOCUSABLE"})
        if returned:
            self.mutate(rows, self.reads)
        return rows

    def run(self):
        values = Mock()
        with patch.multiple(fact, empty_application=Mock(), field_value=values), \
                patch.object(fact, "time", SimpleNamespace(monotonic=lambda: self.clock, sleep=Mock())):
            if self.source == entered:
                self.window.manual_action.return_value = "Prepare the original application"
                entered.Window.prepare_packet(self.window, first_fact=True)
            else:
                with patch.multiple(capture, expect_unselected_packet=Mock(), read_packet=Mock(),
                                    packet_time=Mock(return_value="2026-01-02T03:04:05Z")):
                    capture.prepare_packet(self.window, FIRST, SECOND, self.window.mark, first_fact=True)
            return values.call_args_list


class FirstFactReturn(unittest.TestCase):
    def test_both_packet_routes_follow_the_exact_round_trip_before_one_space(self):
        for source in (entered, capture):
            with self.subTest(source=source.__name__):
                visit = ConfirmedReturn(source)
                values = visit.run()
                self.assertEqual(visit.keys, KEYS + ["space"])
                self.assertIn((fact.STAGES[7], 8, 9), visit.observations)
                self.assertIn((fact.STAGES[8], 9, 11), visit.observations)
                self.assertEqual([(call.args[1], call.args[2]) for call in values[-2:]],
                                 [("CV wording", source.CONTRIBUTION), ("Cover letter wording", source.CONTRIBUTION)])
                if source == capture:
                    self.assertGreaterEqual(visit.window.disclose.call_count, 4)

    def test_visible_source_can_use_inline_native_text_in_its_own_paragraph(self):
        for parent_text in ("", "Captured " + SECOND.observed_at, "Captured \ufffc"):
            with self.subTest(parent_text=parent_text):
                visit = ConfirmedReturn(capture)

                def split_source(rows, read):
                    parent = next(row for row in rows if row["name"] == "Captured " + SECOND.observed_at)
                    parent.update(name="", text=parent_text)
                    for value in ("Captured", SECOND.observed_at):
                        rows.append(dict(parent, id=len(rows), parent=parent["id"], depth=parent["depth"] + 1,
                                         role="static", text=value))

                visit.mutate = split_source
                visit.run()
                self.assertEqual(visit.keys, KEYS + ["space"])

    def test_bad_evidence_ends_the_route_before_the_next_key(self):
        for source in (entered, capture):
            cases = (
                ("initially checked", 1, None, "states", "CHECKED", 0),
                ("prematurely checked", 5, None, "states", "CHECKED", 4),
                ("wrong reverse stop", 2, fact.APPROVAL, "states", "FOCUSED", 1),
                ("wrong forward stop", 6, fact.CONTACT_QUESTION, "states", "FOCUSED", 5),
                ("ambiguous focus", 3, fact.NAME_QUESTION, "states", "FOCUSED", 2),
                ("conflicting label", 4, fact.NAME_QUESTION, "labelled_by", "Unrelated question", 3),
                ("missing label", 7, fact.APPROVAL, "labelled_by", "", 6),
                ("changed approval", 7, fact.APPROVAL, "states", "CHECKED", 6),
                ("changed answer", 6, fact.NAME_QUESTION, "text", "Different applicant", 5),
                ("clipped target", 8, fact.APPROVAL, "rect", (20, 695, 300, 40), 7),
                ("lost source before Space", 10, source.ADDRESS if source == entered else SECOND.url,
                 "name", "https://example.invalid/another-posting", 8),
                ("selection failed", 11, None, "states", "CHECKED", 9),
                ("focus lost after Space", 11, None, "states", "FOCUSED", 9),
            )
            for case, read, label, attribute, value, count in cases:
                with self.subTest(source=source.__name__, case=case):
                    visit = ConfirmedReturn(source)

                    def mutate(rows, observed):
                        if observed != read:
                            return
                        row = next(item for item in rows if item["name"] == (label or visit.include))
                        if attribute == "states":
                            row["states"].symmetric_difference_update({value})
                        elif attribute == "name":
                            row.update(name=value, text=value)
                        else:
                            row[attribute] = value

                    visit.mutate = mutate
                    with self.assertRaises(FAILURES):
                        visit.run()
                    self.assertEqual(visit.keys, (KEYS + ["space"])[:count])
                    self.assertEqual([step for step, _, _ in visit.observations if step in fact.STAGES[7:]],
                                     [fact.STAGES[7]] if count >= 8 else [])

    def test_return_identity_refuses_crossed_or_foreign_evidence_in_the_actual_routes(self):
        for source in (entered, capture):
            for read in (1, 10):
                with self.subTest(source=source.__name__, read=read):
                    visit = ConfirmedReturn(source)

                    def mutate(rows, observed):
                        if observed == read:
                            label = LISTING if source == entered else "Receipt " + SECOND.receipt_id
                            row = next(item for item in rows if item["name"] == label)
                            foreign = CROSSED_LISTING if source == entered else "Receipt " + FIRST.receipt_id
                            row.update(name=foreign, text=foreign)

                    visit.mutate = mutate
                    with self.assertRaises(FAILURES):
                        visit.run()
                    self.assertEqual(visit.keys, [] if read == 1 else KEYS)

    def test_return_requires_name_and_live_text_to_agree_before_first_move_and_space(self):
        for source, original, changed in (
            (entered, LISTING, CROSSED_LISTING),
            (capture, SECOND.url, "https://example.invalid/another-posting"),
        ):
            for read in (1, 10):
                for channel in ("name", "text"):
                    with self.subTest(source=source.__name__, read=read, channel=channel):
                        visit = ConfirmedReturn(source)

                        def mutate(rows, observed):
                            if observed == read:
                                row = next(item for item in rows if item["name"] == original)
                                row[channel] = changed

                        visit.mutate = mutate
                        with self.assertRaises(FAILURES):
                            visit.run()
                        self.assertEqual(visit.keys, [] if read == 1 else KEYS)

    def test_return_refuses_conflicting_inline_source_under_a_matching_paragraph(self):
        for read in (1, 10):
            for conflict in ("child channels", "joined text", "same joined wording"):
                with self.subTest(read=read, conflict=conflict):
                    visit = ConfirmedReturn(capture)

                    def mutate(rows, observed):
                        if observed != read:
                            return
                        parent = next(row for row in rows if row["name"] == "Captured " + SECOND.observed_at)
                        other_time = "2026-04-20T08:30:45.123456Z"
                        named_time = SECOND.observed_at if conflict == "child channels" else other_time
                        parts = (("Captured", "Captured"), (named_time, other_time))
                        if conflict == "same joined wording":
                            parent = next(row for row in rows if row["name"] == capture.GOAL + " · Browser")
                            parts = ((capture.GOAL + " ·", capture.GOAL), ("Browser", "· Browser"))
                        for name, text in parts:
                            rows.append(dict(parent, id=len(rows), parent=parent["id"], depth=parent["depth"] + 1,
                                             role="static", name=name, text=text))

                    visit.mutate = mutate
                    with self.assertRaises(CaptureFailure):
                        visit.run()
                    self.assertEqual(visit.keys, [] if read == 1 else KEYS)

    def test_nested_web_document_cannot_supply_identity_or_answer_controls(self):
        for source in (entered, capture):
            identity = LISTING if source == entered else SECOND.url
            for label, read in ((identity, 1), (identity, 10), (fact.APPROVAL, None)):
                with self.subTest(source=source.__name__, label=label, read=read):
                    visit = ConfirmedReturn(source)

                    def mutate(rows, observed):
                        if read is not None and observed != read:
                            return
                        proof = next(row for row in rows if row["name"] == label)
                        packet = next(row for row in rows if row["name"] == "Application packet")["parent"]
                        document = next(row for row in rows if row["role"] == "document web")
                        nested = dict(document, id=len(rows), parent=packet, depth=rows[packet]["depth"] + 1)
                        rows.append(nested)
                        proof.update(parent=nested["id"], depth=nested["depth"] + 1)

                    visit.mutate = mutate
                    with self.assertRaises(FAILURES):
                        visit.run()
                    self.assertEqual(visit.keys, KEYS if read == 10 else [])

    def test_an_extra_choice_or_a_relocated_control_cannot_authorize_the_next_move(self):
        for source in (entered, capture):
            for fault, read in (("other Include", 3), ("relocated approval", 7), ("separate packet", 10)):
                with self.subTest(source=source.__name__, fault=fault):
                    visit = ConfirmedReturn(source)

                    def mutate(rows, observed):
                        if observed != read:
                            return
                        if fault == "other Include":
                            include = next(row for row in rows if row["name"] == visit.include)
                            rows.append(dict(include, id=len(rows), name="Include another project",
                                             labelled_by="Include another project"))
                        elif fault == "relocated approval":
                            approval = next(row for row in rows if row["name"] == fact.APPROVAL)
                            approval.update(parent=2, depth=3)
                        else:
                            for row in rows:
                                if row["name"] in visit.labels:
                                    row.update(parent=1, depth=2)

                    visit.mutate = mutate
                    with self.assertRaises(FAILURES):
                        visit.run()
                    self.assertEqual(visit.keys, KEYS[:read - 1])

    def test_visible_namesake_browser_receipt_is_rejected_even_with_the_original(self):
        visit = ConfirmedReturn(capture)

        def mutate(rows, read):
            if read == 10:
                selected = next(row for row in rows if row["name"] == "Receipt " + SECOND.receipt_id)
                foreign = "Receipt " + FIRST.receipt_id
                rows.append(dict(selected, id=len(rows), name=foreign, text=foreign))

        visit.mutate = mutate
        with self.assertRaises(CaptureFailure):
            visit.run()
        self.assertEqual(visit.keys, KEYS)

    def test_late_arrival_including_the_final_read_cannot_send_another_key(self):
        for source in (entered, capture):
            for read in (2, 9, 10):
                with self.subTest(source=source.__name__, read=read):
                    visit = ConfirmedReturn(source)

                    def mutate(rows, observed):
                        if observed == read:
                            visit.clock = 28

                    visit.mutate = mutate
                    with self.assertRaises(FAILURES):
                        visit.run()
                    self.assertEqual(visit.keys, KEYS[:read - 1])


if __name__ == "__main__":
    unittest.main()
