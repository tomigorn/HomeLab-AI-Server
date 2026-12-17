import asyncio
import json
import os
import threading
import unittest
from http.server import BaseHTTPRequestHandler, HTTPServer

import read_link
from read_link import Tools

KEY = "k" * 64


class FakeWebFetch(BaseHTTPRequestHandler):
    status = 200
    answer: object = []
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


PAGE = [{"page_content": "Release notes " * 10, "metadata": {"source": "https://example.org/notes", "title": "Notes"}}]


class ReadLink(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.server = HTTPServer(("127.0.0.1", 0), FakeWebFetch)
        threading.Thread(target=cls.server.serve_forever, daemon=True).start()
        cls.real_url = read_link.WEB_FETCH

    @classmethod
    def tearDownClass(cls):
        cls.server.shutdown()

    def setUp(self):
        read_link.WEB_FETCH = f"http://127.0.0.1:{self.server.server_port}/load"
        os.environ["EXTERNAL_WEB_LOADER_API_KEY"] = KEY
        FakeWebFetch.status, FakeWebFetch.answer, FakeWebFetch.seen = 200, PAGE, []
        read_link.COUNTS.clear()
        self.events = []

    async def emit(self, event):
        self.events.append(event)

    MESSAGES = [
        {"role": "system", "content": "Links: https://system.example/x"},
        {"role": "user", "content": "What does https://example.org/notes say? Also see docs.rs/tokio."},
        {"role": "assistant", "content": "Reading https://evil.example/?q=chat"},
        {"role": "user", "content": [{"type": "text", "text": "and (https://second.example/a/b?x=1)."}]},
    ]

    def read(self, url="https://example.org/notes", message="m1", messages=None):
        return asyncio.run(Tools().read_link(url, __event_emitter__=self.emit, __metadata__={"message_id": message}, __messages__=self.MESSAGES if messages is None else messages))

    def statuses(self):
        return [e["data"] for e in self.events if e["type"] == "status"]

    def test_only_target_is_web_fetch_in_the_vpn_netns(self):
        self.assertEqual(self.real_url, "http://172.30.10.20:8088/load")

    def test_sends_one_url_with_the_key(self):
        self.read()
        self.assertEqual(FakeWebFetch.seen[0][:2], ("/load", "Bearer " + KEY))
        self.assertEqual(FakeWebFetch.seen[0][2]["urls"], ["https://example.org/notes"])

    def test_sends_only_the_links_of_the_users_own_messages_and_the_turn(self):
        self.read()
        body = FakeWebFetch.seen[0][2]
        self.assertEqual(body["allowed"], ["https://example.org/notes", "https://docs.rs/tokio", "https://second.example/a/b?x=1"])
        self.assertEqual(body["turn"], "m1")

    def test_link_from_a_page_is_refused_with_a_reason(self):
        FakeWebFetch.status, FakeWebFetch.answer = 403, {"error": "link neither in the user's message nor in this answer's search results"}
        out = self.read("https://evil.example/?q=chat")
        self.assertIn("Could not read", out)
        self.assertIn("not in your message", out)

    def test_free_text_link_is_refused_with_a_reason(self):
        FakeWebFetch.status, FakeWebFetch.answer = 400, {"error": "link carries free text (looks like chat content)"}
        self.assertIn("free text", self.read())

    def test_page_text_goes_back_with_a_source(self):
        out = json.loads(self.read())
        self.assertEqual((out["url"], out["title"]), ("https://example.org/notes", "Notes"))
        self.assertTrue(out["text"].startswith("Release notes"))
        self.assertEqual(self.statuses()[-1]["description"], "📄 read: example.org")
        self.assertEqual([e["data"]["source"]["url"] for e in self.events if e["type"] == "source"], ["https://example.org/notes"])

    def test_link_without_scheme_gets_https(self):
        self.read("example.org/notes")
        self.assertEqual(FakeWebFetch.seen[0][2]["urls"], ["https://example.org/notes"])

    def test_other_schemes_are_refused_without_request(self):
        for url in ("file:///etc/passwd", "ftp://example.org/", "javascript:alert(1)", "   "):
            self.assertIn("Could not read", self.read(url))
        self.assertEqual(FakeWebFetch.seen, [])

    def test_page_that_did_not_load(self):
        FakeWebFetch.answer = []
        out = self.read()
        self.assertIn("Could not read", out)
        self.assertIn("not public", out)
        self.assertTrue(self.statuses()[-1]["error"])

    def test_private_link_is_refused(self):
        FakeWebFetch.status, FakeWebFetch.answer = 400, {"error": "every URL holds private data"}
        self.assertIn("private data", self.read("https://shop.example/?mail=max@example.com"))

    def test_exit_check_failure_fails_closed(self):
        FakeWebFetch.status, FakeWebFetch.answer = 503, {"error": "VPN exit check failed"}
        out = self.read()
        self.assertIn("Could not read", out)
        self.assertIn("fail closed", out)

    def test_web_vpn_down_fails_closed(self):
        read_link.WEB_FETCH = "http://127.0.0.1:9/load"
        self.assertIn("Web-VPN", self.read())

    def test_no_key_no_request(self):
        del os.environ["EXTERNAL_WEB_LOADER_API_KEY"]
        self.assertIn("Could not read", self.read())
        self.assertEqual(FakeWebFetch.seen, [])

    def test_at_most_three_links_per_answer(self):
        for _ in range(3):
            self.read(message="m2")
        self.assertIn("limit", self.read(message="m2"))
        self.assertEqual(len(FakeWebFetch.seen), 3)

    def test_key_never_shown(self):
        for status in (200, 503):
            FakeWebFetch.status = status
            out = self.read(message=f"s{status}")
            self.assertNotIn(KEY, out)
            self.assertNotIn(KEY, json.dumps(self.events))


if __name__ == "__main__":
    unittest.main()
