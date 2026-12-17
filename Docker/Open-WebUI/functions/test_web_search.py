import asyncio
import json
import os
import threading
import unittest
from http.server import BaseHTTPRequestHandler, HTTPServer

import web_search
import web_search_guide
from web_search import Tools, label
from web_search_guide import FORCE_LINE, PROMPT, Filter

KEY = "k" * 64


class FakeWebFetch(BaseHTTPRequestHandler):
    status = 200
    answer: dict = {}
    seen: list = []

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        FakeWebFetch.seen.append((self.path, self.headers.get("Authorization"), body))
        data = json.dumps(FakeWebFetch.answer).encode()
        self.send_response(FakeWebFetch.status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *args):
        pass


ANSWER = {
    "profile": "standard",
    "query": "linux kernel latest version",
    "removed": 0,
    "results": [
        {"link": "https://www.kernel.org/", "title": "The Linux Kernel Archives", "snippet": "Latest stable 6.30.1 " * 50},
        {"link": "https://en.wikipedia.org/wiki/Linux_kernel", "title": "Linux kernel", "snippet": "The Linux kernel is"},
    ],
}


class WebSearchTool(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.server = HTTPServer(("127.0.0.1", 0), FakeWebFetch)
        threading.Thread(target=cls.server.serve_forever, daemon=True).start()
        cls.real_url = web_search.WEB_FETCH

    @classmethod
    def tearDownClass(cls):
        cls.server.shutdown()

    def setUp(self):
        web_search.WEB_FETCH = f"http://127.0.0.1:{self.server.server_port}/search"
        os.environ["EXTERNAL_WEB_SEARCH_API_KEY"] = KEY
        FakeWebFetch.status, FakeWebFetch.answer, FakeWebFetch.seen = 200, ANSWER, []
        web_search.COUNTS.clear()
        self.events = []

    async def emit(self, event):
        self.events.append(event)

    def search(self, query="linux kernel latest version", profile="standard", message="m1"):
        return asyncio.run(Tools().web_search(query, profile, __event_emitter__=self.emit, __metadata__={"message_id": message}))

    def statuses(self):
        return [e["data"] for e in self.events if e["type"] == "status"]

    def test_only_target_is_web_fetch_in_the_vpn_netns(self):
        self.assertEqual(self.real_url, "http://172.30.10.20:8088/search")

    def test_search_sends_query_profile_and_key(self):
        self.search(profile="dmca")
        path, auth, body = FakeWebFetch.seen[0]
        self.assertEqual((path, auth), ("/search", "Bearer " + KEY))
        self.assertEqual(body, {"query": "linux kernel latest version", "profile": "dmca", "count": web_search.RESULTS, "turn": "m1"})

    def test_without_a_message_id_no_turn_is_sent(self):
        asyncio.run(Tools().web_search("q", __event_emitter__=self.emit, __metadata__={}))
        self.assertNotIn("turn", FakeWebFetch.seen[0][2])

    def test_result_goes_back_to_the_model_with_sources(self):
        out = json.loads(self.search())
        self.assertEqual(out["searched"], label("standard", "linux kernel latest version"))
        self.assertEqual([r["url"] for r in out["results"]], ["https://www.kernel.org/", "https://en.wikipedia.org/wiki/Linux_kernel"])
        self.assertEqual(out["results"][1]["content"], "The Linux kernel is")

    def test_search_is_shown_with_the_profile_web_fetch_used(self):
        FakeWebFetch.answer = {**ANSWER, "profile": "standard", "query": "zorblax documentary"}
        self.search("zorblax documentary", profile="dmca")
        done = self.statuses()[-1]
        self.assertEqual(done["description"], '🔎 searched (standard): "zorblax documentary"')
        self.assertTrue(done["done"])
        sources = [e["data"] for e in self.events if e["type"] == "source"]
        self.assertEqual([s["metadata"][0]["url"] for s in sources], ["https://www.kernel.org/", "https://en.wikipedia.org/wiki/Linux_kernel"])

    def test_shown_query_is_the_one_that_left(self):
        FakeWebFetch.answer = {**ANSWER, "query": "invoice question", "removed": 1}
        self.search("invoice question max@example.com")
        self.assertEqual(self.statuses()[-1]["description"], '🔎 searched (standard): "invoice question"')

    def test_exit_check_failure_fails_closed(self):
        FakeWebFetch.status, FakeWebFetch.answer = 503, {"error": "VPN exit check failed"}
        out = self.search()
        self.assertIn("search failed", out)
        self.assertIn("do not guess", out)
        self.assertTrue(self.statuses()[-1]["error"])
        self.assertNotIn("results", out)

    def test_web_vpn_down_fails_closed(self):
        web_search.WEB_FETCH = "http://127.0.0.1:9/search"
        out = self.search()
        self.assertIn("search failed", out)
        self.assertIn("Web-VPN", out)

    def test_private_only_query_is_refused(self):
        FakeWebFetch.status, FakeWebFetch.answer = 400, {"error": "query empty after removing private data"}
        self.assertIn("general terms", self.search("max@example.com"))

    def test_no_key_no_request(self):
        del os.environ["EXTERNAL_WEB_SEARCH_API_KEY"]
        self.assertIn("search failed", self.search())
        self.assertEqual(FakeWebFetch.seen, [])

    def test_at_most_three_searches_per_answer(self):
        for _ in range(3):
            self.search(message="m2")
        out = self.search(message="m2")
        self.assertIn("limit", out)
        self.assertEqual(len(FakeWebFetch.seen), 3)
        self.search(message="m3")
        self.assertEqual(len(FakeWebFetch.seen), 4)

    def test_api_calls_without_a_message_id_are_not_counted_together(self):
        for _ in range(4):
            asyncio.run(Tools().web_search("q", __event_emitter__=self.emit, __metadata__={}))
        self.assertEqual(len(FakeWebFetch.seen), 4)

    def test_key_never_shown(self):
        for status in (200, 503):
            FakeWebFetch.status = status
            out = self.search(message=f"s{status}")
            self.assertNotIn(KEY, out)
            self.assertNotIn(KEY, json.dumps(self.events))

    def test_empty_query_is_refused_without_request(self):
        self.assertIn("search failed", self.search("   "))
        self.assertEqual(FakeWebFetch.seen, [])


def body(tool_ids=None, features=None, messages=None):
    b = {"messages": messages or [{"role": "user", "content": "hi"}]}
    if tool_ids is not None:
        b["tool_ids"] = tool_ids
    if features is not None:
        b["features"] = features
    return b


class Guide(unittest.TestCase):
    def inlet(self, b):
        return asyncio.run(Filter().inlet(b))

    def test_prompt_is_the_owner_text(self):
        self.assertTrue(PROMPT.startswith("You have the tool web_search(query, profile)."))
        self.assertTrue(PROMPT.rstrip().endswith("Never claim to have searched when you did not."))
        self.assertIn("max 3 searches per answer", PROMPT)

    def test_prompt_added_when_the_tool_is_offered(self):
        out = self.inlet(body(["web_search"]))
        self.assertEqual(out["messages"][0], {"role": "system", "content": PROMPT})
        self.assertEqual(out["messages"][1]["content"], "hi")

    def test_existing_system_prompt_is_kept(self):
        out = self.inlet(body(["web_search"], messages=[{"role": "system", "content": "Be brief."}, {"role": "user", "content": "hi"}]))
        self.assertEqual(out["messages"][0]["content"], "Be brief.\n\n" + PROMPT)
        self.assertEqual(len(out["messages"]), 2)

    def test_added_only_once(self):
        out = self.inlet(self.inlet(body(["web_search"])))
        self.assertEqual(out["messages"][0]["content"].count("WHEN TO SEARCH"), 1)

    def test_nothing_without_the_tool(self):
        self.assertEqual(self.inlet(body([])), body([]))
        self.assertEqual(self.inlet(body()), body())

    def test_web_search_switch_forces_a_search(self):
        out = self.inlet(body([], features={"web_search": True}))
        self.assertEqual(out["tool_ids"], ["web_search"])
        self.assertTrue(out["messages"][0]["content"].endswith(FORCE_LINE))
        self.assertIn(PROMPT, out["messages"][0]["content"])

    def test_switch_off_does_not_force(self):
        out = self.inlet(body(["web_search"], features={"web_search": False}))
        self.assertNotIn(FORCE_LINE, out["messages"][0]["content"])


if __name__ == "__main__":
    unittest.main()
