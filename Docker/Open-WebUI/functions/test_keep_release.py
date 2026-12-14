import asyncio
import sys
import types
import unittest
from datetime import datetime
from zoneinfo import ZoneInfo

CHATS = {}  # chat id -> {"user_id", "pinned", "messages"}
UPSERTS = []
ZH = ZoneInfo("Europe/Zurich")


class Chat:
    def __init__(self, id):
        self.id, self.pinned = id, CHATS[id]["pinned"]
        self.chat = {"history": {"messages": CHATS[id].get("messages", {})}}


class FakeChats:
    @staticmethod
    async def get_chat_by_id_and_user_id(id, user_id, db=None):
        return Chat(id) if id in CHATS and CHATS[id]["user_id"] == user_id else None

    @staticmethod
    async def get_chat_by_id(id, db=None):
        return Chat(id) if id in CHATS else None

    @staticmethod
    async def upsert_message_to_chat_by_id_and_message_id(id, message_id, message, *, touch=True):
        UPSERTS.append((id, message_id, touch))
        CHATS[id]["messages"][message_id] = message

    @staticmethod
    async def toggle_chat_pinned_by_id(id, db=None):
        CHATS[id]["pinned"] = not CHATS[id]["pinned"]
        return Chat(id)


for name in ("open_webui", "open_webui.models", "open_webui.models.chats"):
    sys.modules[name] = types.ModuleType(name)
sys.modules["open_webui.models.chats"].Chats = FakeChats


import keep_chat  # noqa: E402
import release_chat  # noqa: E402


class KeepReleaseTest(unittest.TestCase):
    def setUp(self):
        CHATS.clear()
        CHATS["c1"] = {"user_id": "alice", "pinned": False, "messages": {}}
        UPSERTS.clear()
        self.events = []
        self.types = []
        self.result = None
        for mod in (keep_chat, release_chat):
            mod.clock = lambda: datetime(2026, 12, 14, 15, 40, tzinfo=ZH)

    async def emit(self, event):
        self.events.append(event["data"])
        self.types.append(event["type"])

    def press(self, mod, chat_id, user_id, mid="a1"):
        self.result = asyncio.run(mod.Action().action({"chat_id": chat_id, "id": mid}, {"id": user_id}, self.emit))

    def test_keep_pins_and_is_idempotent(self):
        self.press(keep_chat, "c1", "alice")
        self.assertTrue(CHATS["c1"]["pinned"])
        self.assertEqual(self.events[-1], {"type": "success", "content": keep_chat.DONE_TEXT})
        self.press(keep_chat, "c1", "alice")
        self.assertTrue(CHATS["c1"]["pinned"])
        self.assertEqual(self.events[-1], {"type": "info", "content": keep_chat.NOOP_TEXT})
        self.assertIn("already kept", keep_chat.NOOP_TEXT)

    def test_release_unpins_and_is_idempotent(self):
        CHATS["c1"]["pinned"] = True
        self.press(release_chat, "c1", "alice")
        self.assertFalse(CHATS["c1"]["pinned"])
        self.assertEqual(self.events[-1], {"type": "success", "content": release_chat.DONE_TEXT})
        self.assertIn("not deleted now", release_chat.DONE_TEXT)
        self.press(release_chat, "c1", "alice")
        self.assertFalse(CHATS["c1"]["pinned"])
        self.assertEqual(self.events[-1], {"type": "info", "content": release_chat.NOOP_TEXT})
        self.assertIn("not kept", release_chat.NOOP_TEXT)

    def test_noop_rewrites_nothing(self):
        self.chat_with_answers()
        self.press(release_chat, "c1", "alice")
        self.assertEqual(UPSERTS, [])
        self.assertIsNone(self.result)
        self.assertEqual(self.types, ["notification"])

    def test_other_user_cannot_change(self):
        for mod in (keep_chat, release_chat):
            self.press(mod, "c1", "mallory")
            self.assertEqual(self.events[-1]["type"], "error")
        self.assertFalse(CHATS["c1"]["pinned"])
        CHATS["c1"]["pinned"] = True
        self.press(release_chat, "c1", "mallory")
        self.assertTrue(CHATS["c1"]["pinned"])

    def test_unknown_or_unsaved_chat(self):
        for cid in ("nope", "local:abc", ""):
            self.press(keep_chat, cid, "alice")
            self.assertEqual(self.events[-1]["type"], "error")
        self.assertFalse(CHATS["c1"]["pinned"])

    def test_no_user_no_change(self):
        asyncio.run(keep_chat.Action().action({"chat_id": "c1"}, None, self.emit))
        self.assertFalse(CHATS["c1"]["pinned"])

    def chat_with_answers(self, box=None):
        box = box or keep_chat.WARNING
        out = [{"type": "message", "content": [{"type": "output_text", "text": "hi" + box}]}]
        CHATS["c1"]["messages"] = {
            "u1": {"role": "user", "content": "q"},
            "a1": {"role": "assistant", "content": "hi" + box, "output": out},
            "a2": {"role": "assistant", "content": "plain answer, other model"},
        }

    def test_keep_then_release_rewrite_boxes_in_all_answers(self):
        self.chat_with_answers()
        m = CHATS["c1"]["messages"]
        m["a3"] = {"role": "assistant", "content": "older" + keep_chat.WARNING}
        self.press(keep_chat, "c1", "alice")
        kept = "\n\n> [!NOTE]\n> **📌 Kept on 14 Dec 2026, 15:40 — this chat will NOT be deleted automatically.**"
        self.assertEqual(m["a1"]["content"], "hi" + keep_chat.KEPT + kept)
        self.assertEqual(m["a1"]["output"][0]["content"][0]["text"], "hi" + keep_chat.KEPT + kept)
        self.assertEqual(m["a3"]["content"], "older" + keep_chat.KEPT)
        self.assertEqual(m["a2"]["content"], "plain answer, other model")
        self.assertEqual(m["u1"]["content"], "q")
        self.assertEqual(sorted(u[1] for u in UPSERTS), ["a1", "a3"])
        self.assertFalse(any(u[2] for u in UPSERTS))
        self.assertEqual(self.result, {"messages": [{"id": "a1", "content": "hi" + keep_chat.KEPT + kept}, {"id": "a3", "content": "older" + keep_chat.KEPT}]})
        self.press(release_chat, "c1", "alice", mid="a3")
        released = "\n\n> [!NOTE]\n> **🗑️ Released on 14 Dec 2026, 15:40 — this chat will be deleted 7 days after the last message (on 22 Dec 2026).**"
        self.assertEqual(m["a1"]["content"], "hi" + keep_chat.WARNING)
        self.assertEqual(m["a3"]["content"], "older" + keep_chat.WARNING + released)
        self.assertEqual(self.result["messages"][1], {"id": "a3", "content": "older" + keep_chat.WARNING + released})

    def test_status_line_dates(self):
        self.assertEqual(release_chat.deletion_day(datetime(2026, 12, 14, 15, 40, tzinfo=ZH)), "22 Dec 2026")
        self.assertEqual(release_chat.deletion_day(datetime(2026, 12, 14, 4, 0, tzinfo=ZH)), "21 Dec 2026")
        self.assertEqual(release_chat.deletion_day(datetime(2026, 7, 1, 7, 0, tzinfo=ZH)), "9 Jul 2026")
        self.assertEqual(keep_chat.stamp(datetime(2026, 1, 5, 9, 7, tzinfo=ZH)), "5 Jan 2026, 09:07")

    def test_clicked_message_without_box_still_gets_status(self):
        CHATS["c1"]["messages"] = {"a1": {"role": "assistant", "content": "no box"}}
        self.press(keep_chat, "c1", "alice")
        self.assertTrue(CHATS["c1"]["messages"]["a1"]["content"].startswith("no box\n\n> [!NOTE]\n> **📌 Kept on "))

    def test_old_text_variants_are_rewritten(self):
        old = "\n\n> [!WARNING]\n> **📌 KEPT FOREVER: this uncensored chat is pinned and will NOT be deleted automatically. Press 📌 again to unpin.**"
        self.chat_with_answers(old)
        CHATS["c1"]["pinned"] = True
        self.press(release_chat, "c1", "alice", mid="x")
        self.assertEqual(CHATS["c1"]["messages"]["a1"]["content"], "hi" + release_chat.WARNING)

    def test_toast(self):
        self.chat_with_answers()
        self.press(keep_chat, "c1", "alice")
        self.assertEqual(self.types, ["notification"])
        self.assertEqual(self.events[-1], {"type": "success", "content": keep_chat.DONE_TEXT})

    def test_box_texts(self):
        self.assertEqual(keep_chat.WARNING_LINE, "⚠️ UNCENSORED: this chat is deleted 7 days after the last message unless you press 📌 Keep. Deleting is final.")
        self.assertEqual(keep_chat.KEPT_LINE, "📌 KEPT FOREVER: this uncensored chat will NOT be deleted automatically. Press 🗑️ Release to let it be deleted 7 days after the last message.")

    def test_texts_match_answer_stats_and_each_other(self):
        import answer_stats

        for mod in (keep_chat, release_chat):
            self.assertEqual((mod.WARNING, mod.KEPT), (answer_stats.WARNING, answer_stats.KEPT))
            for box in (mod.WARNING, mod.KEPT):
                self.assertTrue(mod.BOX_RE.search("x" + box))
                self.assertEqual(answer_stats.strip_footer("x" + box), "x")
                self.assertEqual(answer_stats.strip_footer("x" + box + mod.status(True, mod.clock())), "x")
                self.assertEqual(answer_stats.strip_footer("x" + box + mod.status(False, mod.clock())), "x")
        self.assertEqual(keep_chat.BOX_RE.pattern, release_chat.BOX_RE.pattern)
        self.assertEqual(keep_chat.STATUS_RE.pattern, release_chat.STATUS_RE.pattern)
        self.assertEqual(keep_chat.STATUS_RE.pattern, answer_stats.STATUS_RE.pattern)

    def test_metadata_and_icons(self):
        for mod, title, desc in (
            (keep_chat, "📌 Keep", "📌 Keep this chat (never deleted automatically)"),
            (release_chat, "🗑️ Release", "🗑️ Release: delete 7 days after the last message"),
        ):
            src = open(mod.__file__).read()
            self.assertIn("title: " + title + "\n", src)
            self.assertIn("description: " + desc + "\n", src)
            self.assertTrue(mod.Action.icon_url.startswith("data:image/png;base64,"))
            self.assertNotIn("llama", src.lower())
        self.assertNotEqual(keep_chat.ICON, release_chat.ICON)


if __name__ == "__main__":
    unittest.main()
