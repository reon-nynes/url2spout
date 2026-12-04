import unittest

from test_output_tools import PageObserver


class PageObserverTests(unittest.TestCase):
    def setUp(self):
        self.page = PageObserver()
        self.original = self.page.new_document()
        self.generation = self.page.pin(self.original)

    def send(self, session, token="", width=1920):
        return self.page.report(
            dict(session=session, challenge=token, width=width, height=1080)
        )

    def test_queued_match_and_previous_echo_cannot_answer_a_new_challenge(self):
        first = self.page.challenge(self.generation)
        self.send(self.original, first)
        second = self.page.challenge(self.generation)
        self.assertNotEqual(first, second)
        for stale in ("", first):
            self.assertEqual(self.send(self.original, stale), second)
            self.assertIsNone(self.page.viewport(self.generation, second))
        self.send(self.original, second, width=1080)
        self.assertEqual(self.page.viewport(self.generation, second), (1080, 1080))

    def test_new_document_invalidates_even_a_matching_in_flight_reply(self):
        token = self.page.challenge(self.generation)
        self.send(self.original, token)
        self.page.new_document()
        self.assertEqual(self.send(self.original, token), "")
        with self.assertRaisesRegex(AssertionError, "page instance changed"):
            self.page.viewport(self.generation, token)
        with self.assertRaisesRegex(AssertionError, "page changed"):
            self.page.pin(self.original)

    def test_overlapping_report_rejected_even_if_original_later_answers(self):
        token = self.page.challenge(self.generation)
        self.send("different-page", token)
        self.send(self.original, token)
        with self.assertRaisesRegex(AssertionError, "page instance changed"):
            self.page.viewport(self.generation, token)

    def test_replacement_while_waiting_for_receiver_invalidates_next_challenge(self):
        self.page.new_document()
        with self.assertRaisesRegex(AssertionError, "page instance changed"):
            self.page.challenge(self.generation)


if __name__ == "__main__":
    unittest.main()
