import asyncio
import json
import os
import threading
import unittest
from http.server import BaseHTTPRequestHandler, HTTPServer

import tool_privacy
from tool_privacy import LOCAL_TOOLS, Filter

KEY = "k" * 64


class FakeScrub(BaseHTTPRequestHandler):
    status = 200
    seen: list = []

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        FakeScrub.seen.append((self.path, self.headers.get("Authorization"), body))
        texts = [t.replace("max@example.com", "").replace("  ", " ").strip() for t in body["texts"]]
        removed = sum("max@example.com" in t for t in body["texts"])
        data = json.dumps({"texts": texts, "removed": removed}).encode()
        self.send_response(FakeScrub.status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *args):
        pass


class Calls:
    def __init__(self):
        self.seen = []

    def tool(self, name):
        async def fn(**kwargs):
            self.seen.append((name, kwargs))
            return f"{name} done"

        return {"callable": fn, "spec": {"name": name}, "type": "tool"}


class Privacy(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.server = HTTPServer(("127.0.0.1", 0), FakeScrub)
        threading.Thread(target=cls.server.serve_forever, daemon=True).start()
        cls.real_url = tool_privacy.WEB_FETCH

    @classmethod
    def tearDownClass(cls):
        cls.server.shutdown()

    def setUp(self):
        tool_privacy.WEB_FETCH = f"http://127.0.0.1:{self.server.server_port}/scrub"
        os.environ["EXTERNAL_WEB_SEARCH_API_KEY"] = KEY
        FakeScrub.status, FakeScrub.seen = 200, []
        self.calls, self.events = Calls(), []
        self.meta = {"tools": {n: self.calls.tool(n) for n in ("web_search", "read_link", "calculate", "current_datetime")}}

    async def emit(self, event):
        self.events.append(event)

    def run_filter(self):
        body = {"messages": []}
        self.assertIs(asyncio.run(Filter().request(body, __metadata__=self.meta, __event_emitter__=self.emit)), body)

    def call(self, name, **kwargs):
        return asyncio.run(self.meta["tools"][name]["callable"](**kwargs))

    def test_only_target_is_web_fetch_in_the_vpn_netns(self):
        self.assertEqual(self.real_url, "http://172.30.10.20:8088/scrub")

    def test_text_arguments_are_scrubbed_before_the_tool_runs(self):
        self.run_filter()
        self.assertEqual(self.call("web_search", query="invoice max@example.com question", profile="standard"), "web_search done")
        self.assertEqual(self.calls.seen, [("web_search", {"query": "invoice question", "profile": "standard"})])
        self.assertEqual(FakeScrub.seen[0][:2], ("/scrub", "Bearer " + KEY))
        status = [e["data"] for e in self.events if e["type"] == "status"]
        self.assertEqual(status[-1]["description"], "🔒 1 private detail removed before web_search left")

    def test_clean_arguments_pass_unchanged_and_quietly(self):
        self.run_filter()
        self.call("read_link", url="https://example.org/a")
        self.assertEqual(self.calls.seen, [("read_link", {"url": "https://example.org/a"})])
        self.assertEqual(self.events, [])

    def test_local_tools_are_not_sent_to_the_rules(self):
        self.assertEqual(LOCAL_TOOLS, {"calculate", "current_datetime"})
        self.run_filter()
        self.call("calculate", expression="2026 - 1980")
        self.assertEqual(self.calls.seen, [("calculate", {"expression": "2026 - 1980"})])
        self.assertEqual(FakeScrub.seen, [])

    def test_new_tools_are_covered_by_default(self):
        self.meta["tools"]["some_new_tool"] = self.calls.tool("some_new_tool")
        self.run_filter()
        self.call("some_new_tool", text="mail max@example.com", items=["max@example.com x"], n=3)
        self.assertEqual(self.calls.seen, [("some_new_tool", {"text": "mail", "items": ["x"], "n": 3})])

    def test_of_a_picture_wish_only_the_web_look_up_goes_through_the_rules(self):
        self.assertEqual(tool_privacy.OUTGOING, {"make_picture": {"look_up"}, "change_picture": {"look_up"}})
        FakeScrub.seen.clear()
        calls = Calls()
        tools = {"change_picture": calls.tool("change_picture")}
        asyncio.run(Filter().request({}, __metadata__={"tools": tools}))
        asyncio.run(tools["change_picture"]["callable"](change="she is 155 cm, card for max@example.com", look_up="lamp max@example.com"))
        self.assertEqual(calls.seen, [("change_picture", {"change": "she is 155 cm, card for max@example.com", "look_up": "lamp"})])
        self.assertEqual([b["texts"] for _, _, b in FakeScrub.seen], [["lamp max@example.com"]])

    def test_wrapped_once(self):
        self.run_filter()
        self.run_filter()
        self.call("web_search", query="q")
        self.assertEqual(len(FakeScrub.seen), 1)

    def test_rules_unreachable_fails_closed(self):
        tool_privacy.WEB_FETCH = "http://127.0.0.1:9/scrub"
        self.run_filter()
        out = self.call("web_search", query="q")
        self.assertIn("privacy check", out)
        self.assertEqual(self.calls.seen, [])

    def test_rules_error_fails_closed(self):
        FakeScrub.status = 500
        self.run_filter()
        self.assertIn("privacy check", self.call("read_link", url="https://example.org/"))
        self.assertEqual(self.calls.seen, [])

    def test_no_key_fails_closed(self):
        del os.environ["EXTERNAL_WEB_SEARCH_API_KEY"]
        self.run_filter()
        self.assertIn("privacy check", self.call("web_search", query="q"))
        self.assertEqual(self.calls.seen, [])

    def test_no_tools_nothing_to_do(self):
        body = {"messages": []}
        self.assertIs(asyncio.run(Filter().request(body, __metadata__={})), body)
        self.assertIs(asyncio.run(Filter().request(body)), body)


if __name__ == "__main__":
    unittest.main()
