import asyncio
import json
import unittest
from unittest import mock

import law as t

OR = {"level": "federal", "place": "Schweiz", "title": "Bundesgesetz (Fünfter Teil: Obligationenrecht)", "short": "OR", "number": "220", "since": "01.10.2026", "url": "https://www.fedlex.admin.ch/eli/cc/27/317_321_377/de", "articles": [{"label": "Art. 266c", "heading": "", "text": "Bei der Miete von Wohnungen drei Monate."}]}


def run(answer, key="k" * 32, **kw):
    events, sent = [], []

    async def emit(e):
        events.append(e["data"]["description"])

    def post(body, k):
        sent.append(body)
        if isinstance(answer, Exception):
            raise answer
        return answer

    with mock.patch.object(t, "_post", post), mock.patch.dict("os.environ", {"EXTERNAL_WEB_SEARCH_API_KEY": key}):
        out = asyncio.run(t.Tools().law(**kw, __event_emitter__=emit, __metadata__={"message_id": "m"}))
    return out, events, sent


class Law(unittest.TestCase):
    def setUp(self):
        t.COUNTS.clear()
        t.READ.clear()

    def test_the_text_goes_to_the_model_and_is_kept_for_the_answer(self):
        out, events, sent = run({"laws": [OR], "others": []}, place="CH", law="OR", articles="266c, Art. 266d")
        self.assertEqual(sent[0]["articles"], ["266c", "Art. 266d"])
        self.assertIn("### Art. 266c OR\nBei der Miete von Wohnungen drei Monate.", out)
        self.assertEqual([(l["short"], a["label"]) for l, a in t.READ["m"]], [("OR", "Art. 266c")])
        self.assertEqual(events[-1], "⚖️ read: Art. 266c OR")

    def test_nothing_found_never_invites_a_guess(self):
        for answer, words in (({"laws": [], "others": []}, "Nothing found"), ({"laws": [{**OR, "articles": []}], "others": []}, "was read, but"), ({"place": "unknown"}, "no official collection"), (OSError("down"), "does not answer")):
            t.COUNTS.clear()
            out, _, _ = run(answer, place="Stadt Zürich", words="Lärm")
            self.assertIn(words, out)
            self.assertNotIn("m", t.READ)
        self.assertIn("not set up", run({}, key="", place="CH")[0])

    def test_a_few_calls_per_answer(self):
        for _ in range(t.MAX_CALLS):
            run({"laws": [OR]}, place="CH", law="OR")
        self.assertIn("Limit", run({"laws": [OR]}, place="CH", law="OR")[0])

    def test_the_short_name(self):
        self.assertEqual(t.name_of({"short": "Ausländer- und Integrationsgesetz, AIG"}), "AIG")
        self.assertEqual(t.name_of({"short": "", "title": "Hundegesetz"}), "Hundegesetz")


if __name__ == "__main__":
    unittest.main()
